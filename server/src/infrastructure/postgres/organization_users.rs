use sqlx::PgExecutor;
use uuid::Uuid;

use super::schema::{
    columns::{ACTOR_ID, CREATED_AT, EMAIL, ID, NAME, ORGANIZATION_ID, ROLE, UPDATED_AT, USER_ID},
    tables::{ORGANIZATION_USERS, USERS},
};
use crate::models::{OrganizationRole, User};

#[derive(sqlx::FromRow)]
struct MemberRow {
    #[sqlx(flatten)]
    user: User,
    role: OrganizationRole,
}

impl MemberRow {
    fn into_member(self) -> (User, OrganizationRole) {
        (self.user, self.role)
    }
}

pub async fn list_members<'e, E>(
    executor: E,
    organization_id: Uuid,
) -> Result<Vec<(User, OrganizationRole)>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "SELECT u.{ID}, u.{ACTOR_ID}, u.{EMAIL}, u.{NAME}, u.{CREATED_AT}, u.{UPDATED_AT}, ou.{ROLE} \
         FROM {USERS} AS u \
         JOIN {ORGANIZATION_USERS} AS ou ON ou.{USER_ID} = u.{ID} \
         WHERE ou.{ORGANIZATION_ID} = $1 \
         ORDER BY u.{CREATED_AT}, u.{ID}"
    );
    let rows: Vec<MemberRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(organization_id)
        .fetch_all(executor)
        .await?;
    Ok(rows.into_iter().map(MemberRow::into_member).collect())
}

pub async fn get_member<'e, E>(
    executor: E,
    organization_id: Uuid,
    user_id: Uuid,
) -> Result<Option<(User, OrganizationRole)>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "SELECT u.{ID}, u.{ACTOR_ID}, u.{EMAIL}, u.{NAME}, u.{CREATED_AT}, u.{UPDATED_AT}, ou.{ROLE} \
         FROM {USERS} AS u \
         JOIN {ORGANIZATION_USERS} AS ou ON ou.{USER_ID} = u.{ID} \
         WHERE ou.{ORGANIZATION_ID} = $1 AND u.{ID} = $2"
    );
    let row: Option<MemberRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(organization_id)
        .bind(user_id)
        .fetch_optional(executor)
        .await?;
    Ok(row.map(MemberRow::into_member))
}

pub async fn update_role<'e, E>(
    executor: E,
    organization_id: Uuid,
    user_id: Uuid,
    role: OrganizationRole,
) -> Result<bool, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "UPDATE {ORGANIZATION_USERS} SET {ROLE} = $3 \
         WHERE {ORGANIZATION_ID} = $1 AND {USER_ID} = $2"
    );
    Ok(sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(organization_id)
        .bind(user_id)
        .bind(role)
        .execute(executor)
        .await?
        .rows_affected()
        > 0)
}

pub async fn delete<'e, E>(
    executor: E,
    organization_id: Uuid,
    user_id: Uuid,
) -> Result<bool, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "DELETE FROM {ORGANIZATION_USERS} \
         WHERE {ORGANIZATION_ID} = $1 AND {USER_ID} = $2"
    );
    Ok(sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(organization_id)
        .bind(user_id)
        .execute(executor)
        .await?
        .rows_affected()
        > 0)
}

pub async fn get_role<'e, E>(
    executor: E,
    organization_id: Uuid,
    user_id: Uuid,
) -> Result<Option<OrganizationRole>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "SELECT {ROLE} FROM {ORGANIZATION_USERS} \
         WHERE {ORGANIZATION_ID} = $1 AND {USER_ID} = $2"
    );
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(organization_id)
        .bind(user_id)
        .fetch_optional(executor)
        .await
}

pub async fn get_max_shared_role<'e, E>(
    executor: E,
    user_id: Uuid,
    target_user_id: Uuid,
) -> Result<Option<OrganizationRole>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "SELECT caller.{ROLE} FROM {ORGANIZATION_USERS} AS caller \
         JOIN {ORGANIZATION_USERS} AS target \
           ON target.{ORGANIZATION_ID} = caller.{ORGANIZATION_ID} \
         WHERE caller.{USER_ID} = $1 AND target.{USER_ID} = $2"
    );
    let roles = sqlx::query_scalar::<_, OrganizationRole>(sqlx::AssertSqlSafe(sql))
        .bind(user_id)
        .bind(target_user_id)
        .fetch_all(executor)
        .await?;
    Ok(roles.into_iter().max_by_key(|role| role.as_i32()))
}

pub async fn create<'e, E>(
    executor: E,
    organization_id: Uuid,
    user_id: Uuid,
    role: OrganizationRole,
) -> Result<(), sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let sql = format!(
        "INSERT INTO {ORGANIZATION_USERS} ({ORGANIZATION_ID}, {USER_ID}, {ROLE}) \
         VALUES ($1, $2, $3)"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(organization_id)
        .bind(user_id)
        .bind(role)
        .execute(executor)
        .await?;
    Ok(())
}
