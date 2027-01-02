use async_trait::async_trait;
use reqwest::Response;
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::agent_runtimes::{AgentRuntimeAdapter, AgentRuntimeError};
use crate::models::{
    Agent, AgentRuntime, OpenCodeAgentConfiguration, OpenCodeRuntimeConfiguration,
};

pub struct OpenCodeAgentRuntime {
    client: reqwest::Client,
}

impl OpenCodeAgentRuntime {
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::new(),
        }
    }

    fn configuration(
        runtime: &AgentRuntime,
        agent: &Agent,
    ) -> Result<(Url, OpenCodeAgentConfiguration), AgentRuntimeError> {
        let (_, base_url) = OpenCodeRuntimeConfiguration::parse_with_base_url(&runtime.config)?;
        let agent_config = OpenCodeAgentConfiguration::parse(&agent.config)?;
        Ok((base_url, agent_config))
    }

    fn endpoint(base: &Url, path: &str) -> Result<Url, AgentRuntimeError> {
        Url::parse(&format!("{}{}", base.as_str().trim_end_matches('/'), path)).map_err(|err| {
            AgentRuntimeError::InvalidResponse(format!("invalid upstream URL: {err}"))
        })
    }

    async fn check_success(response: Response) -> Result<Response, AgentRuntimeError> {
        if response.status().is_success() {
            return Ok(response);
        }
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        let message = format!("OpenCode returned {status}: {body}");
        if matches!(status.as_u16(), 400 | 401 | 403 | 404) {
            return Err(AgentRuntimeError::Rejected(message));
        }
        Err(AgentRuntimeError::Upstream(message))
    }
}

impl Default for OpenCodeAgentRuntime {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl AgentRuntimeAdapter for OpenCodeAgentRuntime {
    fn name(&self) -> &'static str {
        "opencode"
    }

    fn validate_runtime_config(&self, config: &Value) -> Result<(), AgentRuntimeError> {
        OpenCodeRuntimeConfiguration::parse(config)?;
        Ok(())
    }

    fn validate_agent_config(&self, config: &Value) -> Result<(), AgentRuntimeError> {
        OpenCodeAgentConfiguration::parse(config)?;
        Ok(())
    }

    async fn ensure_session(
        &self,
        runtime: &AgentRuntime,
        agent: &Agent,
        session_id: Uuid,
        location: &str,
    ) -> Result<String, AgentRuntimeError> {
        let (base_url, config) = Self::configuration(runtime, agent)?;
        let id = format!("ses_{}", session_id.simple());
        let mut body = json!({
            "id": id,
            "title": agent.name,
            "location": { "directory": location },
        });
        if let Some(agent_id) = &config.agent {
            body["agent"] = json!(agent_id);
        }
        let url = Self::endpoint(&base_url, "/api/session")?;
        let response = self
            .client
            .post(url)
            .json(&body)
            .send()
            .await
            .map_err(|err| AgentRuntimeError::Upstream(err.to_string()))?;
        let response = Self::check_success(response).await?;
        let payload: Value = response
            .json()
            .await
            .map_err(|err| AgentRuntimeError::InvalidResponse(err.to_string()))?;
        if payload["data"]["id"].as_str() != Some(&id) {
            return Err(AgentRuntimeError::InvalidResponse(
                "session response did not return the requested ID".into(),
            ));
        }
        Ok(id)
    }

    async fn invoke(
        &self,
        runtime: &AgentRuntime,
        agent: &Agent,
        runtime_session_id: &str,
        run_id: Uuid,
        prompt: &str,
    ) -> Result<Value, AgentRuntimeError> {
        let (base_url, _) = Self::configuration(runtime, agent)?;
        let prompt_id = format!("msg_{}", run_id.simple());
        let prompt_url = Self::endpoint(
            &base_url,
            &format!("/api/session/{runtime_session_id}/prompt"),
        )?;
        let response = self
            .client
            .post(prompt_url)
            .json(&json!({ "id": prompt_id, "text": prompt }))
            .send()
            .await
            .map_err(|err| AgentRuntimeError::Upstream(err.to_string()))?;
        let acknowledged: Value = Self::check_success(response)
            .await?
            .json()
            .await
            .map_err(|err| AgentRuntimeError::InvalidResponse(err.to_string()))?;
        if acknowledged["data"]["id"].as_str() != Some(&prompt_id) {
            return Err(AgentRuntimeError::InvalidResponse(
                "prompt response did not return the requested ID".into(),
            ));
        }
        // shortcut: relies on OpenCode's experimental wait endpoint; replace with event-driven completion when the job runner lands.
        let wait_url = Self::endpoint(
            &base_url,
            &format!("/api/experimental/session/{runtime_session_id}/wait"),
        )?;
        let response = self
            .client
            .post(wait_url)
            .send()
            .await
            .map_err(|err| AgentRuntimeError::Upstream(err.to_string()))?;
        Self::check_success(response)
            .await
            .map_err(|error| AgentRuntimeError::Upstream(error.to_string()))?;
        let messages_url = Self::endpoint(
            &base_url,
            &format!("/api/session/{runtime_session_id}/message"),
        )?;
        self.read_turn(messages_url, &prompt_id).await
    }

