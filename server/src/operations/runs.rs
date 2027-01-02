use std::time::Duration;

use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::ErrorCode;
use crate::agent_runtimes::{AgentRuntimeError, AgentRuntimeRegistry};
use crate::infrastructure::apalis;
use crate::infrastructure::postgres::{agent_runs, agent_runtimes, agent_sessions, agents, tasks};
use crate::models::{
    AgentInvocable, AgentRun, RunStatus, SessionStatus, ValidationError, validate_prompt,
};

use super::error::OperationError;

const MAX_RUN_ATTEMPTS: i32 = 5;
const LEASE_SECONDS: i32 = 60;
const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Debug, thiserror::Error)]
pub enum ProcessAgentRunError {
    #[error("{message}")]
    RetryAfter { message: String, delay: Duration },
    #[error(transparent)]
    Operation(#[from] OperationError),
}

impl From<sqlx::Error> for ProcessAgentRunError {
    fn from(error: sqlx::Error) -> Self {
        Self::Operation(error.into())
    }
}

impl From<AgentRuntimeError> for ProcessAgentRunError {
    fn from(error: AgentRuntimeError) -> Self {
        Self::Operation(error.into())
    }
}

pub async fn invoke_agent(
    pool: &PgPool,
    runtime_registry: &AgentRuntimeRegistry,
    agent_id: Uuid,
    request: AgentInvocable,
) -> Result<AgentRun, OperationError> {
    validate_prompt(&request.prompt)?;
    let agent = agents::get_by_id(pool, agent_id)
        .await?
        .ok_or(OperationError::NotFound("agent"))?;
    if !agent.enabled || agent.is_archived {
        return Err(OperationError::Validation(ValidationError::Invalid {
            field: "agent",
            reason: "agent is disabled or archived".into(),
        }));
    }
    let runtime = agent_runtimes::get_by_id(pool, agent.agent_runtime_id)
        .await?
        .ok_or(OperationError::NotFound("agent runtime"))?;
    let adapter = runtime_registry.get(&runtime.kind)?;
    adapter.validate_runtime_config(&runtime.config)?;
    adapter.validate_agent_config(&agent.config)?;
    let mut tx = pool.begin().await?;
    let location = tasks::resolve_location(&mut *tx, request.task_id, agent.organization_id)
        .await?
        .ok_or(OperationError::NotFound("task"))?;
    let session = agent_sessions::get_or_create(
        &mut tx,
        Uuid::new_v4(),
        agent.organization_id,
        request.task_id,
        agent.id,
        &location,
    )
    .await?;
    let run = agent_runs::create_queued(
        &mut *tx,
        Uuid::new_v4(),
        agent.organization_id,
        agent.id,
        session.id,
        &json!({ "prompt": request.prompt, "task_id": request.task_id, "location": location }),
    )
    .await
    .map_err(|error| {
        if error.as_database_error().and_then(|db| db.constraint())
            == Some("dawnplane_agent_runs_one_active_per_session_id_idx")
        {
            OperationError::Conflict {
                code: ErrorCode::AgentAlreadyRunning,
                message: "agent already has an active run",
            }
        } else {
            error.into()
        }
    })?;
    apalis::enqueue_agent_run(&mut tx, run.id)
        .await
        .map_err(OperationError::Scheduler)?;
    tx.commit().await?;
    Ok(run)
}

pub async fn requeue_agent_run(pool: &PgPool, id: Uuid) -> Result<AgentRun, OperationError> {
    let mut tx = pool.begin().await?;
    let status = agent_runs::get_status(&mut *tx, id)
        .await?
        .ok_or(OperationError::NotFound("run"))?;
    if status != RunStatus::ReconciliationPending {
        return Err(OperationError::Conflict {
            code: ErrorCode::RunNotAwaitingReconciliation,
            message: "run is not awaiting reconciliation",
        });
    }
    let run = agent_runs::prepare_requeue(&mut *tx, id)
        .await?
        .ok_or(OperationError::Conflict {
            code: ErrorCode::RunChangedWhileRequeuing,
            message: "run changed while requeuing",
        })?;
    apalis::enqueue_agent_run(&mut tx, run.id)
        .await
        .map_err(OperationError::Scheduler)?;
    tx.commit().await?;
    Ok(run)
}

pub async fn process_agent_run(
    pool: &PgPool,
    runtime_registry: &AgentRuntimeRegistry,
    id: Uuid,
) -> Result<(), ProcessAgentRunError> {
    let claim_id = Uuid::new_v4();
    let mut tx = pool.begin().await?;
    let Some(run) = agent_runs::claim(&mut *tx, id, claim_id, LEASE_SECONDS).await? else {
        let Some(status) = agent_runs::get_status(&mut *tx, id).await? else {
            tx.rollback().await?;
            return Ok(());
        };
        tx.rollback().await?;
        if status == RunStatus::Running {
            return Err(ProcessAgentRunError::RetryAfter {
                message: "run is already claimed".into(),
                delay: Duration::from_secs(1),
            });
        }
        return Ok(());
    };
    agent_sessions::set_status(&mut *tx, run.session_id, SessionStatus::Running).await?;
    tx.commit().await?;
    let agent = agents::get_by_id(pool, run.agent_id)
        .await?
        .ok_or(OperationError::NotFound("agent"))?;
    let runtime = agent_runtimes::get_by_id(pool, agent.agent_runtime_id)
        .await?
        .ok_or(OperationError::NotFound("agent runtime"))?;
    let adapter = runtime_registry.get(&runtime.kind)?;
    let session = agent_sessions::get_by_id(pool, run.session_id).await?;
    let prompt = run.input["prompt"]
        .as_str()
        .ok_or_else(|| AgentRuntimeError::InvalidResponse("persisted run has no prompt".into()))?;
    let result = tokio::time::timeout(ATTEMPT_TIMEOUT, async {
        let runtime_session_id = match session.runtime_session_id {
            Some(id) => id,
            None => {
                let id = adapter
                    .ensure_session(&runtime, &agent, session.id, &session.location)
                    .await?;
                agent_sessions::set_runtime_session_id(pool, session.id, &id)
                    .await
                    .map_err(|error| AgentRuntimeError::Upstream(error.to_string()))?;
                id
            }
        };
        adapter
            .invoke(&runtime, &agent, &runtime_session_id, run.id, prompt)
            .await
    })
    .await
    .unwrap_or_else(|_| Err(AgentRuntimeError::Upstream("attempt timed out".into())));
    match result {
        Ok(output) => {
            finish_run(
                pool,
                &run,
                claim_id,
                RunStatus::Succeeded,
                Some(&output),
                None,
                SessionStatus::Idle,
            )
            .await?;
            Ok(())
        }
        Err(error @ AgentRuntimeError::ExecutionFailed(_))
        | Err(error @ AgentRuntimeError::Rejected(_)) => {
            tracing::error!(%error, run_id = %run.id, "agent run failed");
            let code = error.code();
            finish_run(
                pool,
                &run,
                claim_id,
                RunStatus::Failed,
                None,
                Some(code.as_str()),
                SessionStatus::Failed,
            )
            .await?;
            Ok(())
        }
        Err(error) => {
            tracing::error!(%error, run_id = %run.id, "agent run attempt failed");
            let code = error.code();
            let message = error.to_string();
            let status = if run.attempts >= MAX_RUN_ATTEMPTS {
                RunStatus::ReconciliationPending
            } else {
                RunStatus::Running
            };
            let updated =
                agent_runs::release_claim(pool, run.id, claim_id, status, code.as_str()).await?;
            if !updated || status == RunStatus::ReconciliationPending {
                Ok(())
            } else {
                let delay =
                    Duration::from_secs(1 << (run.attempts.saturating_sub(1) as u32).min(5));
                Err(ProcessAgentRunError::RetryAfter { message, delay })
            }
        }
    }
}

async fn finish_run(
    pool: &PgPool,
    run: &AgentRun,
    claim_id: Uuid,
    status: RunStatus,
    output: Option<&serde_json::Value>,
    error: Option<&str>,
    session_status: SessionStatus,
) -> Result<(), OperationError> {
    let mut tx = pool.begin().await?;
    let updated = agent_runs::complete(&mut *tx, run.id, claim_id, status, output, error).await?;
    if updated {
        agent_sessions::set_status(&mut *tx, run.session_id, session_status).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn get_run(pool: &PgPool, id: Uuid) -> Result<AgentRun, OperationError> {
    agent_runs::get_by_id(pool, id)
        .await?
        .ok_or(OperationError::NotFound("run"))
}
