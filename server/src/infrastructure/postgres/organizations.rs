use sqlx::PgExecutor;
use uuid::Uuid;

use super::schema::{
    columns::{CREATED_AT, ID, IS_ARCHIVED, NAME, ORGANIZATION_ID, USER_ID},
    tables::{ORGANIZATION_USERS, ORGANIZATIONS},
};
use crate::models::Organization;

pub async fn list_for_user<'e, E>(
    executor: E,
    user_id: Uuid,
) -> Result<Vec<Organization>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "SELECT o.* FROM {ORGANIZATIONS} AS o \
         JOIN {ORGANIZATION_USERS} AS ou ON ou.{ORGANIZATION_ID} = o.{ID} \
         WHERE ou.{USER_ID} = $1 ORDER BY o.{CREATED_AT}, o.{ID}"
    );
    sqlx::query_as::<_, Organization>(sqlx::AssertSqlSafe(sql))
        .bind(user_id)
        .fetch_all(executor)
        .await
}

pub async fn update(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    name: &str,
) -> Result<Option<Organization>, sqlx::Error> {
    let sql = format!("UPDATE {ORGANIZATIONS} SET {NAME} = $2 WHERE {ID} = $1 RETURNING *");
    sqlx::query_as::<_, Organization>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(name)
        .fetch_optional(executor)
        .await
}

pub async fn archive(pool: &sqlx::PgPool, id: Uuid) -> Result<Option<Organization>, sqlx::Error> {
    let sql =
        format!("UPDATE {ORGANIZATIONS} SET {IS_ARCHIVED} = TRUE WHERE {ID} = $1 RETURNING *");
    sqlx::query_as::<_, Organization>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn create<'e, E>(executor: E, id: Uuid, name: &str) -> Result<Organization, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!("INSERT INTO {ORGANIZATIONS} ({ID}, {NAME}) VALUES ($1, $2) RETURNING *");
    sqlx::query_as::<_, Organization>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(name)
        .fetch_one(executor)
        .await
}

pub async fn exists<'e, E>(executor: E, id: Uuid) -> Result<bool, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!("SELECT EXISTS(SELECT 1 FROM {ORGANIZATIONS} WHERE {ID} = $1)");
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_one(executor)
        .await
}

pub async fn get_by_id<'e, E>(executor: E, id: Uuid) -> Result<Option<Organization>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!("SELECT * FROM {ORGANIZATIONS} WHERE {ID} = $1");
    sqlx::query_as::<_, Organization>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(executor)
        .await
}
