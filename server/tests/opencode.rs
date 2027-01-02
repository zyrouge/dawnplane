mod common;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use dawnplane::agent_runtimes::{AgentRuntimeError, AgentRuntimeRegistry};
use dawnplane::infrastructure::postgres::{
    agent_runs,
    schema::{columns::*, tables::*},
};
use dawnplane::models::{
    ActorKind, Agent, AgentCreatable, AgentInvocable, AgentRuntime, AgentRuntimeCreatable,
    RunStatus, SessionStatus, TaskStatus, ValidationError,
};
use dawnplane::operations::{self, OperationError, ProcessAgentRunError};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpListener;
use url::Url;
use uuid::Uuid;

#[derive(Clone, Default)]
struct StubState {
    prompts: Arc<AtomicUsize>,
    fail_next_prompt: Arc<AtomicBool>,
    lose_next_ack: Arc<AtomicBool>,
    sessions: Arc<Mutex<HashMap<String, Vec<String>>>>,
    last_create_body: Arc<Mutex<Value>>,
}

async fn create_session(State(state): State<StubState>, Json(body): Json<Value>) -> Json<Value> {
    let id = body["id"].as_str().unwrap().to_owned();
    *state.last_create_body.lock().unwrap() = body;
    state
        .sessions
        .lock()
        .unwrap()
        .entry(id.clone())
        .or_default();
    Json(json!({ "data": { "id": id } }))
}

