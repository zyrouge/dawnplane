use sqlx::PgPool;
use uuid::Uuid;

use super::ErrorCode;
use crate::infrastructure::postgres::{actors, organization_users, organizations, users};
use crate::models::{
    ActorKind, MemberCreatable, OrganizationMember, OrganizationRole, User, UserCreatable,
    validate_user,
};

use super::error::{OperationError, is_unique_violation};

pub async fn create_user(pool: &PgPool, request: UserCreatable) -> Result<User, OperationError> {
    validate_user(&request.name, &request.email)?;
    if !organizations::exists(pool, request.organization_id).await? {
        return Err(OperationError::NotFound("organization"));
    }
    let mut tx = pool.begin().await?;
    let actor_id = Uuid::new_v4();
    actors::create(&mut *tx, actor_id, ActorKind::Human).await?;
    let user_id = Uuid::new_v4();
    let user = users::create(&mut *tx, user_id, actor_id, &request.email, &request.name)
        .await
        .map_err(|err| {
            if is_unique_violation(&err) {
                OperationError::Conflict {
                    code: ErrorCode::EmailAlreadyExists,
                    message: "email already exists",
                }
            } else {
                OperationError::Database(err)
            }
        })?;
    organization_users::create(&mut *tx, request.organization_id, user_id, request.role).await?;
    tx.commit().await?;
    Ok(user)
}

pub async fn get_user(pool: &PgPool, id: Uuid) -> Result<User, OperationError> {
    users::get_by_id(pool, id)
        .await?
        .ok_or(OperationError::NotFound("user"))
}

pub async fn list_users(pool: &PgPool, organization_id: Uuid) -> Result<Vec<User>, OperationError> {
    if !organizations::exists(pool, organization_id).await? {
        return Err(OperationError::NotFound("organization"));
    }
    Ok(users::list_by_organization(pool, organization_id).await?)
}

pub async fn list_members(
    pool: &PgPool,
    organization_id: Uuid,
) -> Result<Vec<OrganizationMember>, OperationError> {
    if !organizations::exists(pool, organization_id).await? {
        return Err(OperationError::NotFound("organization"));
    }
    let members = organization_users::list_members(pool, organization_id).await?;
    Ok(members
        .into_iter()
        .map(|(user, role)| OrganizationMember {
            user,
            organization_id,
            role,
        })
        .collect())
}

pub async fn get_member(
    pool: &PgPool,
    organization_id: Uuid,
    user_id: Uuid,
) -> Result<OrganizationMember, OperationError> {
    let (user, role) = organization_users::get_member(pool, organization_id, user_id)
        .await?
        .ok_or(OperationError::NotFound("member"))?;
    Ok(OrganizationMember {
        user,
        organization_id,
        role,
    })
}

pub async fn create_member(
    pool: &PgPool,
    actor_role: OrganizationRole,
    organization_id: Uuid,
    request: MemberCreatable,
) -> Result<OrganizationMember, OperationError> {
    if !actor_role.can_assign(request.role) {
        return Err(OperationError::Forbidden);
    }
    let user = create_user(
        pool,
        UserCreatable {
            organization_id,
            role: request.role,
            email: request.email,
            name: request.name,
        },
    )
    .await?;
    Ok(OrganizationMember {
        user,
        organization_id,
        role: request.role,
    })
}

pub async fn update_member(
    pool: &PgPool,
    actor_role: OrganizationRole,
    organization_id: Uuid,
    user_id: Uuid,
    role: OrganizationRole,
) -> Result<OrganizationMember, OperationError> {
    let (user, existing_role) = organization_users::get_member(pool, organization_id, user_id)
        .await?
        .ok_or(OperationError::NotFound("member"))?;
    if !actor_role.can_assign(existing_role) || !actor_role.can_assign(role) {
        return Err(OperationError::Forbidden);
    }
    if !organization_users::update_role(pool, organization_id, user_id, role).await? {
        return Err(OperationError::NotFound("member"));
    }
    Ok(OrganizationMember {
        user,
        organization_id,
        role,
    })
}

pub async fn delete_member(
    pool: &PgPool,
    actor_role: OrganizationRole,
    organization_id: Uuid,
    user_id: Uuid,
) -> Result<(), OperationError> {
    let (_, existing_role) = organization_users::get_member(pool, organization_id, user_id)
        .await?
        .ok_or(OperationError::NotFound("member"))?;
    if !actor_role.can_assign(existing_role) {
        return Err(OperationError::Forbidden);
    }
    if !organization_users::delete(pool, organization_id, user_id).await? {
        return Err(OperationError::NotFound("member"));
    }
    Ok(())
}