    async fn interrupt(
        &self,
        runtime: &AgentRuntime,
        agent: &Agent,
        runtime_session_id: &str,
    ) -> Result<bool, AgentRuntimeError> {
        let (base_url, _) = Self::configuration(runtime, agent)?;
        let url = Self::endpoint(
            &base_url,
            &format!("/api/session/{runtime_session_id}/interrupt"),
        )?;
        let response = self
            .client
            .post(url)
            .send()
            .await
            .map_err(|err| AgentRuntimeError::Upstream(err.to_string()))?;
        let response = Self::check_success(response).await?;
        let payload: Value = response
            .json()
            .await
            .map_err(|err| AgentRuntimeError::InvalidResponse(err.to_string()))?;
        payload["interrupted"]
            .as_bool()
            .ok_or_else(|| AgentRuntimeError::InvalidResponse("missing interrupted flag".into()))
    }
}

impl OpenCodeAgentRuntime {
    async fn read_turn(&self, url: Url, prompt_id: &str) -> Result<Value, AgentRuntimeError> {
        let mut cursor = None;
        let mut idle = None;
        let mut assistant = None;
        loop {
            let query = match cursor.as_deref() {
                Some(cursor) => ("cursor", cursor),
                None => ("order", "desc"),
            };
            let response = self
                .client
                .get(url.clone())
                .query(&[query])
                .send()
                .await
                .map_err(|err| AgentRuntimeError::Upstream(err.to_string()))?;
            let mut payload: Value = Self::check_success(response)
                .await
                .map_err(|error| AgentRuntimeError::Upstream(error.to_string()))?
                .json()
                .await
                .map_err(|err| AgentRuntimeError::InvalidResponse(err.to_string()))?;
            let messages = payload
                .get_mut("data")
                .and_then(Value::as_array_mut)
                .map(std::mem::take)
                .ok_or_else(|| {
                    AgentRuntimeError::InvalidResponse("missing session messages".into())
                })?;
            // A previous turn's output is not evidence that this prompt settled.
            for message in messages {
                match message["type"].as_str() {
                    Some("user") if message["id"].as_str() == Some(prompt_id) => {
                        return turn_output(idle, assistant);
                    }
                    Some("user") => {
                        return Err(AgentRuntimeError::InvalidResponse(
                            "a different prompt is newer than this run".into(),
                        ));
                    }
                    Some("idle") if idle.is_none() => idle = Some(message),
                    Some("assistant") if idle.is_some() && assistant.is_none() => {
                        assistant = Some(message);
                    }
                    _ => {}
                }
            }
            cursor = payload["cursor"]["next"].as_str().map(str::to_owned);
            if cursor.is_none() {
                return Err(AgentRuntimeError::InvalidResponse(
                    "prompt not found in session history".into(),
                ));
            }
        }
    }
}

fn turn_output(idle: Option<Value>, assistant: Option<Value>) -> Result<Value, AgentRuntimeError> {
    let idle = idle.ok_or_else(|| {
        AgentRuntimeError::InvalidResponse("prompt has no recorded completion".into())
    })?;
    match idle["outcome"].as_str() {
        Some("succeeded") => {}
        Some("failed" | "interrupted") => {
            return Err(AgentRuntimeError::ExecutionFailed(idle.to_string()));
        }
        _ => {
            return Err(AgentRuntimeError::InvalidResponse(
                "unknown turn outcome".into(),
            ));
        }
    }
    let text = assistant
        .as_ref()
        .and_then(|message| message["content"].as_array())
        .into_iter()
        .flatten()
        .filter(|part| part["type"] == "text")
        .filter_map(|part| part["text"].as_str())
        .collect::<String>();
    Ok(
        json!({ "message_id": assistant.and_then(|message| message.get("id").cloned()), "text": text }),
    )
}
