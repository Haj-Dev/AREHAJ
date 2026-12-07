use crate::workflow::{
    compile, ErrorCode, Registry, ValidationError, ValidationLimits, WorkflowDefinition,
};
use axum::{
    extract::{FromRef, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use axum_extra::extract::cookie::{Key, PrivateCookieJar};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::Arc;
use utoipa::OpenApi;

#[derive(Clone)]
struct ApiState {
    db: PgPool,
    cookie_key: Key,
    registry: Arc<Registry>,
    limits: ValidationLimits,
}

impl FromRef<ApiState> for Key {
    fn from_ref(state: &ApiState) -> Self {
        state.cookie_key.clone()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ValidationResponse {
    pub errors: Vec<ValidationError>,
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
struct CreateWorkflowRequest {
    name: String,
    definition: Value,
}

#[derive(Serialize, utoipa::ToSchema)]
struct WorkflowCreated {
    id: String,
    name: String,
    enabled: bool,
    version_id: String,
    version: i32,
    definition: Value,
}

#[derive(OpenApi)]
#[openapi(
    paths(catalogue, validate_workflow, create_workflow),
    components(schemas(ValidationResponse, ValidationError, ErrorCode, WorkflowCreated))
)]
struct ApiDocument;

pub fn routes(registry: Arc<Registry>, db: PgPool, cookie_key: Key) -> Router {
    let state = ApiState {
        db,
        cookie_key,
        registry,
        limits: ValidationLimits::default(),
    };

    Router::new()
        .route("/catalogue", get(catalogue))
        .route("/workflows/validate", post(validate_workflow))
        .route("/workflows", post(create_workflow))
        .route("/openapi.json", get(openapi_document))
        .with_state(state)
}

#[utoipa::path(
    get,
    path = "/catalogue",
    responses((status = 200, description = "Registered services and node descriptors"))
)]
async fn catalogue(State(state): State<ApiState>) -> Json<Value> {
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
    State(state): State<ApiState>,
    jar: PrivateCookieJar,
    Json(payload): Json<Value>,
) -> (StatusCode, Json<ValidationResponse>) {
    let Some(user_id) =
        authenticated_user_id(jar.get("id").map(|cookie| cookie.value().to_owned()))
    else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(ValidationResponse { errors: Vec::new() }),
        );
    };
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

    let connections = match crate::store::WorkflowStore::new(state.db.clone())
        .connection_summaries(user_id)
        .await
    {
        Ok(connections) => connections,
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ValidationResponse {
                    errors: vec![ValidationError {
                        code: ErrorCode::InvalidConnection,
                        path: String::new(),
                        message: "could not load user connections".to_owned(),
                    }],
                }),
            );
        }
    };
    let errors = compile(
        &definition,
        user_id,
        state.registry.as_ref(),
        &connections,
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

#[utoipa::path(
    post,
    path = "/workflows",
    request_body = CreateWorkflowRequest,
    responses(
        (status = 201, description = "Workflow created", body = WorkflowCreated),
        (status = 401, description = "User is not authenticated"),
        (status = 422, description = "Workflow definition is invalid", body = ValidationResponse)
    )
)]
async fn create_workflow(
    State(state): State<ApiState>,
    jar: PrivateCookieJar,
    Json(payload): Json<CreateWorkflowRequest>,
) -> Result<(StatusCode, Json<WorkflowCreated>), (StatusCode, Json<ValidationResponse>)> {
    let user_id = authenticated_user_id(jar.get("id").map(|cookie| cookie.value().to_owned()))
        .ok_or_else(|| {
            (
                StatusCode::UNAUTHORIZED,
                Json(ValidationResponse { errors: Vec::new() }),
            )
        })?;

    let user_exists: Result<bool, sqlx::Error> =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
            .bind(user_id)
            .fetch_one(&state.db)
            .await;
    match user_exists {
        Ok(true) => {}
        Ok(false) => {
            return Err((
                StatusCode::UNAUTHORIZED,
                Json(ValidationResponse { errors: Vec::new() }),
            ));
        }
        Err(_) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ValidationResponse {
                    errors: vec![internal_validation_error()],
                }),
            ));
        }
    }

    let definition = match serde_json::from_value::<WorkflowDefinition>(payload.definition.clone())
    {
        Ok(definition) => definition,
        Err(error) => {
            return Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(ValidationResponse {
                    errors: vec![ValidationError {
                        code: ErrorCode::InvalidShape,
                        path: "/definition".to_owned(),
                        message: error.to_string(),
                    }],
                }),
            ));
        }
    };
    let store = crate::store::WorkflowStore::new(state.db.clone());
    let connections = match store.connection_summaries(user_id).await {
        Ok(connections) => connections,
        Err(_) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ValidationResponse {
                    errors: vec![internal_validation_error()],
                }),
            ));
        }
    };
    if payload.name.trim().is_empty() {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(ValidationResponse {
                errors: vec![ValidationError {
                    code: ErrorCode::InvalidShape,
                    path: "/name".to_owned(),
                    message: "workflow name must not be empty".to_owned(),
                }],
            }),
        ));
    }

    if let Err(errors) = compile(
        &definition,
        user_id,
        state.registry.as_ref(),
        &connections,
        state.limits,
    ) {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(ValidationResponse { errors }),
        ));
    }

    match store
        .create(user_id, &payload.name, payload.definition)
        .await
    {
        Ok(workflow) => Ok((
            StatusCode::CREATED,
            Json(WorkflowCreated {
                id: workflow.id.to_string(),
                name: workflow.name,
                enabled: workflow.enabled,
                version_id: workflow.version_id.to_string(),
                version: workflow.version,
                definition: workflow.definition,
            }),
        )),
        Err(_) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ValidationResponse {
                errors: vec![internal_validation_error()],
            }),
        )),
    }
}

