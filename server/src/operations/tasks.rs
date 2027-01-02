use chrono::Utc;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::infrastructure::postgres::{agents, projects, tasks};
use crate::models::{
    Task, TaskCreatable, TaskStatus, TaskUpdatable, ValidationError, validate_task,
    validate_task_dependency, validate_task_location,
};

use super::error::OperationError;

pub async fn create_task(
    pool: &PgPool,
    creator_actor_id: Uuid,
    request: TaskCreatable,
) -> Result<Task, OperationError> {
    validate_task(&request.title)?;
    if let Some(location) = request.location.as_deref() {
        validate_task_location(location)?;
    }
    let project_id = request.project_id.ok_or(ValidationError::Invalid {
        field: "project_id",
        reason: "is required".into(),
    })?;
    let project = projects::get_by_id(pool, project_id)
        .await?
        .ok_or(OperationError::NotFound("project"))?;
    if request
        .organization_id
        .is_some_and(|organization_id| organization_id != project.organization_id)
    {
        return Err(OperationError::NotFound("project"));
    }
    if project.is_archived {
        return Err(OperationError::Validation(ValidationError::Invalid {
            field: "project",
            reason: "project is archived".into(),
        }));
    }
    if let Some(parent_task_id) = request.parent_task_id {
        let archived =
            tasks::archived_in_organization(pool, parent_task_id, project.organization_id)
                .await?
                .ok_or(OperationError::NotFound("parent task"))?;
        if archived {
            return Err(OperationError::Validation(ValidationError::Invalid {
                field: "parent task",
                reason: "parent task is archived".into(),
            }));
        }
    }
    if let Some(assignee_agent_id) = request.assignee_agent_id
        && !agents::exists_in_organization(pool, assignee_agent_id, project.organization_id).await?
    {
        return Err(OperationError::NotFound("agent"));
    }
    let status = request.status.unwrap_or(TaskStatus::Pending);
    let completed_at = (status == TaskStatus::Completed).then(Utc::now);
    let metadata = request.metadata.unwrap_or_else(|| json!({}));
    let mut tx = pool.begin().await?;
    let conversation_id = match request.conversation_id {
        Some(conversation_id) => {
            if !tasks::conversation_exists(&mut *tx, project.organization_id, conversation_id)
                .await?
            {
                return Err(OperationError::NotFound("conversation"));
            }
            conversation_id
        }
        None => {
            let conversation_id = Uuid::new_v4();
            tasks::create_conversation(
                &mut *tx,
                conversation_id,
                project.organization_id,
                &request.title,
            )
            .await?;
            conversation_id
        }
    };
    let task = tasks::create(
        &mut *tx,
        Uuid::new_v4(),
        project.organization_id,
        project.id,
        conversation_id,
        request.parent_task_id,
        &request.title,
        &request.description,
        status,
        creator_actor_id,
        request.assignee_agent_id,
        request.location.as_deref(),
        &metadata,
        completed_at,
    )
    .await?;
    tx.commit().await?;
    Ok(task)
}

pub async fn list_tasks_for_user(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Vec<Task>, OperationError> {
    Ok(tasks::list_for_user(pool, user_id).await?)
}

pub async fn list_tasks_for_project(
    pool: &PgPool,
    project_id: Uuid,
) -> Result<Vec<Task>, OperationError> {
    if !projects::exists(pool, project_id).await? {
        return Err(OperationError::NotFound("project"));
    }
    Ok(tasks::list_by_project(pool, project_id).await?)
}

pub async fn get_task(pool: &PgPool, id: Uuid) -> Result<Task, OperationError> {
    tasks::get_by_id(pool, id)
        .await?
        .ok_or(OperationError::NotFound("task"))
}

pub async fn update_task(
    pool: &PgPool,
    id: Uuid,
    request: TaskUpdatable,
) -> Result<Task, OperationError> {
    let existing = get_task(pool, id).await?;
    let title = request.title.as_deref().unwrap_or(&existing.title);
    validate_task(title)?;
    let description = request
        .description
        .as_deref()
        .unwrap_or(&existing.description);
    let status = request.status.unwrap_or(existing.status);
    let assignee_agent_id = match request.assignee_agent_id {
        Some(value) => value,
        None => existing.assignee_agent_id,
    };
    if let Some(assignee_agent_id) = assignee_agent_id
        && Some(assignee_agent_id) != existing.assignee_agent_id
        && !agents::exists_in_organization(pool, assignee_agent_id, existing.organization_id)
            .await?
    {
        return Err(OperationError::NotFound("agent"));
    }
    let parent_task_id = match request.parent_task_id {
        Some(value) => value,
        None => existing.parent_task_id,
    };
    if let Some(parent_task_id) = parent_task_id
        && Some(parent_task_id) != existing.parent_task_id
    {
        validate_task_dependency(existing.id, parent_task_id)?;
        tasks::archived_in_organization(pool, parent_task_id, existing.organization_id)
            .await?
            .ok_or(OperationError::NotFound("parent task"))?;
    }
    let location = match request.location {
        Some(value) => value,
        None => existing.location,
    };
    if let Some(location) = location.as_deref() {
        validate_task_location(location)?;
    }
    let metadata = request.metadata.unwrap_or(existing.metadata);
    let completed_at = if status == TaskStatus::Completed {
        if existing.status == TaskStatus::Completed {
            existing.completed_at.or_else(|| Some(Utc::now()))
        } else {
            Some(Utc::now())
        }
    } else {
        None
    };
    let updated = Task {
        title: title.to_owned(),
        description: description.to_owned(),
        status,
        assignee_agent_id,
        parent_task_id,
        location,
        metadata,
        completed_at,
        ..existing
    };
    tasks::update(pool, &updated)
        .await?
        .ok_or(OperationError::NotFound("task"))
}

pub async fn delete_task(pool: &PgPool, id: Uuid) -> Result<Task, OperationError> {
    tasks::archive(pool, id)
        .await?
        .ok_or(OperationError::NotFound("task"))
}
