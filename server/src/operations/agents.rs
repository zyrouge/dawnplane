use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::ErrorCode;
use crate::agent_runtimes::AgentRuntimeRegistry;
use crate::infrastructure::postgres::{actors, agent_runtimes, agents, organizations};
use crate::models::{ActorKind, Agent, AgentCreatable, AgentUpdatable, validate_agent};

use super::error::{OperationError, is_unique_violation};

pub async fn create_agent(
    pool: &PgPool,
    runtime_registry: &AgentRuntimeRegistry,
    organization_id: Uuid,
    request: AgentCreatable,
) -> Result<Agent, OperationError> {
    validate_agent(&request.name)?;
    let default_config = json!({});
    let config = request.config.as_ref().unwrap_or(&default_config);
    if !organizations::exists(pool, organization_id).await? {
        return Err(OperationError::NotFound("organization"));
    }
    let runtime = agent_runtimes::get_by_id(pool, request.agent_runtime_id)
        .await?
        .filter(|runtime| runtime.organization_id == organization_id)
        .ok_or(OperationError::NotFound("agent runtime"))?;
    let adapter = runtime_registry.get(&runtime.kind)?;
    adapter.validate_runtime_config(&runtime.config)?;
    adapter.validate_agent_config(config)?;
    let mut tx = pool.begin().await?;
    let actor_id = Uuid::new_v4();
    actors::create(&mut *tx, actor_id, ActorKind::Agent).await?;
    let agent = agents::create(
        &mut *tx,
        Uuid::new_v4(),
        organization_id,
        actor_id,
        &request,
        config,
    )
    .await
    .map_err(|err| {
        if is_unique_violation(&err) {
            OperationError::Conflict {
                code: ErrorCode::AgentNameAlreadyExists,
                message: "agent name already exists",
            }
        } else {
            OperationError::Database(err)
        }
    })?;
    tx.commit().await?;
    Ok(agent)
}

pub async fn list_agents(pool: &PgPool, user_id: Uuid) -> Result<Vec<Agent>, OperationError> {
    Ok(agents::list_for_user(pool, user_id).await?)
}

pub async fn list_agents_for_organization(
    pool: &PgPool,
    organization_id: Uuid,
) -> Result<Vec<Agent>, OperationError> {
    Ok(agents::list_by_organization(pool, organization_id).await?)
}

pub async fn get_agent(pool: &PgPool, id: Uuid) -> Result<Agent, OperationError> {
    agents::get_by_id(pool, id)
        .await?
        .ok_or(OperationError::NotFound("agent"))
}

pub async fn get_organization_agent(
    pool: &PgPool,
    organization_id: Uuid,
    agent_id: Uuid,
) -> Result<Agent, OperationError> {
    agents::get_by_id(pool, agent_id)
        .await?
        .filter(|agent| agent.organization_id == organization_id)
        .ok_or(OperationError::NotFound("agent"))
}

pub async fn update_agent(
    pool: &PgPool,
    runtime_registry: &AgentRuntimeRegistry,
    id: Uuid,
    request: AgentUpdatable,
) -> Result<Agent, OperationError> {
    let existing = get_agent(pool, id).await?;
    let name = request.name.as_deref().unwrap_or(&existing.name);
    validate_agent(name)?;
    let runtime_id = request
        .agent_runtime_id
        .unwrap_or(existing.agent_runtime_id);
    let runtime = agent_runtimes::get_by_id(pool, runtime_id)
        .await?
        .filter(|runtime| runtime.organization_id == existing.organization_id)
        .ok_or(OperationError::NotFound("agent runtime"))?;
    let config = request.config.as_ref().unwrap_or(&existing.config);
    let adapter = runtime_registry.get(&runtime.kind)?;
    adapter.validate_runtime_config(&runtime.config)?;
    adapter.validate_agent_config(config)?;
    agents::update(pool, id, &existing, &request, config)
        .await
        .map_err(|err| {
            if is_unique_violation(&err) {
                OperationError::Conflict {
                    code: ErrorCode::AgentNameAlreadyExists,
                    message: "agent name already exists",
                }
            } else {
                OperationError::Database(err)
            }
        })?
        .ok_or(OperationError::NotFound("agent"))
}

pub async fn delete_agent(pool: &PgPool, id: Uuid) -> Result<Agent, OperationError> {
    agents::archive(pool, id)
        .await?
        .ok_or(OperationError::NotFound("agent"))
}
