use serde_json::Value;
use sqlx::PgExecutor;
use uuid::Uuid;

use super::schema::{
    columns::{
        AGENT_ID, ATTEMPTS, CLAIM_ID, ERROR, FINISHED_AT, ID, INPUT, LEASE_EXPIRES_AT,
        ORGANIZATION_ID, OUTPUT, SESSION_ID, STARTED_AT, STATUS,
    },
    tables::AGENT_RUNS,
};
use crate::models::{AgentRun, RunStatus};

pub async fn create_queued<'e, E>(
    executor: E,
    id: Uuid,
    organization_id: Uuid,
    agent_id: Uuid,
    session_id: Uuid,
    input: &Value,
) -> Result<AgentRun, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "INSERT INTO {AGENT_RUNS} \
         ({ID}, {ORGANIZATION_ID}, {AGENT_ID}, {SESSION_ID}, {STATUS}, {INPUT}) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING *"
    );
    sqlx::query_as::<_, AgentRun>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(organization_id)
        .bind(agent_id)
        .bind(session_id)
        .bind(RunStatus::Queued)
        .bind(input)
        .fetch_one(executor)
        .await
}

pub async fn get_by_id<'e, E>(executor: E, id: Uuid) -> Result<Option<AgentRun>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!("SELECT * FROM {AGENT_RUNS} WHERE {ID} = $1");
    sqlx::query_as::<_, AgentRun>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(executor)
        .await
}

pub async fn get_status<'e, E>(executor: E, id: Uuid) -> Result<Option<RunStatus>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!("SELECT {STATUS} FROM {AGENT_RUNS} WHERE {ID} = $1");
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(executor)
        .await
}

pub async fn claim<'e, E>(
    executor: E,
    id: Uuid,
    claim_id: Uuid,
    lease_seconds: i32,
) -> Result<Option<AgentRun>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "UPDATE {AGENT_RUNS} \
         SET {STATUS} = $2, {STARTED_AT} = COALESCE({STARTED_AT}, now()), {ATTEMPTS} = {ATTEMPTS} + 1, \
             {CLAIM_ID} = $3, {LEASE_EXPIRES_AT} = now() + make_interval(secs => $4) \
         WHERE {ID} = $1 AND ({STATUS} = $5 OR \
             ({STATUS} = $2 AND ({LEASE_EXPIRES_AT} IS NULL OR {LEASE_EXPIRES_AT} <= now()))) \
         RETURNING *"
    );
    sqlx::query_as::<_, AgentRun>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(RunStatus::Running)
        .bind(claim_id)
        .bind(lease_seconds)
        .bind(RunStatus::Queued)
        .fetch_optional(executor)
        .await
}

pub async fn complete<'e, E>(
    executor: E,
    id: Uuid,
    claim_id: Uuid,
    status: RunStatus,
    output: Option<&Value>,
    error: Option<&str>,
) -> Result<bool, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "UPDATE {AGENT_RUNS} \
         SET {STATUS} = $3, {OUTPUT} = $4, {ERROR} = $5, {FINISHED_AT} = now(), \
             {CLAIM_ID} = NULL, {LEASE_EXPIRES_AT} = NULL \
         WHERE {ID} = $1 AND {CLAIM_ID} = $2"
    );
    Ok(sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(claim_id)
        .bind(status)
        .bind(output)
        .bind(error)
        .execute(executor)
        .await?
        .rows_affected()
        != 0)
}

pub async fn release_claim<'e, E>(
    executor: E,
    id: Uuid,
    claim_id: Uuid,
    status: RunStatus,
    error: &str,
) -> Result<bool, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "UPDATE {AGENT_RUNS} \
         SET {STATUS} = $3, {ERROR} = $4, {CLAIM_ID} = NULL, {LEASE_EXPIRES_AT} = NULL \
         WHERE {ID} = $1 AND {CLAIM_ID} = $2"
    );
    Ok(sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(claim_id)
        .bind(status)
        .bind(error)
        .execute(executor)
        .await?
        .rows_affected()
        != 0)
}

pub async fn prepare_requeue<'e, E>(executor: E, id: Uuid) -> Result<Option<AgentRun>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "UPDATE {AGENT_RUNS} \
         SET {STATUS} = $2, {ERROR} = NULL, {ATTEMPTS} = 0, {STARTED_AT} = NULL, {FINISHED_AT} = NULL, \
             {CLAIM_ID} = NULL, {LEASE_EXPIRES_AT} = NULL \
         WHERE {ID} = $1 AND {STATUS} = $3 RETURNING *"
    );
    sqlx::query_as::<_, AgentRun>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(RunStatus::Queued)
        .bind(RunStatus::ReconciliationPending)
        .fetch_optional(executor)
        .await
}
