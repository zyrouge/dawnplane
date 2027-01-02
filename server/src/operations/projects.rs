use sqlx::PgPool;
use uuid::Uuid;

use crate::infrastructure::postgres::{organizations, projects};
use crate::models::{
    Project, ProjectCreatable, ProjectUpdatable, ValidationError, validate_project,
    validate_project_location, validate_project_name,
};

use super::error::OperationError;

pub async fn create_project(
    pool: &PgPool,
    organization_id: Option<Uuid>,
    request: ProjectCreatable,
) -> Result<Project, OperationError> {
    validate_project(&request.name, &request.location)?;
    let organization_id =
        organization_id
            .or(request.organization_id)
            .ok_or(ValidationError::Invalid {
                field: "organization_id",
                reason: "is required".into(),
            })?;
    if !organizations::exists(pool, organization_id).await? {
        return Err(OperationError::NotFound("organization"));
    }
    Ok(projects::create(
        pool,
        Uuid::new_v4(),
        organization_id,
        &request.name,
        &request.location,
    )
    .await?)
}

pub async fn list_projects_for_user(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Vec<Project>, OperationError> {
    Ok(projects::list_for_user(pool, user_id).await?)
}

pub async fn list_projects_for_organization(
    pool: &PgPool,
    organization_id: Uuid,
) -> Result<Vec<Project>, OperationError> {
    if !organizations::exists(pool, organization_id).await? {
        return Err(OperationError::NotFound("organization"));
    }
    Ok(projects::list_by_organization(pool, organization_id).await?)
}

pub async fn get_project(pool: &PgPool, id: Uuid) -> Result<Project, OperationError> {
    projects::get_by_id(pool, id)
        .await?
        .ok_or(OperationError::NotFound("project"))
}

pub async fn update_project(
    pool: &PgPool,
    id: Uuid,
    request: ProjectUpdatable,
) -> Result<Project, OperationError> {
    get_project(pool, id).await?;
    if let Some(name) = request.name.as_deref() {
        validate_project_name(name)?;
    }
    if let Some(location) = request.location.as_deref() {
        validate_project_location(location)?;
    }
    projects::update(
        pool,
        id,
        request.name.as_deref(),
        request.location.as_deref(),
    )
    .await?
    .ok_or(OperationError::NotFound("project"))
}

pub async fn delete_project(pool: &PgPool, id: Uuid) -> Result<Project, OperationError> {
    projects::archive(pool, id)
        .await?
        .ok_or(OperationError::NotFound("project"))
}