fn authenticated_user_id(cookie_value: Option<String>) -> Option<i32> {
    cookie_value
        .and_then(|value| value.parse::<i32>().ok())
        .filter(|user_id| *user_id > 0)
}

fn internal_validation_error() -> ValidationError {
    ValidationError {
        code: ErrorCode::InvalidShape,
        path: String::new(),
        message: "workflow could not be saved".to_owned(),
    }
}

async fn openapi_document() -> Json<Value> {
    let document = ApiDocument::openapi()
        .to_json()
        .expect("OpenAPI document must serialize");
    Json(serde_json::from_str(&document).expect("OpenAPI document must be valid JSON"))
}

#[cfg(test)]
mod tests {
    use super::{authenticated_user_id, routes};
    use crate::workflow::Registry;
    use axum_extra::extract::cookie::Key;
    use reqwest::StatusCode;
    use serde_json::{json, Value};
    use sqlx::postgres::PgPoolOptions;
    use std::sync::Arc;
    use tokio::{net::TcpListener, sync::oneshot};

    async fn spawn_test_server() -> (String, oneshot::Sender<()>) {
        let db = PgPoolOptions::new()
            .connect_lazy("postgres://test:test@127.0.0.1:1/test")
            .unwrap();
        let app = routes(Arc::new(Registry::default()), db, Key::generate());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (shutdown_tx, shutdown_rx) = oneshot::channel();

        tokio::spawn(async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = shutdown_rx.await;
                })
                .await
                .unwrap();
        });

        (format!("http://{address}"), shutdown_tx)
    }

    #[test]
    fn authenticated_user_id_accepts_only_positive_integer_ids() {
        assert_eq!(authenticated_user_id(Some("17".to_owned())), Some(17));
        assert_eq!(authenticated_user_id(None), None);
        assert_eq!(authenticated_user_id(Some(String::new())), None);
        assert_eq!(authenticated_user_id(Some("0".to_owned())), None);
        assert_eq!(authenticated_user_id(Some("-3".to_owned())), None);
        assert_eq!(authenticated_user_id(Some("17x".to_owned())), None);
        assert_eq!(authenticated_user_id(Some("2147483648".to_owned())), None);
    }

    #[tokio::test]
    async fn post_workflows_requires_a_private_login_cookie() {
        let (base_url, shutdown) = spawn_test_server().await;
        let response = reqwest::Client::new()
            .post(format!("{base_url}/workflows"))
            .json(&json!({
                "name": "Test workflow",
                "definition": {}
            }))
            .send()
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let body: Value = response.json().await.unwrap();
        assert_eq!(body, json!({ "errors": [] }));
        let _ = shutdown.send(());
    }

    #[tokio::test]
    async fn post_workflows_rejects_a_plain_forged_id_cookie() {
        let (base_url, shutdown) = spawn_test_server().await;
        let response = reqwest::Client::new()
            .post(format!("{base_url}/workflows"))
            .header(reqwest::header::COOKIE, "id=17")
            .json(&json!({
                "name": "Test workflow",
                "definition": {}
            }))
            .send()
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let _ = shutdown.send(());
    }

    #[tokio::test]
    async fn post_workflows_rejects_malformed_json() {
        let (base_url, shutdown) = spawn_test_server().await;
        let response = reqwest::Client::new()
            .post(format!("{base_url}/workflows"))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body("{ malformed")
            .send()
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let _ = shutdown.send(());
    }
}
