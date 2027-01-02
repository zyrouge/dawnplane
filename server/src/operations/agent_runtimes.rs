use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::ErrorCode;
use crate::agent_runtimes::AgentRuntimeRegistry;
use crate::infrastructure::postgres::{agent_runtimes, organizations};
use crate::models::{
    AgentRuntime, AgentRuntimeCreatable, AgentRuntimeUpdatable, validate_agent_runtime,
};

use super::error::{OperationError, is_unique_violation};

pub async fn create_agent_runtime(
    pool: &PgPool,
    registry: &AgentRuntimeRegistry,
    organization_id: Uuid,
    request: AgentRuntimeCreatable,
) -> Result<AgentRuntime, OperationError> {
    validate_agent_runtime(&request.name)?;
    let default_config = json!({});
    let config = request.config.as_ref().unwrap_or(&default_config);
    registry.validate_runtime_config(&request.kind, config)?;
    if !organizations::exists(pool, organization_id).await? {
        return Err(OperationError::NotFound("organization"));
    }
    agent_runtimes::create(pool, Uuid::new_v4(), organization_id, &request, config)
        .await
        .map_err(|err| {
            if is_unique_violation(&err) {
                OperationError::Conflict {
                    code: ErrorCode::AgentRuntimeNameAlreadyExists,
                    message: "agent runtime name already exists",
                }
            } else {
                OperationError::Database(err)
            }
        })
}

pub async fn list_agent_runtimes(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Vec<AgentRuntime>, OperationError> {
    Ok(agent_runtimes::list_for_user(pool, user_id).await?)
}

pub async fn list_agent_runtimes_for_organization(
    pool: &PgPool,
    organization_id: Uuid,
) -> Result<Vec<AgentRuntime>, OperationError> {
    Ok(agent_runtimes::list_by_organization(pool, organization_id).await?)
}

pub async fn get_agent_runtime(pool: &PgPool, id: Uuid) -> Result<AgentRuntime, OperationError> {
    agent_runtimes::get_by_id(pool, id)
        .await?
        .ok_or(OperationError::NotFound("agent runtime"))
}

pub async fn get_organization_agent_runtime(
    pool: &PgPool,
    organization_id: Uuid,
    runtime_id: Uuid,
) -> Result<AgentRuntime, OperationError> {
    agent_runtimes::get_by_id(pool, runtime_id)
        .await?
        .filter(|runtime| runtime.organization_id == organization_id)
        .ok_or(OperationError::NotFound("agent runtime"))
}

pub async fn update_agent_runtime(
    pool: &PgPool,
    registry: &AgentRuntimeRegistry,
    id: Uuid,
    request: AgentRuntimeUpdatable,
) -> Result<AgentRuntime, OperationError> {
    let existing = get_agent_runtime(pool, id).await?;
    let name = request.name.as_deref().unwrap_or(&existing.name);
    let kind = request.kind.as_deref().unwrap_or(&existing.kind);
    let config = request.config.as_ref().unwrap_or(&existing.config);
    validate_agent_runtime(name)?;
    registry.validate_runtime_config(kind, config)?;
    agent_runtimes::update(pool, id, name, kind, config)
        .await
        .map_err(|err| {
            if is_unique_violation(&err) {
                OperationError::Conflict {
                    code: ErrorCode::AgentRuntimeNameAlreadyExists,
                    message: "agent runtime name already exists",
                }
            } else {
                OperationError::Database(err)
            }
        })?
        .ok_or(OperationError::NotFound("agent runtime"))
}

pub async fn delete_agent_runtime(pool: &PgPool, id: Uuid) -> Result<(), OperationError> {
    get_agent_runtime(pool, id).await?;
    agent_runtimes::delete(pool, id).await.map_err(|err| {
        let in_use = err.as_database_error().is_some_and(|db| {
            db.is_foreign_key_violation() || db.code().as_deref() == Some("23001")
        });
        if in_use {
            OperationError::Conflict {
                code: ErrorCode::AgentRuntimeInUse,
                message: "agent runtime is in use",
            }
        } else {
            OperationError::Database(err)
        }
    })?;
    Ok(())
}
