use std::net::SocketAddr;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{AUTHORIZATION, RETRY_AFTER};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::application::{ApplicationState, CacheError};
use crate::operations::ErrorCode;

use super::error::{ApiError, error_response};

const WINDOW_SECONDS: u64 = 60;
const AUTHENTICATION_LIMIT: u64 = 10;
const API_LIMIT: u64 = 120;

pub(super) async fn rate_limit(
    State(state): State<ApplicationState>,
    request: Request,
    next: Next,
) -> Response {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();
    let is_authentication = matches!(
        request.uri().path(),
        "/api/authentication/login"
            | "/api/authentication/signup"
            | "/api/authentication/refresh"
            | "/api/authentication/logout"
    );
    let scope = if is_authentication {
        "authentication"
    } else {
        "api"
    };
    let limit = if is_authentication {
        AUTHENTICATION_LIMIT
    } else {
        API_LIMIT
    };
    let identity = if is_authentication {
        client_ip(&request)
    } else {
        user_identity(&state, request.headers()).unwrap_or_else(|| client_ip(&request))
    };
    let window = now / WINDOW_SECONDS;
    let key = format!("dawnplane:ratelimit:{scope}:{identity}:{window}");
    match increment_counter(&state, &key, WINDOW_SECONDS as u32).await {
        Ok(count) if count > limit => {
            let retry_after = WINDOW_SECONDS - (now % WINDOW_SECONDS);
            let mut response = error_response(
                StatusCode::TOO_MANY_REQUESTS,
                ErrorCode::RateLimited,
                Some("rate limit exceeded".into()),
                json!({ "retry_after": retry_after }),
            );
            if let Ok(value) = HeaderValue::from_str(&retry_after.to_string()) {
                response.headers_mut().insert(RETRY_AFTER, value);
            }
            return response;
        }
        Ok(_) => {}
        Err(error) => {
            tracing::error!(%error, "rate limiter unavailable");
            return ApiError::ServiceUnavailable(error.to_string()).into_response();
        }
    }
    next.run(request).await
}

async fn increment_counter(
    state: &ApplicationState,
    key: &str,
    ttl_seconds: u32,
) -> Result<u64, CacheError> {
    // Existing counters need only one cache command; add handles the first
    // request in a window and races with other callers initializing it.
    for _ in 0..2 {
        if let Some(count) = state.cache.increment(key, 1).await? {
            return Ok(count);
        }
        if state.cache.add(key, b"1", ttl_seconds).await? {
            return Ok(1);
        }
    }
    state
        .cache
        .increment(key, 1)
        .await?
        .ok_or_else(|| CacheError::new("rate limit counter disappeared"))
}

fn client_ip(request: &Request) -> String {
    request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(address)| address.ip().to_string())
        .unwrap_or_else(|| "unknown".to_owned())
}

fn user_identity(state: &ApplicationState, headers: &HeaderMap) -> Option<String> {
    let header = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = header.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") || token.is_empty() {
        return None;
    }
    state
        .authentication
        .verify_access_token(token.trim())
        .map(|access_token| access_token.user_id.to_string())
}
