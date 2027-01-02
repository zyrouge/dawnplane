use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

use super::schema::{
    columns::{CREATED_AT, ID, IS_ARCHIVED, LOCATION, NAME, ORGANIZATION_ID, USER_ID},
    tables::{ORGANIZATION_USERS, PROJECTS},
};
use crate::models::Project;

pub async fn create<'e, E>(
    executor: E,
    id: Uuid,
    organization_id: Uuid,
    name: &str,
    location: &str,
) -> Result<Project, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "INSERT INTO {PROJECTS} ({ID}, {ORGANIZATION_ID}, {NAME}, {LOCATION}) \
         VALUES ($1, $2, $3, $4) RETURNING *"
    );
    sqlx::query_as::<_, Project>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(organization_id)
        .bind(name)
        .bind(location)
        .fetch_one(executor)
        .await
}

pub async fn exists<'e, E>(executor: E, id: Uuid) -> Result<bool, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!("SELECT EXISTS(SELECT 1 FROM {PROJECTS} WHERE {ID} = $1)");
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_one(executor)
        .await
}

pub async fn get_by_id<'e, E>(executor: E, id: Uuid) -> Result<Option<Project>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!("SELECT * FROM {PROJECTS} WHERE {ID} = $1");
    sqlx::query_as::<_, Project>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(executor)
        .await
}

pub async fn list_for_user<'e, E>(executor: E, user_id: Uuid) -> Result<Vec<Project>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "SELECT p.* FROM {PROJECTS} AS p \
         JOIN {ORGANIZATION_USERS} AS ou ON ou.{ORGANIZATION_ID} = p.{ORGANIZATION_ID} \
         WHERE ou.{USER_ID} = $1 ORDER BY p.{CREATED_AT}, p.{ID}"
    );
    sqlx::query_as::<_, Project>(sqlx::AssertSqlSafe(sql))
        .bind(user_id)
        .fetch_all(executor)
        .await
}

pub async fn list_by_organization<'e, E>(
    executor: E,
    organization_id: Uuid,
) -> Result<Vec<Project>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "SELECT * FROM {PROJECTS} WHERE {ORGANIZATION_ID} = $1 \
         ORDER BY {CREATED_AT}, {ID}"
    );
    sqlx::query_as::<_, Project>(sqlx::AssertSqlSafe(sql))
        .bind(organization_id)
        .fetch_all(executor)
        .await
}

pub async fn update(
    pool: &PgPool,
    id: Uuid,
    name: Option<&str>,
    location: Option<&str>,
) -> Result<Option<Project>, sqlx::Error> {
    let sql = format!(
        "UPDATE {PROJECTS} SET {NAME} = COALESCE($2, {NAME}), \
         {LOCATION} = COALESCE($3, {LOCATION}) WHERE {ID} = $1 RETURNING *"
    );
    sqlx::query_as::<_, Project>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(name)
        .bind(location)
        .fetch_optional(pool)
        .await
}

pub async fn archive(pool: &PgPool, id: Uuid) -> Result<Option<Project>, sqlx::Error> {
    let sql = format!("UPDATE {PROJECTS} SET {IS_ARCHIVED} = TRUE WHERE {ID} = $1 RETURNING *");
    sqlx::query_as::<_, Project>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(pool)
        .await
}
