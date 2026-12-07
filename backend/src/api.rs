use crate::workflow::{
    compile, ErrorCode, Registry, ValidationError, ValidationLimits, WorkflowDefinition,
};
use axum::{
    extract::{FromRef, State},
    http::StatusCode,
    Json,
};
use axum_extra::extract::cookie::{Key, PrivateCookieJar};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::Arc;
use utoipa_axum::{router::OpenApiRouter, routes};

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

/// Workflow routes; their OpenAPI operations come from the `#[utoipa::path]`
/// attributes below (see `crate::openapi`).
pub fn routes(registry: Arc<Registry>, db: PgPool, cookie_key: Key) -> OpenApiRouter {
    let state = ApiState {
        db,
        cookie_key,
        registry,
        limits: ValidationLimits::default(),
    };

    OpenApiRouter::new()
        .routes(routes!(catalogue))
        .routes(routes!(validate_workflow))
        .routes(routes!(create_workflow))
        .with_state(state)
}

#[utoipa::path(
    get,
    path = "/catalogue",
    tag = "catalogue",
    responses((status = 200, description = "Registered services and node descriptors", body = Value))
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
    tag = "workflows",
    request_body(content = Value, description = "A workflow definition (see the workflow design document)"),
    responses(
        (status = 200, description = "Workflow compiles; `errors` is empty", body = ValidationResponse),
        (status = 400, description = "Body is not syntactically valid JSON", body = String, content_type = "text/plain"),
        (status = 401, description = "Missing or invalid login cookie; `errors` is empty", body = ValidationResponse),
        (status = 415, description = "Missing `Content-Type: application/json`", body = String, content_type = "text/plain"),
        (status = 422, description = "Workflow validation errors", body = ValidationResponse),
        (status = 500, description = "The user's connections could not be loaded", body = ValidationResponse)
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
    tag = "workflows",
    request_body = CreateWorkflowRequest,
    responses(
        (status = 201, description = "Workflow created", body = WorkflowCreated),
        (status = 400, description = "Body is not syntactically valid JSON", body = String, content_type = "text/plain"),
        (status = 401, description = "Missing or invalid login cookie, or unknown user; `errors` is empty", body = ValidationResponse),
        (status = 415, description = "Missing `Content-Type: application/json`", body = String, content_type = "text/plain"),
        (status = 422, description = "Invalid request: JSON validation errors from the workflow validator, or plain text when the body does not match `CreateWorkflowRequest` (missing or unknown field)",
            content((ValidationResponse = "application/json"), (String = "text/plain"))),
        (status = 500, description = "Database failure", body = ValidationResponse)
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

    let user_exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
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

#[cfg(test)]
mod tests {
    use super::{authenticated_user_id, routes};
    use crate::openapi::assert_documented;
    use crate::workflow::Registry;
    use axum_extra::extract::cookie::Key;
    use reqwest::StatusCode;
    use serde_json::{json, Value};
    use sqlx::postgres::PgPoolOptions;
    use std::sync::Arc;
    use tokio::{net::TcpListener, sync::oneshot};
    use utoipa::openapi::OpenApi;

    struct TestServer {
        base_url: String,
        document: OpenApi,
        shutdown: oneshot::Sender<()>,
    }

    impl TestServer {
        /// Sends the request, checks the response against the OpenAPI
        /// document, and returns it.
        async fn send(
            &self,
            method: &str,
            path: &str,
            request: reqwest::RequestBuilder,
        ) -> reqwest::Response {
            let response = request.send().await.unwrap();
            let content_type = response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .map(|value| value.to_str().unwrap().to_owned());
            assert_documented(
                &self.document,
                method,
                path,
                response.status().as_u16(),
                content_type.as_deref(),
            );
            response
        }

        fn url(&self, path: &str) -> String {
            format!("{}{path}", self.base_url)
        }

        fn stop(self) {
            let _ = self.shutdown.send(());
        }
    }

    async fn spawn_test_server() -> TestServer {
        let db = PgPoolOptions::new()
            .connect_lazy("postgres://test:test@127.0.0.1:1/test")
            .unwrap();
        let (app, document) =
            routes(Arc::new(Registry::default()), db, Key::generate()).split_for_parts();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (shutdown, shutdown_rx) = oneshot::channel();

        tokio::spawn(async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = shutdown_rx.await;
                })
                .await
                .unwrap();
        });

        TestServer {
            base_url: format!("http://{address}"),
            document,
            shutdown,
        }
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
    async fn get_catalogue_is_documented() {
        let server = spawn_test_server().await;
        let response = server
            .send(
                "GET",
                "/catalogue",
                reqwest::Client::new().get(server.url("/catalogue")),
            )
            .await;

        assert_eq!(response.status(), StatusCode::OK);
        server.stop();
    }

    #[tokio::test]
    async fn post_workflows_requires_a_private_login_cookie() {
        let server = spawn_test_server().await;
        let response = server
            .send(
                "POST",
                "/workflows",
                reqwest::Client::new()
                    .post(server.url("/workflows"))
                    .json(&json!({ "name": "Test workflow", "definition": {} })),
            )
            .await;

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let body: Value = response.json().await.unwrap();
        assert_eq!(body, json!({ "errors": [] }));
        server.stop();
    }

    #[tokio::test]
    async fn post_workflows_rejects_a_plain_forged_id_cookie() {
        let server = spawn_test_server().await;
        let response = server
            .send(
                "POST",
                "/workflows",
                reqwest::Client::new()
                    .post(server.url("/workflows"))
                    .header(reqwest::header::COOKIE, "id=17")
                    .json(&json!({ "name": "Test workflow", "definition": {} })),
            )
            .await;

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        server.stop();
    }

    #[tokio::test]
    async fn post_workflows_rejects_malformed_json() {
        let server = spawn_test_server().await;
        let response = server
            .send(
                "POST",
                "/workflows",
                reqwest::Client::new()
                    .post(server.url("/workflows"))
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body("{ malformed"),
            )
            .await;

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        server.stop();
    }

    #[tokio::test]
    async fn post_workflows_rejects_unknown_request_fields() {
        let server = spawn_test_server().await;
        let response = server
            .send(
                "POST",
                "/workflows",
                reqwest::Client::new()
                    .post(server.url("/workflows"))
                    .json(&json!({ "name": "Test", "definition": {}, "extra": true })),
            )
            .await;

        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        server.stop();
    }

    #[tokio::test]
    async fn post_workflows_requires_a_json_content_type() {
        let server = spawn_test_server().await;
        let response = server
            .send(
                "POST",
                "/workflows",
                reqwest::Client::new()
                    .post(server.url("/workflows"))
                    .body(r#"{ "name": "Test", "definition": {} }"#),
            )
            .await;

        assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        server.stop();
    }

    #[tokio::test]
    async fn validate_workflow_requires_a_private_login_cookie() {
        let server = spawn_test_server().await;
        let response = server
            .send(
                "POST",
                "/workflows/validate",
                reqwest::Client::new()
                    .post(server.url("/workflows/validate"))
                    .json(&json!({})),
            )
            .await;

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        server.stop();
    }
}
