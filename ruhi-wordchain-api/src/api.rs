use std::collections::HashSet;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tower_http::cors::{Any, CorsLayer};

use crate::engine::{HealthResponse, WordChainEngine};
use crate::guard::{decode_base64_str, BudgetAlertPayload, CostGuard};

#[derive(Clone)]
pub struct AppState {
    pub engine: Arc<WordChainEngine>,
    pub guard: Arc<CostGuard>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiHealthResponse {
    #[serde(flatten)]
    pub base: HealthResponse,
    pub degraded: bool,
    pub rate_limit_rpm: usize,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidateRequest {
    pub target_char: Option<String>,
    pub head_char: Option<String>,
    #[serde(default = "default_true")]
    pub allow_homophone: bool,
    #[serde(default = "default_true")]
    pub strict_tone: bool,
    #[serde(default)]
    pub current_word: String,
    pub word: String,
    #[serde(default)]
    pub used_words: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveRequest {
    pub current_word: String,
    #[serde(default = "default_true")]
    pub allow_homophone: bool,
    #[serde(default = "default_true")]
    pub strict_tone: bool,
    #[serde(default = "default_normal")]
    pub difficulty: String,
    #[serde(default)]
    pub used_words: Vec<String>,
    #[serde(default)]
    pub learned_words: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LookupRequest {
    pub word: String,
    #[serde(default = "default_true")]
    pub allow_homophone: bool,
    #[serde(default = "default_true")]
    pub strict_tone: bool,
}

#[derive(Debug, Deserialize)]
pub struct DegradeToggleRequest {
    pub degraded: bool,
}

#[derive(Debug, Deserialize)]
pub struct TokenQuery {
    pub token: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PubSubPushEnvelope {
    pub message: Option<PubSubMessage>,
    #[serde(flatten)]
    pub direct: Option<BudgetAlertPayload>,
}

#[derive(Debug, Deserialize)]
pub struct PubSubMessage {
    pub data: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_normal() -> String {
    "normal".to_string()
}

pub fn build_router(engine: Arc<WordChainEngine>, allowed_origin: Option<&str>) -> Router {
    build_router_with_guard(engine, Arc::new(CostGuard::from_env()), allowed_origin)
}

pub fn build_router_with_guard(
    engine: Arc<WordChainEngine>,
    guard: Arc<CostGuard>,
    allowed_origin: Option<&str>,
) -> Router {
    let cors = match allowed_origin.map(str::trim).filter(|s| !s.is_empty() && *s != "*") {
        Some(origin) => {
            if let Ok(val) = HeaderValue::from_str(origin) {
                CorsLayer::new()
                    .allow_origin(val)
                    .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
                    .allow_headers(Any)
            } else {
                CorsLayer::permissive()
            }
        }
        None => CorsLayer::permissive(),
    };

    let state = AppState { engine, guard };

    Router::new()
        .route("/api/v1/health", get(handle_health))
        .route("/api/v1/validate", post(handle_validate))
        .route("/api/v1/move", post(handle_move))
        .route("/api/v1/lexicon/lookup", post(handle_lookup))
        .route("/api/v1/admin/degrade", post(handle_admin_degrade))
        .route("/api/v1/admin/budget-webhook", post(handle_budget_webhook))
        .with_state(state)
        .layer(cors)
}

fn extract_client_ip(headers: &HeaderMap) -> String {
    if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        if let Some(first) = xff.split(',').next().map(str::trim).filter(|s| !s.is_empty()) {
            return first.to_string();
        }
    }
    if let Some(real_ip) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()) {
        let trimmed = real_ip.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    "local".to_string()
}

fn enforce_guard(guard: &CostGuard, headers: &HeaderMap) -> Result<(), Response> {
    if guard.is_degraded() {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "error": "budget_cap_degraded",
                "degraded": true,
                "fallbackToLocal": true,
                "message": "本月雲端配額已達保護上限，已自動切換為免費本機離線引擎。"
            })),
        )
            .into_response());
    }
    let ip = extract_client_ip(headers);
    if let Err(retry_after) = guard.check_rate_limit(&ip) {
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({
                "error": "rate_limited",
                "fallbackToLocal": true,
                "retryAfterSec": retry_after,
                "message": "請求頻率過高，已暫時退回本機引擎。"
            })),
        )
            .into_response());
    }
    Ok(())
}

