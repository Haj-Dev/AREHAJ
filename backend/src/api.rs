use crate::workflow::{
    compile, ConnectionSummary, ErrorCode, Registry, ValidationError, ValidationLimits,
    WorkflowDefinition,
};
use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use utoipa::OpenApi;

#[derive(Clone)]
struct WorkflowApiState {
    registry: Arc<Registry>,
    connections: Vec<ConnectionSummary>,
    limits: ValidationLimits,
}

#[derive(Clone, Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ValidationResponse {
    pub errors: Vec<ValidationError>,
}

#[derive(OpenApi)]
#[openapi(
    paths(catalogue, validate_workflow),
    components(schemas(ValidationResponse, ValidationError, ErrorCode))
)]
struct ApiDocument;

pub fn routes(registry: Arc<Registry>) -> Router {
    let state = WorkflowApiState {
        registry,
        connections: Vec::new(),
        limits: ValidationLimits::default(),
    };

    Router::new()
        .route("/catalogue", get(catalogue))
        .route("/workflows/validate", post(validate_workflow))
        .route("/openapi.json", get(openapi_document))
        .with_state(state)
}

#[utoipa::path(
    get,
    path = "/catalogue",
    responses((status = 200, description = "Registered services and node descriptors"))
)]
async fn catalogue(State(state): State<WorkflowApiState>) -> Json<Value> {
    Json(json!({
        "catalogue_version": "2026-12-07.1",
        "services": state.registry.service_catalogue()
    }))
}

#[utoipa::path(
    post,
    path = "/workflows/validate",
    request_body = Value,
    responses(
        (status = 200, description = "Workflow compiles", body = ValidationResponse),
        (status = 422, description = "Workflow validation errors", body = ValidationResponse)
    )
)]
async fn validate_workflow(
    State(state): State<WorkflowApiState>,
    Json(payload): Json<Value>,
) -> (StatusCode, Json<ValidationResponse>) {
    let definition = match serde_json::from_value::<WorkflowDefinition>(payload) {
        Ok(definition) => definition,
        Err(error) => {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(ValidationResponse {
                    errors: vec![ValidationError {
                        code: ErrorCode::InvalidShape,
                        path: String::new(),
                        message: error.to_string(),
                    }],
                }),
            );
        }
    };

    let errors = compile(
        &definition,
        0,
        state.registry.as_ref(),
        &state.connections,
        state.limits,
    )
    .err()
    .unwrap_or_default();
    let status = if errors.is_empty() {
        StatusCode::OK
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };
    (status, Json(ValidationResponse { errors }))
}

async fn openapi_document() -> Json<Value> {
    let document = ApiDocument::openapi()
        .to_json()
        .expect("OpenAPI document must serialize");
    Json(serde_json::from_str(&document).expect("OpenAPI document must be valid JSON"))
}
