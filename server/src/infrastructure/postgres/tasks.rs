use serde_json::Value;
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

use super::schema::{
    columns::{
        ASSIGNEE_AGENT_ID, COMPLETED_AT, CONVERSATION_ID, CREATED_AT, CREATED_BY_ACTOR_ID,
        DEPENDS_ON_TASK_ID, DESCRIPTION, ID, IS_ARCHIVED, LOCATION, METADATA, ORGANIZATION_ID,
        PARENT_TASK_ID, PROJECT_ID, STATUS, TASK_ID, TITLE, USER_ID,
    },
    tables::{
        CONVERSATIONS, ORGANIZATION_USERS, ORGANIZATIONS, PROJECTS, TASK_DEPENDENCIES, TASKS,
    },
};
use crate::models::{Task, TaskStatus};

pub async fn create_conversation<'e, E>(
    executor: E,
    id: Uuid,
    organization_id: Uuid,
    title: &str,
) -> Result<(), sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "INSERT INTO {CONVERSATIONS} ({ID}, {ORGANIZATION_ID}, {TITLE}) \
         VALUES ($1, $2, $3)"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(organization_id)
        .bind(title)
        .execute(executor)
        .await?;
    Ok(())
}

pub async fn conversation_exists<'e, E>(
    executor: E,
    organization_id: Uuid,
    id: Uuid,
) -> Result<bool, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "SELECT EXISTS(SELECT 1 FROM {CONVERSATIONS} \
         WHERE {ID} = $1 AND {ORGANIZATION_ID} = $2)"
    );
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(organization_id)
        .fetch_one(executor)
        .await
}

#[allow(clippy::too_many_arguments)]
pub async fn create<'e, E>(
    executor: E,
    id: Uuid,
    organization_id: Uuid,
    project_id: Uuid,
    conversation_id: Uuid,
    parent_task_id: Option<Uuid>,
    title: &str,
    description: &str,
    status: TaskStatus,
    created_by_actor_id: Uuid,
    assignee_agent_id: Option<Uuid>,
    location: Option<&str>,
    metadata: &Value,
    completed_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Task, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "INSERT INTO {TASKS} \
         ({ID}, {ORGANIZATION_ID}, {PROJECT_ID}, {CONVERSATION_ID}, {PARENT_TASK_ID}, \
          {TITLE}, {DESCRIPTION}, {STATUS}, {CREATED_BY_ACTOR_ID}, {ASSIGNEE_AGENT_ID}, \
          {LOCATION}, {METADATA}, {COMPLETED_AT}) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) RETURNING *"
    );
    sqlx::query_as::<_, Task>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(organization_id)
        .bind(project_id)
        .bind(conversation_id)
        .bind(parent_task_id)
        .bind(title)
        .bind(description)
        .bind(status)
        .bind(created_by_actor_id)
        .bind(assignee_agent_id)
        .bind(location)
        .bind(metadata)
        .bind(completed_at)
        .fetch_one(executor)
        .await
}

pub async fn get_by_id<'e, E>(executor: E, id: Uuid) -> Result<Option<Task>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!("SELECT * FROM {TASKS} WHERE {ID} = $1");
    sqlx::query_as::<_, Task>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(executor)
        .await
}

pub async fn archived_in_organization<'e, E>(
    executor: E,
    id: Uuid,
    organization_id: Uuid,
) -> Result<Option<bool>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql =
        format!("SELECT {IS_ARCHIVED} FROM {TASKS} WHERE {ID} = $1 AND {ORGANIZATION_ID} = $2");
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(organization_id)
        .fetch_optional(executor)
        .await
}

pub async fn list_for_user<'e, E>(executor: E, user_id: Uuid) -> Result<Vec<Task>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "SELECT t.* FROM {TASKS} AS t \
         JOIN {ORGANIZATION_USERS} AS ou ON ou.{ORGANIZATION_ID} = t.{ORGANIZATION_ID} \
         WHERE ou.{USER_ID} = $1 ORDER BY t.{CREATED_AT}, t.{ID}"
    );
    sqlx::query_as::<_, Task>(sqlx::AssertSqlSafe(sql))
        .bind(user_id)
        .fetch_all(executor)
        .await
}