async fn handle_health(State(state): State<AppState>) -> Json<ApiHealthResponse> {
    let mut base = state.engine.health_info();
    let degraded = state.guard.is_degraded();
    if degraded {
        base.status = "degraded";
    }
    Json(ApiHealthResponse {
        base,
        degraded,
        rate_limit_rpm: state.guard.max_rpm(),
    })
}

async fn handle_validate(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ValidateRequest>,
) -> Response {
    if let Err(resp) = enforce_guard(&state.guard, &headers) {
        return resp;
    }

    let target_char = req.target_char.as_deref().and_then(|s| s.chars().next());
    let head_char = req.head_char.as_deref().and_then(|s| s.chars().next());
    let used_set: HashSet<String> = req.used_words.into_iter().collect();
    let engine = state.engine;

    match tokio::task::spawn_blocking(move || {
        engine.validate_move(
            target_char,
            head_char,
            req.allow_homophone,
            req.strict_tone,
            &req.current_word,
            &req.word,
            &used_set,
        )
    })
    .await
    {
        Ok(res) => Json(res).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn handle_move(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<MoveRequest>,
) -> Response {
    if let Err(resp) = enforce_guard(&state.guard, &headers) {
        return resp;
    }

    let used_set: HashSet<String> = req.used_words.into_iter().collect();
    let engine = state.engine;

    match tokio::task::spawn_blocking(move || {
        engine.choose_ai_move(
            &req.current_word,
            req.allow_homophone,
            req.strict_tone,
            &req.difficulty,
            &used_set,
            &req.learned_words,
        )
    })
    .await
    {
        Ok(res) => Json(res).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn handle_lookup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<LookupRequest>,
) -> Response {
    if let Err(resp) = enforce_guard(&state.guard, &headers) {
        return resp;
    }

    let engine = state.engine;
    match tokio::task::spawn_blocking(move || {
        engine.lookup_word(&req.word, req.allow_homophone, req.strict_tone)
    })
    .await
    {
        Ok(res) => Json(res).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn handle_admin_degrade(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<DegradeToggleRequest>,
) -> Response {
    let token = headers.get("x-admin-token").and_then(|v| v.to_str().ok());
    if !state.guard.verify_admin_token(token) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "unauthorized" })),
        )
            .into_response();
    }
    state.guard.set_degraded(req.degraded);
    Json(json!({ "degraded": state.guard.is_degraded() })).into_response()
}

async fn handle_budget_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    Json(envelope): Json<PubSubPushEnvelope>,
) -> Response {
    let header_token = headers.get("x-admin-token").and_then(|v| v.to_str().ok());
    let provided = header_token.or(query.token.as_deref());
    if !state.guard.verify_admin_token(provided) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "unauthorized" })),
        )
            .into_response();
    }

    let alert_opt: Option<BudgetAlertPayload> = if let Some(msg) = envelope.message {
        if let Some(b64) = msg.data {
            match decode_base64_str(&b64) {
                Ok(bytes) => serde_json::from_slice::<BudgetAlertPayload>(&bytes).ok(),
                Err(_) => None,
            }
        } else {
            None
        }
    } else {
        envelope.direct
    };

    let Some(alert) = alert_opt else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_budget_payload" })),
        )
            .into_response();
    };

    let triggered = state.guard.evaluate_budget_alert(&alert);
    Json(json!({
        "received": true,
        "triggeredDegraded": triggered,
        "degraded": state.guard.is_degraded(),
        "costAmount": alert.cost_amount,
        "budgetAmount": alert.budget_amount
    }))
    .into_response()
}