async fn prompt(
    State(state): State<StubState>,
    Path(session_id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    if state.fail_next_prompt.swap(false, Ordering::SeqCst) {
        return (StatusCode::BAD_REQUEST, "boom").into_response();
    }
    let id = body["id"].as_str().unwrap().to_owned();
    let mut sessions = state.sessions.lock().unwrap();
    let prompts = sessions.get_mut(&session_id).unwrap();
    if !prompts.contains(&id) {
        state.prompts.fetch_add(1, Ordering::SeqCst);
        prompts.push(id.clone());
    }
    if state.lose_next_ack.swap(false, Ordering::SeqCst) {
        return (StatusCode::INTERNAL_SERVER_ERROR, "lost acknowledgment").into_response();
    }
    Json(json!({ "data": { "id": id } })).into_response()
}

async fn wait() -> StatusCode {
    StatusCode::NO_CONTENT
}

async fn messages(State(state): State<StubState>, Path(session_id): Path<String>) -> Json<Value> {
    let sessions = state.sessions.lock().unwrap();
    let prompt = sessions[&session_id].last().unwrap();
    Json(json!({
        "data": [
            { "type": "idle", "outcome": "succeeded" },
            { "id": "msg_assistant", "type": "assistant", "content": [{ "type": "text", "text": "Done" }] },
            { "id": prompt, "type": "user" },
        ],
        "cursor": {}
    }))
}

async fn interrupt() -> Json<Value> {
    Json(json!({ "interrupted": true }))
}

async fn spawn_stub() -> (Url, StubState) {
    let state = StubState::default();
    let app = Router::new()
        .route("/api/session", post(create_session))
        .route("/api/session/{session_id}/prompt", post(prompt))
        .route("/api/experimental/session/{session_id}/wait", post(wait))
        .route("/api/session/{session_id}/message", get(messages))
        .route("/api/session/{session_id}/interrupt", post(interrupt))
        .with_state(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (Url::parse(&format!("http://{addr}")).unwrap(), state)
}

async fn create_task(
    pool: &PgPool,
    organization_id: Uuid,
    project_location: &str,
    task_location: Option<&str>,
) -> Uuid {
    let creator_id = Uuid::new_v4();
    let sql = format!("INSERT INTO {ACTORS} ({ID}, {KIND}) VALUES ($1, $2)");
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(creator_id)
        .bind(ActorKind::Human)
        .execute(pool)
        .await
        .unwrap();
    let project_id = Uuid::new_v4();
    let sql = format!(
        "INSERT INTO {PROJECTS} ({ID}, {ORGANIZATION_ID}, {NAME}, {LOCATION}) \
         VALUES ($1, $2, 'Test', $3)"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(project_id)
        .bind(organization_id)
        .bind(project_location)
        .execute(pool)
        .await
        .unwrap();
    let conversation_id = Uuid::new_v4();
    let sql = format!(
        "INSERT INTO {CONVERSATIONS} ({ID}, {ORGANIZATION_ID}, {TITLE}) \
         VALUES ($1, $2, 'Task')"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(conversation_id)
        .bind(organization_id)
        .execute(pool)
        .await
        .unwrap();
    let task_id = Uuid::new_v4();
    let sql = format!(
        "INSERT INTO {TASKS} \
         ({ID}, {PROJECT_ID}, {CONVERSATION_ID}, {TITLE}, {STATUS}, {CREATED_BY_ACTOR_ID}, {LOCATION}, {ORGANIZATION_ID}) \
         VALUES ($1, $2, $3, 'Task', $4, $5, $6, $7)"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(task_id)
        .bind(project_id)
        .bind(conversation_id)
        .bind(TaskStatus::Pending)
        .bind(creator_id)
        .bind(task_location)
        .bind(organization_id)
        .execute(pool)
        .await
        .unwrap();
    task_id
}

async fn create_organization(pool: &PgPool) -> Uuid {
    let organization_id = Uuid::new_v4();
    let sql = format!("INSERT INTO {ORGANIZATIONS} ({ID}, {NAME}) VALUES ($1, 'Org')");
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(organization_id)
        .execute(pool)
        .await
        .unwrap();
    organization_id
}

fn test_agent(config: Value) -> Agent {
    let now = Utc::now();
    Agent {
        id: Uuid::new_v4(),
        organization_id: Uuid::new_v4(),
        actor_id: Uuid::new_v4(),
        name: "coder".into(),
        description: String::new(),
        agent_runtime_id: Uuid::new_v4(),
        config,
        enabled: true,
        is_archived: false,
        created_at: now,
        updated_at: now,
    }
}

fn test_runtime(base_url: &str) -> AgentRuntime {
    let now = Utc::now();
    AgentRuntime {
        id: Uuid::new_v4(),
        organization_id: Uuid::new_v4(),
        name: "opencode".into(),
        kind: "opencode".into(),
        config: json!({ "base_url": base_url }),
        created_at: now,
        updated_at: now,
    }
}

async fn create_opencode_runtime(
    pool: &PgPool,
    registry: &AgentRuntimeRegistry,
    organization_id: Uuid,
    base_url: &str,
) -> AgentRuntime {
    operations::create_agent_runtime(
        pool,
        registry,
        organization_id,
        AgentRuntimeCreatable {
            name: format!("opencode-{}", Uuid::new_v4()),
            kind: "opencode".into(),
            config: Some(json!({ "base_url": base_url })),
        },
    )
    .await
    .unwrap()
}

async fn create_opencode_agent(
    pool: &PgPool,
    registry: &AgentRuntimeRegistry,
    organization_id: Uuid,
    agent_runtime_id: Uuid,
    name: &str,
    config: Option<Value>,
) -> Agent {
    operations::create_agent(
        pool,
        registry,
        organization_id,
        AgentCreatable {
            name: name.into(),
            description: String::new(),
            agent_runtime_id,
            config,
            enabled: true,
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn opencode_runtime_creates_session_invokes_and_interrupts() {
    let (base_url, stub) = spawn_stub().await;
    let registry = AgentRuntimeRegistry::new();
    let adapter = registry.get("opencode").unwrap();
    let runtime = test_runtime(base_url.as_str());
    let agent = test_agent(json!({ "agent": "build" }));
    assert!(
        registry
            .validate_runtime_config("opencode", &runtime.config)
            .is_ok()
    );
    assert!(
        registry
            .validate_agent_config("opencode", &agent.config)
            .is_ok()
    );
    let id = Uuid::new_v4();
    let session_id = adapter
        .ensure_session(&runtime, &agent, id, "/workspace")
        .await
        .unwrap();
    assert_eq!(session_id, format!("ses_{}", id.simple()));
    let create_body = stub.last_create_body.lock().unwrap().clone();
    assert_eq!(create_body["location"]["directory"], "/workspace");
    assert_eq!(create_body["agent"], "build");
    let output = adapter
        .invoke(&runtime, &agent, &session_id, Uuid::new_v4(), "Fix it")
        .await
        .unwrap();
    assert_eq!(output["text"], "Done");
    assert_eq!(output["message_id"], "msg_assistant");
    assert_eq!(stub.prompts.load(Ordering::SeqCst), 1);
    assert!(
        adapter
            .interrupt(&runtime, &agent, &session_id)
            .await
            .unwrap()
    );
    let error = registry.get("missing").err().unwrap();
    assert!(matches!(error, AgentRuntimeError::Unsupported(_)));
}

async fn setup_queue(pool: &PgPool) {
    dawnplane::infrastructure::apalis::initialize(pool)
        .await
        .unwrap();
}

#[sqlx::test]
async fn agent_invocation_queues_and_processes_runs_by_session(pool: PgPool) {
    setup_queue(&pool).await;
    let (base_url, stub) = spawn_stub().await;
    let registry = AgentRuntimeRegistry::new();
    let organization_id = create_organization(&pool).await;
    let runtime =
        create_opencode_runtime(&pool, &registry, organization_id, base_url.as_str()).await;
    let agent =
        create_opencode_agent(&pool, &registry, organization_id, runtime.id, "coder", None).await;
    let task_id = create_task(&pool, organization_id, "/workspace", None).await;
    let first = operations::invoke_agent(
        &pool,
        &registry,
        agent.id,
        AgentInvocable {
            prompt: "First".into(),
            task_id,
        },
    )
    .await
    .unwrap();
    assert_eq!(first.status, RunStatus::Queued);
    operations::process_agent_run(&pool, &registry, first.id)
        .await
        .unwrap();
    operations::process_agent_run(&pool, &registry, first.id)
        .await
        .unwrap();
    let first = operations::get_run(&pool, first.id).await.unwrap();
    assert_eq!(first.status, RunStatus::Succeeded);
    assert_eq!(first.output.unwrap()["text"], "Done");
    assert_eq!(stub.prompts.load(Ordering::SeqCst), 1);
    let second = operations::invoke_agent(
        &pool,
        &registry,
        agent.id,
        AgentInvocable {
            prompt: "Second".into(),
            task_id,
        },
    )
    .await
    .unwrap();
    operations::process_agent_run(&pool, &registry, second.id)
        .await
        .unwrap();
    let second = operations::get_run(&pool, second.id).await.unwrap();
    assert_eq!(second.status, RunStatus::Succeeded);
    assert_eq!(stub.sessions.lock().unwrap().len(), 1);
    assert_eq!(stub.prompts.load(Ordering::SeqCst), 2);
    let sql = format!(
        "SELECT {RUNTIME_SESSION_ID}, {STATUS}, {LOCATION} FROM {AGENT_SESSIONS} \
         WHERE {AGENT_ID} = $1"
    );
    let sessions: Vec<(Option<String>, SessionStatus, String)> =
        sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(agent.id)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(
        sessions[0].0,
        Some(format!("ses_{}", first.session_id.simple()))
    );
    assert_eq!(sessions[0].1, SessionStatus::Idle);
    assert_eq!(sessions[0].2, "/workspace");
    stub.fail_next_prompt.store(true, Ordering::SeqCst);
    let failed = operations::invoke_agent(
        &pool,
        &registry,
        agent.id,
        AgentInvocable {
            prompt: "Fail".into(),
            task_id,
        },
    )
    .await
    .unwrap();
    operations::process_agent_run(&pool, &registry, failed.id)
        .await
        .unwrap();
    let failed = operations::get_run(&pool, failed.id).await.unwrap();
    assert_eq!(failed.status, RunStatus::Failed);
    assert_eq!(failed.error.as_deref(), Some("runtime_rejected"));
    let sql = format!("SELECT {STATUS} FROM {AGENT_SESSIONS} WHERE {AGENT_ID} = $1");
    let status: SessionStatus = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(agent.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, SessionStatus::Failed);
}

#[sqlx::test]
async fn agents_share_a_runtime_and_keep_their_own_agent_configuration(pool: PgPool) {
    setup_queue(&pool).await;
    let (base_url, stub) = spawn_stub().await;
    let registry = AgentRuntimeRegistry::new();
    let organization_id = create_organization(&pool).await;
    let runtime =
        create_opencode_runtime(&pool, &registry, organization_id, base_url.as_str()).await;
    let first = create_opencode_agent(
        &pool,
        &registry,
        organization_id,
        runtime.id,
        "builder",
        Some(json!({ "agent": "build" })),
    )
    .await;
    let second = create_opencode_agent(
        &pool,
        &registry,
        organization_id,
        runtime.id,
        "planner",
        Some(json!({ "agent": "plan" })),
    )
    .await;
    let task_id = create_task(&pool, organization_id, "/workspace", None).await;
    for (agent, expected_agent) in [(&first, "build"), (&second, "plan")] {
        let run = operations::invoke_agent(
            &pool,
            &registry,
            agent.id,
            AgentInvocable {
                prompt: "Work".into(),
                task_id,
            },
        )
        .await
        .unwrap();
        operations::process_agent_run(&pool, &registry, run.id)
            .await
            .unwrap();
        assert_eq!(
            operations::get_run(&pool, run.id).await.unwrap().status,
            RunStatus::Succeeded
        );
        let create_body = stub.last_create_body.lock().unwrap().clone();
        assert_eq!(create_body["agent"], expected_agent);
    }
    assert_eq!(stub.sessions.lock().unwrap().len(), 2);
    let sql = format!("SELECT count(*) FROM {AGENT_RUNTIMES}");
    let runtime_count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(runtime_count, 1);
}

#[sqlx::test]
async fn agent_sessions_are_scoped_by_task(pool: PgPool) {
    setup_queue(&pool).await;
    let (base_url, stub) = spawn_stub().await;
    let registry = AgentRuntimeRegistry::new();
    let organization_id = create_organization(&pool).await;
    let runtime =
        create_opencode_runtime(&pool, &registry, organization_id, base_url.as_str()).await;
    let agent =
        create_opencode_agent(&pool, &registry, organization_id, runtime.id, "coder", None).await;
    let first_task = create_task(&pool, organization_id, "/workspace", None).await;
    let second_task = create_task(&pool, organization_id, "/workspace", Some("/override")).await;
    for task_id in [first_task, second_task] {
        let run = operations::invoke_agent(
            &pool,
            &registry,
            agent.id,
            AgentInvocable {
                prompt: "Work".into(),
                task_id,
            },
        )
        .await
        .unwrap();
        operations::process_agent_run(&pool, &registry, run.id)
            .await
            .unwrap();
        assert_eq!(
            operations::get_run(&pool, run.id).await.unwrap().status,
            RunStatus::Succeeded
        );
    }
    assert_eq!(stub.sessions.lock().unwrap().len(), 2);
    assert_eq!(stub.prompts.load(Ordering::SeqCst), 2);
    let sql = format!(
        "SELECT {RUNTIME_SESSION_ID}, {TASK_ID}, {LOCATION} FROM {AGENT_SESSIONS} \
         WHERE {AGENT_ID} = $1 ORDER BY {CREATED_AT}, {ID}"
    );
    let sessions: Vec<(Option<String>, Uuid, String)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(agent.id)
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(sessions.len(), 2);
    let task_ids: Vec<Uuid> = sessions.iter().map(|(_, task_id, _)| *task_id).collect();
    assert!(task_ids.contains(&first_task));
    assert!(task_ids.contains(&second_task));
    let locations: Vec<&str> = sessions
        .iter()
        .map(|(_, _, location)| location.as_str())
        .collect();
    assert!(locations.contains(&"/workspace"));
    assert!(locations.contains(&"/override"));
}

#[sqlx::test]
async fn invoke_rejects_unsupported_runtime_and_invalid_input(pool: PgPool) {
    let registry = AgentRuntimeRegistry::new();
    let organization_id = create_organization(&pool).await;
    let request = AgentRuntimeCreatable {
        name: "bad".into(),
        kind: "missing".into(),
        config: Some(json!({})),
    };
    assert!(matches!(
        operations::create_agent_runtime(&pool, &registry, organization_id, request).await,
        Err(OperationError::Runtime(AgentRuntimeError::Unsupported(_)))
    ));
    let (base_url, _) = spawn_stub().await;
    let registry = AgentRuntimeRegistry::new();
    let runtime =
        create_opencode_runtime(&pool, &registry, organization_id, base_url.as_str()).await;
    let agent = create_opencode_agent(
        &pool,
        &registry,
        organization_id,
        runtime.id,
        "prompt-check",
        None,
    )
    .await;
    let task_id = create_task(&pool, organization_id, "/workspace", None).await;
    let error = operations::invoke_agent(
        &pool,
        &registry,
        agent.id,
        AgentInvocable {
            prompt: "  ".into(),
            task_id,
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(
        error,
        OperationError::Validation(ValidationError::Empty { field: "prompt" })
    ));
    let error = operations::invoke_agent(
        &pool,
        &registry,
        agent.id,
        AgentInvocable {
            prompt: "Work".into(),
            task_id: Uuid::new_v4(),
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(error, OperationError::NotFound("task")));
}

#[sqlx::test]
async fn failed_enqueue_rolls_back_the_queued_run(pool: PgPool) {
    let (base_url, _) = spawn_stub().await;
    let registry = AgentRuntimeRegistry::new();
    let organization_id = create_organization(&pool).await;
    let runtime =
        create_opencode_runtime(&pool, &registry, organization_id, base_url.as_str()).await;
    let agent =
        create_opencode_agent(&pool, &registry, organization_id, runtime.id, "coder", None).await;
    let task_id = create_task(&pool, organization_id, "/workspace", None).await;
    let error = operations::invoke_agent(
        &pool,
        &registry,
        agent.id,
        AgentInvocable {
            prompt: "Work".into(),
            task_id,
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(error, OperationError::Scheduler(_)));
    for query in [
        format!("SELECT count(*) FROM {AGENT_RUNS}"),
        format!("SELECT count(*) FROM {AGENT_SESSIONS}"),
    ] {
        let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(query))
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
    }
}

#[sqlx::test]
async fn invocation_recovers_an_accepted_prompt_and_preserves_archived_history(pool: PgPool) {
    setup_queue(&pool).await;
    let (base_url, stub) = spawn_stub().await;
    let registry = AgentRuntimeRegistry::new();
    let organization_id = create_organization(&pool).await;
    let runtime =
        create_opencode_runtime(&pool, &registry, organization_id, base_url.as_str()).await;
    let agent =
        create_opencode_agent(&pool, &registry, organization_id, runtime.id, "coder", None).await;
    let foreign = create_task(&pool, create_organization(&pool).await, "/foreign", None).await;
    let error = operations::invoke_agent(
        &pool,
        &registry,
        agent.id,
        AgentInvocable {
            task_id: foreign,
            prompt: "Work".into(),
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(error, OperationError::NotFound("task")));
    assert!(stub.sessions.lock().unwrap().is_empty());

    let task_id = create_task(&pool, organization_id, "/workspace", None).await;
    let run = operations::invoke_agent(
        &pool,
        &registry,
        agent.id,
        AgentInvocable {
            task_id,
            prompt: "Work".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(run.status, RunStatus::Queued);
    assert!(
        operations::archive_organization(&pool, organization_id)
            .await
            .unwrap()
            .is_archived
    );
    let error = operations::invoke_agent(
        &pool,
        &registry,
        agent.id,
        AgentInvocable {
            task_id,
            prompt: "Again".into(),
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(error, OperationError::NotFound("task")));
    stub.lose_next_ack.store(true, Ordering::SeqCst);
    let error = operations::process_agent_run(&pool, &registry, run.id)
        .await
        .unwrap_err();
    assert!(matches!(error, ProcessAgentRunError::RetryAfter { .. }));
    let pending = operations::get_run(&pool, run.id).await.unwrap();
    assert_eq!(pending.status, RunStatus::Running);
    assert_eq!(pending.attempts, 1);
    assert!(pending.error.is_some());
    operations::process_agent_run(&pool, &registry, run.id)
        .await
        .unwrap();
    let recovered = operations::get_run(&pool, run.id).await.unwrap();
    assert_eq!(recovered.status, RunStatus::Succeeded);
    assert_eq!(recovered.attempts, 2);
    assert_eq!(stub.prompts.load(Ordering::SeqCst), 1);
    operations::process_agent_run(&pool, &registry, run.id)
        .await
        .unwrap();
    assert_eq!(stub.prompts.load(Ordering::SeqCst), 1);

    for (query, id) in [
        (
            format!("DELETE FROM {ORGANIZATIONS} WHERE {ID} = $1"),
            organization_id,
        ),
        (format!("DELETE FROM {AGENTS} WHERE {ID} = $1"), agent.id),
        (
            format!("DELETE FROM {AGENT_SESSIONS} WHERE {ID} = $1"),
            run.session_id,
        ),
    ] {
        let error = sqlx::query(sqlx::AssertSqlSafe(query))
            .bind(id)
            .execute(&pool)
            .await
            .unwrap_err();
        let code = error.as_database_error().unwrap().code();
        assert!(
            matches!(code.as_deref(), Some("23001" | "23503")),
            "{error}"
        );
    }
}

#[sqlx::test]
async fn stale_run_claim_cannot_release_or_complete_active_run(pool: PgPool) {
    setup_queue(&pool).await;
    let (base_url, _) = spawn_stub().await;
    let registry = AgentRuntimeRegistry::new();
    let organization_id = create_organization(&pool).await;
    let runtime =
        create_opencode_runtime(&pool, &registry, organization_id, base_url.as_str()).await;
    let agent =
        create_opencode_agent(&pool, &registry, organization_id, runtime.id, "coder", None).await;
    let task_id = create_task(&pool, organization_id, "/workspace", None).await;
    let run = operations::invoke_agent(
        &pool,
        &registry,
        agent.id,
        AgentInvocable {
            task_id,
            prompt: "Work".into(),
        },
    )
    .await
    .unwrap();
    let claim_id = Uuid::new_v4();
    let stale_claim_id = Uuid::new_v4();
    agent_runs::claim(&pool, run.id, claim_id, 60)
        .await
        .unwrap()
        .unwrap();
    assert!(
        !agent_runs::release_claim(&pool, run.id, stale_claim_id, RunStatus::Running, "stale",)
            .await
            .unwrap()
    );
    assert!(
        !agent_runs::complete(
            &pool,
            run.id,
            stale_claim_id,
            RunStatus::Failed,
            None,
            Some("stale"),
        )
        .await
        .unwrap()
    );
    assert_eq!(
        agent_runs::get_status(&pool, run.id).await.unwrap(),
        Some(RunStatus::Running)
    );
    assert!(
        agent_runs::complete(
            &pool,
            run.id,
            claim_id,
            RunStatus::Succeeded,
            Some(&json!({"text": "Done"})),
            None,
        )
        .await
        .unwrap()
    );
    let completed = operations::get_run(&pool, run.id).await.unwrap();
    assert_eq!(completed.status, RunStatus::Succeeded);
    assert_eq!(completed.output.unwrap()["text"], "Done");
    assert!(
        !agent_runs::complete(
            &pool,
            run.id,
            claim_id,
            RunStatus::Failed,
            None,
            Some("late"),
        )
        .await
        .unwrap()
    );
}

#[sqlx::test]
async fn exhausted_attempts_block_the_session_until_requeue(pool: PgPool) {
    setup_queue(&pool).await;
    let (base_url, stub) = spawn_stub().await;
    let registry = AgentRuntimeRegistry::new();
    let organization_id = create_organization(&pool).await;
    let runtime =
        create_opencode_runtime(&pool, &registry, organization_id, base_url.as_str()).await;
    let agent =
        create_opencode_agent(&pool, &registry, organization_id, runtime.id, "coder", None).await;
    let task_id = create_task(&pool, organization_id, "/workspace", None).await;
    let run = operations::invoke_agent(
        &pool,
        &registry,
        agent.id,
        AgentInvocable {
            task_id,
            prompt: "Work".into(),
        },
    )
    .await
    .unwrap();
    for attempt in 1..=5 {
        stub.lose_next_ack.store(true, Ordering::SeqCst);
        let result = operations::process_agent_run(&pool, &registry, run.id).await;
        if attempt < 5 {
            assert!(matches!(
                result,
                Err(ProcessAgentRunError::RetryAfter { .. })
            ));
        } else {
            result.unwrap();
        }
    }
    let pending = operations::get_run(&pool, run.id).await.unwrap();
    assert_eq!(pending.status, RunStatus::ReconciliationPending);
    assert_eq!(pending.attempts, 5);
    let error = operations::invoke_agent(
        &pool,
        &registry,
        agent.id,
        AgentInvocable {
            task_id,
            prompt: "Other".into(),
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(error, OperationError::Conflict { .. }));
    let requeued = operations::requeue_agent_run(&pool, run.id).await.unwrap();
    assert_eq!(requeued.status, RunStatus::Queued);
    let error = operations::requeue_agent_run(&pool, run.id)
        .await
        .unwrap_err();
    assert!(matches!(error, OperationError::Conflict { .. }));
    operations::process_agent_run(&pool, &registry, run.id)
        .await
        .unwrap();
    let completed = operations::get_run(&pool, run.id).await.unwrap();
    assert_eq!(completed.status, RunStatus::Succeeded);
    assert_eq!(completed.attempts, 1);
    assert_eq!(stub.prompts.load(Ordering::SeqCst), 1);
}

#[sqlx::test]
async fn concurrent_first_invocations_share_the_session_and_report_conflict(pool: PgPool) {
    setup_queue(&pool).await;
    let (base_url, stub) = spawn_stub().await;
    let registry = AgentRuntimeRegistry::new();
    let organization_id = create_organization(&pool).await;
    let runtime =
        create_opencode_runtime(&pool, &registry, organization_id, base_url.as_str()).await;
    let agent =
        create_opencode_agent(&pool, &registry, organization_id, runtime.id, "coder", None).await;
    let task_id = create_task(&pool, organization_id, "/workspace", None).await;
    let invoke = || {
        operations::invoke_agent(
            &pool,
            &registry,
            agent.id,
            AgentInvocable {
                task_id,
                prompt: "Work".into(),
            },
        )
    };
    let (first, second) = tokio::join!(invoke(), invoke());
    let run = match (first, second) {
        (Ok(run), Err(OperationError::Conflict { .. }))
        | (Err(OperationError::Conflict { .. }), Ok(run)) => run,
        other => panic!("expected one queued run and one conflict: {other:?}"),
    };
    operations::process_agent_run(&pool, &registry, run.id)
        .await
        .unwrap();
    assert_eq!(stub.sessions.lock().unwrap().len(), 1);
    assert_eq!(stub.prompts.load(Ordering::SeqCst), 1);
}

#[sqlx::test]
async fn apalis_worker_processes_a_persisted_run(pool: PgPool) {
    setup_queue(&pool).await;
    let (base_url, stub) = spawn_stub().await;
    let registry = AgentRuntimeRegistry::new();
    let organization_id = create_organization(&pool).await;
    let runtime =
        create_opencode_runtime(&pool, &registry, organization_id, base_url.as_str()).await;
    let agent =
        create_opencode_agent(&pool, &registry, organization_id, runtime.id, "coder", None).await;
    let task_id = create_task(&pool, organization_id, "/workspace", None).await;
    let run = operations::invoke_agent(
        &pool,
        &registry,
        agent.id,
        AgentInvocable {
            prompt: "Work".into(),
            task_id,
        },
    )
    .await
    .unwrap();
    stub.lose_next_ack.store(true, Ordering::SeqCst);
    let state = dawnplane::application::ApplicationState::new(
        pool.clone(),
        dawnplane::application::AuthenticationService::new(
            "dawnplane-test-jwt-secret-at-least-32-bytes",
        )
        .unwrap(),
        std::sync::Arc::new(common::MemoryCache::default()),
    );
    let worker = dawnplane::infrastructure::apalis::spawn_agent_worker(state.clone());
    let completed = tokio::time::timeout(std::time::Duration::from_secs(12), async {
        loop {
            let current = operations::get_run(&pool, run.id).await.unwrap();
            if current.status == RunStatus::Succeeded {
                break current;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await;
    worker.stop().await;
    assert_eq!(completed.unwrap().attempts, 2);
    assert_eq!(stub.prompts.load(Ordering::SeqCst), 1);
    let restarted_run = operations::invoke_agent(
        &pool,
        &registry,
        agent.id,
        AgentInvocable {
            prompt: "Restart".into(),
            task_id,
        },
    )
    .await
    .unwrap();
    let worker = dawnplane::infrastructure::apalis::spawn_agent_worker(state);
    let completed = tokio::time::timeout(std::time::Duration::from_secs(12), async {
        loop {
            let current = operations::get_run(&pool, restarted_run.id).await.unwrap();
            if current.status == RunStatus::Succeeded {
                break current;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await;
    worker.stop().await;
    assert!(completed.is_ok());
    let sql = format!("SELECT count(*) FROM {APALIS_JOBS} WHERE {JOB_TYPE} = $1");
    let jobs: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(dawnplane::infrastructure::apalis::AGENT_RUN_QUEUE)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(jobs, 2);
}