pub async fn list_by_project<'e, E>(executor: E, project_id: Uuid) -> Result<Vec<Task>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "SELECT * FROM {TASKS} WHERE {PROJECT_ID} = $1 \
         ORDER BY {CREATED_AT}, {ID}"
    );
    sqlx::query_as::<_, Task>(sqlx::AssertSqlSafe(sql))
        .bind(project_id)
        .fetch_all(executor)
        .await
}

pub async fn update<'e, E>(executor: E, task: &Task) -> Result<Option<Task>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "UPDATE {TASKS} SET {TITLE} = $2, {DESCRIPTION} = $3, {STATUS} = $4, \
         {ASSIGNEE_AGENT_ID} = $5, {PARENT_TASK_ID} = $6, {LOCATION} = $7, {METADATA} = $8, \
         {COMPLETED_AT} = $9 WHERE {ID} = $1 RETURNING *"
    );
    sqlx::query_as::<_, Task>(sqlx::AssertSqlSafe(sql))
        .bind(task.id)
        .bind(&task.title)
        .bind(&task.description)
        .bind(task.status)
        .bind(task.assignee_agent_id)
        .bind(task.parent_task_id)
        .bind(task.location.as_deref())
        .bind(&task.metadata)
        .bind(task.completed_at)
        .fetch_optional(executor)
        .await
}

pub async fn archive(pool: &PgPool, id: Uuid) -> Result<Option<Task>, sqlx::Error> {
    let sql = format!("UPDATE {TASKS} SET {IS_ARCHIVED} = TRUE WHERE {ID} = $1 RETURNING *");
    sqlx::query_as::<_, Task>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn resolve_location<'e, E>(
    executor: E,
    task_id: Uuid,
    organization_id: Uuid,
) -> Result<Option<String>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "SELECT COALESCE(t.{LOCATION}, p.{LOCATION}) \
         FROM {TASKS} AS t \
         JOIN {PROJECTS} AS p ON p.{ID} = t.{PROJECT_ID} \
         JOIN {ORGANIZATIONS} AS o ON o.{ID} = t.{ORGANIZATION_ID} \
         WHERE t.{ID} = $1 AND t.{ORGANIZATION_ID} = $2 \
           AND NOT t.{IS_ARCHIVED} AND NOT p.{IS_ARCHIVED} AND NOT o.{IS_ARCHIVED} \
         FOR SHARE OF o"
    );
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(task_id)
        .bind(organization_id)
        .fetch_optional(executor)
        .await
}

pub async fn add_dependency(
    pool: &PgPool,
    task_id: Uuid,
    depends_on_task_id: Uuid,
) -> Result<(), sqlx::Error> {
    let mut retries = 2;
    loop {
        let mut tx = pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await?;
        let sql = format!(
            "INSERT INTO {TASK_DEPENDENCIES} ({ORGANIZATION_ID}, {TASK_ID}, {DEPENDS_ON_TASK_ID}) \
             VALUES ((SELECT {ORGANIZATION_ID} FROM {TASKS} WHERE {ID} = $1), $1, $2) \
             ON CONFLICT ({TASK_ID}, {DEPENDS_ON_TASK_ID}) DO NOTHING"
        );
        let result = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(task_id)
            .bind(depends_on_task_id)
            .execute(&mut *tx)
            .await;
        let result = match result {
            Ok(_) => tx.commit().await,
            Err(error) => {
                tx.rollback().await?;
                Err(error)
            }
        };
        if retries == 0
            || !result.as_ref().err().is_some_and(|error| {
                error
                    .as_database_error()
                    .and_then(|error| error.code())
                    .as_deref()
                    == Some("40001")
            })
        {
            return result;
        }
        retries -= 1;
    }
}
