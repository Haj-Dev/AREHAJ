use crate::store::{SetEnabledOutcome, StoredWorkflow, TriggerSpec, WorkflowStore};
use crate::workflow::{
    compile, CompiledWorkflow, ErrorCode, Registry, ValidationError, ValidationLimits,
    WorkflowDefinition,
};
use axum::{
    extract::{FromRef, Path, State},
    http::StatusCode,
    Json,
};
use axum_extra::extract::cookie::{Key, PrivateCookieJar};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::Arc;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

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

impl ApiState {
    fn store(&self) -> WorkflowStore {
        WorkflowStore::new(self.db.clone())
    }
}

/// Error body of the workflow routes. `errors` is empty for 401, 404 and 409.
#[derive(Clone, Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ValidationResponse {
    pub errors: Vec<ValidationError>,
}

type ApiError = (StatusCode, Json<ValidationResponse>);

/// Body of `POST /workflows` and `PUT /workflows/{id}`.
#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
struct SaveWorkflowRequest {
    name: String,
    /// A workflow definition (see the workflow design document).
    definition: Value,
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
struct SetEnabledRequest {
    enabled: bool,
}

/// A workflow with its current version.
#[derive(Serialize, utoipa::ToSchema)]
struct WorkflowView {
    id: Uuid,
    name: String,
    enabled: bool,
    version_id: Uuid,
    version: i32,
    definition: Value,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<StoredWorkflow> for WorkflowView {
    fn from(workflow: StoredWorkflow) -> Self {
        Self {
            id: workflow.id,
            name: workflow.name,
            enabled: workflow.enabled,
            version_id: workflow.version_id,
            version: workflow.version,
            definition: workflow.definition,
            created_at: workflow.created_at,
            updated_at: workflow.updated_at,
        }
    }
}

/// One entry of `GET /workflows`: a workflow without its definition.
#[derive(Serialize, utoipa::ToSchema)]
struct WorkflowListItem {
    id: Uuid,
    name: String,
    enabled: bool,
    version: i32,
    /// The trigger's action id, such as `gmail.email_received`.
    trigger_action: Option<String>,
    latest_run_status: Option<String>,
    latest_run_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Serialize, utoipa::ToSchema)]
struct WorkflowRunView {
    id: Uuid,
    status: String,
    error_code: Option<String>,
    created_at: DateTime<Utc>,
    started_at: Option<DateTime<Utc>>,
    finished_at: Option<DateTime<Utc>>,
}

/// A connected account, without its tokens.
#[derive(Serialize, utoipa::ToSchema)]
struct ConnectionView {
    id: Uuid,
    service: String,
    external_account: String,
    scopes: Vec<String>,
    /// `active`, `needs_reauth` or `revoked`.
    status: String,
    expires_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

/// Workflow and connection routes; their OpenAPI operations come from the
/// `#[utoipa::path]` attributes below (see `crate::openapi`).
pub fn routes(registry: Arc<Registry>, db: PgPool, cookie_key: Key) -> OpenApiRouter {
    let state = ApiState {
        db,
        cookie_key,
        registry,
        limits: ValidationLimits::default(),
    };

    OpenApiRouter::new()
        .routes(routes!(catalogue))
        .routes(routes!(session))
        .routes(routes!(list_connections))
        .routes(routes!(validate_workflow))
        .routes(routes!(list_workflows, create_workflow))
        .routes(routes!(list_workflow_runs))
        .routes(routes!(
            get_workflow,
            update_workflow,
            set_workflow_enabled,
            delete_workflow
        ))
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
    get,
    path = "/session",
    tag = "user",
    responses(
        (status = 204, description = "The login cookie belongs to an existing user"),
        (status = 401, description = "Missing or invalid login cookie, or unknown user; `errors` is empty", body = ValidationResponse),
        (status = 500, description = "Database failure", body = ValidationResponse)
    )
)]
async fn session(
    State(state): State<ApiState>,
    jar: PrivateCookieJar,
) -> Result<StatusCode, ApiError> {
    require_user(&state, &jar).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/connections",
    tag = "connections",
    responses(
        (status = 200, description = "The user's connected accounts", body = Vec<ConnectionView>),
        (status = 401, description = "Missing or invalid login cookie, or unknown user; `errors` is empty", body = ValidationResponse),
        (status = 500, description = "Database failure", body = ValidationResponse)
    )
)]
async fn list_connections(
    State(state): State<ApiState>,
    jar: PrivateCookieJar,
) -> Result<Json<Vec<ConnectionView>>, ApiError> {
    let user_id = require_user(&state, &jar).await?;
    let connections = state
        .store()
        .connections(user_id)
        .await
        .map_err(|_| internal("could not load connections"))?;
    Ok(Json(
        connections
            .into_iter()
            .map(|connection| ConnectionView {
                id: connection.id,
                service: connection.service_id,
                external_account: connection.external_account,
                scopes: connection.scopes,
                status: connection.status,
                expires_at: connection.expires_at,
                created_at: connection.created_at,
            })
            .collect(),
    ))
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
    let user_id = match require_user(&state, &jar).await {
        Ok(user_id) => user_id,
        Err(error) => return error,
    };
    match compile_for_user(&state, user_id, payload, "").await {
        Ok(_) => (
            StatusCode::OK,
            Json(ValidationResponse { errors: Vec::new() }),
        ),
        Err(error) => error,
    }
}

#[utoipa::path(
    get,
    path = "/workflows",
    tag = "workflows",
    responses(
        (status = 200, description = "The user's workflows, most recently updated first", body = Vec<WorkflowListItem>),
        (status = 401, description = "Missing or invalid login cookie, or unknown user; `errors` is empty", body = ValidationResponse),
        (status = 500, description = "Database failure", body = ValidationResponse)
    )
)]
async fn list_workflows(
    State(state): State<ApiState>,
    jar: PrivateCookieJar,
) -> Result<Json<Vec<WorkflowListItem>>, ApiError> {
    let user_id = require_user(&state, &jar).await?;
    let workflows = state
        .store()
        .list(user_id)
        .await
        .map_err(|_| internal("could not load workflows"))?;
    Ok(Json(
        workflows
            .into_iter()
            .map(|workflow| WorkflowListItem {
                id: workflow.id,
                name: workflow.name,
                enabled: workflow.enabled,
                version: workflow.version,
                trigger_action: workflow.trigger_action,
                latest_run_status: workflow.latest_run_status,
                latest_run_at: workflow.latest_run_at,
                created_at: workflow.created_at,
                updated_at: workflow.updated_at,
            })
            .collect(),
    ))
}

#[utoipa::path(
    get,
    path = "/workflows/{id}/runs",
    tag = "workflows",
    params(("id" = Uuid, Path, description = "Workflow id")),
    responses(
        (status = 200, description = "The latest 100 runs for the workflow", body = Vec<WorkflowRunView>),
        (status = 400, description = "`id` is not a UUID", body = String, content_type = "text/plain"),
        (status = 401, description = "Missing or invalid login cookie, or unknown user; `errors` is empty", body = ValidationResponse),
        (status = 404, description = "The user has no such workflow; `errors` is empty", body = ValidationResponse),
        (status = 500, description = "Database failure", body = ValidationResponse)
    )
)]
async fn list_workflow_runs(
    State(state): State<ApiState>,
    jar: PrivateCookieJar,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<WorkflowRunView>>, ApiError> {
    let user_id = require_user(&state, &jar).await?;
    load_workflow(&state, id, user_id).await?;
    let runs = state
        .store()
        .runs(id, user_id)
        .await
        .map_err(|_| internal("could not load workflow run history"))?;
    Ok(Json(
        runs.into_iter()
            .map(|run| WorkflowRunView {
                id: run.id,
                status: run.status,
                error_code: run.error_code,
                created_at: run.created_at,
                started_at: run.started_at,
                finished_at: run.finished_at,
            })
            .collect(),
    ))
}

#[utoipa::path(
    post,
    path = "/workflows",
    tag = "workflows",
    request_body = SaveWorkflowRequest,
    responses(
        (status = 201, description = "Workflow created, disabled", body = WorkflowView),
        (status = 400, description = "Body is not syntactically valid JSON", body = String, content_type = "text/plain"),
        (status = 401, description = "Missing or invalid login cookie, or unknown user; `errors` is empty", body = ValidationResponse),
        (status = 415, description = "Missing `Content-Type: application/json`", body = String, content_type = "text/plain"),
        (status = 422, description = "Invalid request: JSON validation errors from the workflow validator, or plain text when the body does not match `SaveWorkflowRequest` (missing or unknown field)",
            content((ValidationResponse = "application/json"), (String = "text/plain"))),
        (status = 500, description = "Database failure", body = ValidationResponse)
    )
)]
async fn create_workflow(
    State(state): State<ApiState>,
    jar: PrivateCookieJar,
    Json(payload): Json<SaveWorkflowRequest>,
) -> Result<(StatusCode, Json<WorkflowView>), ApiError> {
    let user_id = require_user(&state, &jar).await?;
    check_name(&payload.name)?;
    let compiled =
        compile_for_user(&state, user_id, payload.definition.clone(), "/definition").await?;
    let trigger = trigger_spec(&compiled)?;
    let workflow = state
        .store()
        .create(user_id, &payload.name, payload.definition, &trigger)
        .await
        .map_err(|_| internal("workflow could not be saved"))?;
    Ok((StatusCode::CREATED, Json(workflow.into())))
}

#[utoipa::path(
    get,
    path = "/workflows/{id}",
    tag = "workflows",
    params(("id" = Uuid, Path, description = "Workflow id")),
    responses(
        (status = 200, description = "The workflow with its current version", body = WorkflowView),
        (status = 400, description = "`id` is not a UUID", body = String, content_type = "text/plain"),
        (status = 401, description = "Missing or invalid login cookie, or unknown user; `errors` is empty", body = ValidationResponse),
        (status = 404, description = "The user has no such workflow; `errors` is empty", body = ValidationResponse),
        (status = 500, description = "Database failure", body = ValidationResponse)
    )
)]
async fn get_workflow(
    State(state): State<ApiState>,
    jar: PrivateCookieJar,
    Path(id): Path<Uuid>,
) -> Result<Json<WorkflowView>, ApiError> {
    let user_id = require_user(&state, &jar).await?;
    let workflow = load_workflow(&state, id, user_id).await?;
    Ok(Json(workflow.into()))
}

#[utoipa::path(
    put,
    path = "/workflows/{id}",
    tag = "workflows",
    params(("id" = Uuid, Path, description = "Workflow id")),
    request_body = SaveWorkflowRequest,
    responses(
        (status = 200, description = "New version saved; an enabled workflow stays enabled, and restarts its trigger from now if the trigger changed", body = WorkflowView),
        (status = 400, description = "`id` is not a UUID, or the body is not syntactically valid JSON", body = String, content_type = "text/plain"),
        (status = 401, description = "Missing or invalid login cookie, or unknown user; `errors` is empty", body = ValidationResponse),
        (status = 404, description = "The user has no such workflow; `errors` is empty", body = ValidationResponse),
        (status = 415, description = "Missing `Content-Type: application/json`", body = String, content_type = "text/plain"),
        (status = 422, description = "Invalid request: JSON validation errors from the workflow validator, or plain text when the body does not match `SaveWorkflowRequest` (missing or unknown field)",
            content((ValidationResponse = "application/json"), (String = "text/plain"))),
        (status = 500, description = "Database failure", body = ValidationResponse)
    )
)]
async fn update_workflow(
    State(state): State<ApiState>,
    jar: PrivateCookieJar,
    Path(id): Path<Uuid>,
    Json(payload): Json<SaveWorkflowRequest>,
) -> Result<Json<WorkflowView>, ApiError> {
    let user_id = require_user(&state, &jar).await?;
    load_workflow(&state, id, user_id).await?;
    check_name(&payload.name)?;
    let compiled =
        compile_for_user(&state, user_id, payload.definition.clone(), "/definition").await?;
    let trigger = trigger_spec(&compiled)?;
    let workflow = state
        .store()
        .save_version(id, user_id, &payload.name, payload.definition, &trigger)
        .await
        .map_err(|_| internal("workflow could not be saved"))?
        .ok_or_else(|| empty_error(StatusCode::NOT_FOUND))?;
    Ok(Json(workflow.into()))
}

#[utoipa::path(
    patch,
    path = "/workflows/{id}",
    tag = "workflows",
    params(("id" = Uuid, Path, description = "Workflow id")),
    request_body = SetEnabledRequest,
    responses(
        (status = 200, description = "Workflow enabled or disabled. Enabling validates the current version again and starts the trigger from now: earlier events are ignored", body = WorkflowView),
        (status = 400, description = "`id` is not a UUID, or the body is not syntactically valid JSON", body = String, content_type = "text/plain"),
        (status = 401, description = "Missing or invalid login cookie, or unknown user; `errors` is empty", body = ValidationResponse),
        (status = 404, description = "The user has no such workflow; `errors` is empty", body = ValidationResponse),
        (status = 409, description = "A new version was saved while enabling; `errors` is empty. Retry", body = ValidationResponse),
        (status = 415, description = "Missing `Content-Type: application/json`", body = String, content_type = "text/plain"),
        (status = 422, description = "The current version no longer validates (for example, a connection it uses was revoked), or plain text when the body does not match `SetEnabledRequest`",
            content((ValidationResponse = "application/json"), (String = "text/plain"))),
        (status = 500, description = "Database failure", body = ValidationResponse)
    )
)]
async fn set_workflow_enabled(
    State(state): State<ApiState>,
    jar: PrivateCookieJar,
    Path(id): Path<Uuid>,
    Json(payload): Json<SetEnabledRequest>,
) -> Result<Json<WorkflowView>, ApiError> {
    let user_id = require_user(&state, &jar).await?;
    let store = state.store();
    if !payload.enabled {
        let workflow = store
            .disable(id, user_id)
            .await
            .map_err(|_| internal("workflow could not be disabled"))?
            .ok_or_else(|| empty_error(StatusCode::NOT_FOUND))?;
        return Ok(Json(workflow.into()));
    }

    let current = load_workflow(&state, id, user_id).await?;
    let compiled = compile_for_user(&state, user_id, current.definition, "/definition").await?;
    let trigger = trigger_spec(&compiled)?;
    match store
        .enable(id, user_id, current.version_id, &trigger)
        .await
        .map_err(|_| internal("workflow could not be enabled"))?
    {
        SetEnabledOutcome::Done(workflow) => Ok(Json(workflow.into())),
        SetEnabledOutcome::NotFound => Err(empty_error(StatusCode::NOT_FOUND)),
        SetEnabledOutcome::VersionChanged => Err(empty_error(StatusCode::CONFLICT)),
    }
}

#[utoipa::path(
    delete,
    path = "/workflows/{id}",
    tag = "workflows",
    params(("id" = Uuid, Path, description = "Workflow id")),
    responses(
        (status = 204, description = "Workflow deleted, with its versions and run history"),
        (status = 400, description = "`id` is not a UUID", body = String, content_type = "text/plain"),
        (status = 401, description = "Missing or invalid login cookie, or unknown user; `errors` is empty", body = ValidationResponse),
        (status = 404, description = "The user has no such workflow; `errors` is empty", body = ValidationResponse),
        (status = 500, description = "Database failure", body = ValidationResponse)
    )
)]
async fn delete_workflow(
    State(state): State<ApiState>,
    jar: PrivateCookieJar,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let user_id = require_user(&state, &jar).await?;
    let deleted = state
        .store()
        .delete(id, user_id)
        .await
        .map_err(|_| internal("workflow could not be deleted"))?;
    if deleted {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(empty_error(StatusCode::NOT_FOUND))
    }
}

/// The user id from the private login cookie, when it is a valid id.
fn cookie_user_id(jar: &PrivateCookieJar) -> Option<i32> {
    authenticated_user_id(jar.get("id").map(|cookie| cookie.value().to_owned()))
}

/// The logged-in user's id; 401 when the cookie is missing, invalid, or names
/// a user that no longer exists.
async fn require_user(state: &ApiState, jar: &PrivateCookieJar) -> Result<i32, ApiError> {
    let user_id = cookie_user_id(jar).ok_or_else(|| empty_error(StatusCode::UNAUTHORIZED))?;
    match state.store().user_exists(user_id).await {
        Ok(true) => Ok(user_id),
        Ok(false) => Err(empty_error(StatusCode::UNAUTHORIZED)),
        Err(_) => Err(internal("could not load the user")),
    }
}

async fn load_workflow(
    state: &ApiState,
    workflow_id: Uuid,
    user_id: i32,
) -> Result<StoredWorkflow, ApiError> {
    state
        .store()
        .get(workflow_id, user_id)
        .await
        .map_err(|_| internal("could not load the workflow"))?
        .ok_or_else(|| empty_error(StatusCode::NOT_FOUND))
}

/// Parses and compiles a definition against the registry and the user's
/// connections. Shape errors carry `shape_path`; compile errors are relative
/// to the definition.
async fn compile_for_user(
    state: &ApiState,
    user_id: i32,
    definition: Value,
    shape_path: &str,
) -> Result<CompiledWorkflow, ApiError> {
    let definition = serde_json::from_value::<WorkflowDefinition>(definition).map_err(|error| {
        validation_errors(vec![ValidationError {
            code: ErrorCode::InvalidShape,
            path: shape_path.to_owned(),
            message: error.to_string(),
        }])
    })?;
    let connections = state
        .store()
        .connection_summaries(user_id)
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ValidationResponse {
                    errors: vec![ValidationError {
                        code: ErrorCode::InvalidConnection,
                        path: String::new(),
                        message: "could not load user connections".to_owned(),
                    }],
                }),
            )
        })?;
    compile(
        &definition,
        user_id,
        state.registry.as_ref(),
        &connections,
        state.limits,
    )
    .map_err(validation_errors)
}

fn trigger_spec(compiled: &CompiledWorkflow) -> Result<TriggerSpec, ApiError> {
    TriggerSpec::from_compiled(&compiled.trigger)
        .map_err(|_| internal("workflow could not be saved"))
}

fn check_name(name: &str) -> Result<(), ApiError> {
    if name.trim().is_empty() {
        return Err(validation_errors(vec![ValidationError {
            code: ErrorCode::InvalidShape,
            path: "/name".to_owned(),
            message: "workflow name must not be empty".to_owned(),
        }]));
    }
    Ok(())
}

fn authenticated_user_id(cookie_value: Option<String>) -> Option<i32> {
    cookie_value
        .and_then(|value| value.parse::<i32>().ok())
        .filter(|user_id| *user_id > 0)
}

fn empty_error(status: StatusCode) -> ApiError {
    (status, Json(ValidationResponse { errors: Vec::new() }))
}

fn validation_errors(errors: Vec<ValidationError>) -> ApiError {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(ValidationResponse { errors }),
    )
}

fn internal(message: &str) -> ApiError {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ValidationResponse {
            errors: vec![ValidationError {
                code: ErrorCode::InvalidShape,
                path: String::new(),
                message: message.to_owned(),
            }],
        }),
    )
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
    async fn get_session_rejects_a_missing_login_cookie() {
        let server = spawn_test_server().await;
        let response = server
            .send(
                "GET",
                "/session",
                reqwest::Client::new().get(server.url("/session")),
            )
            .await;

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let body: Value = response.json().await.unwrap();
        assert_eq!(body, json!({ "errors": [] }));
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
    async fn new_routes_require_a_private_login_cookie() {
        let server = spawn_test_server().await;
        let client = reqwest::Client::new();
        let id = "00000000-0000-4000-8000-000000000001";
        let item = server.url(&format!("/workflows/{id}"));
        let cases = [
            (
                "GET",
                "/connections",
                client.get(server.url("/connections")),
            ),
            ("GET", "/workflows", client.get(server.url("/workflows"))),
            ("GET", "/workflows/{id}", client.get(&item)),
            (
                "PUT",
                "/workflows/{id}",
                client
                    .put(&item)
                    .json(&json!({ "name": "Test", "definition": {} })),
            ),
            (
                "PATCH",
                "/workflows/{id}",
                client.patch(&item).json(&json!({ "enabled": true })),
            ),
            ("DELETE", "/workflows/{id}", client.delete(&item)),
        ];
        for (method, path, request) in cases {
            let response = server.send(method, path, request).await;
            assert_eq!(
                response.status(),
                StatusCode::UNAUTHORIZED,
                "{method} {path}"
            );
            let body: Value = response.json().await.unwrap();
            assert_eq!(body, json!({ "errors": [] }), "{method} {path}");
        }
        server.stop();
    }

    #[tokio::test]
    async fn workflow_routes_reject_a_non_uuid_id() {
        let server = spawn_test_server().await;
        let response = server
            .send(
                "GET",
                "/workflows/{id}",
                reqwest::Client::new().get(server.url("/workflows/not-a-uuid")),
            )
            .await;

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        server.stop();
    }

    #[tokio::test]
    async fn patch_workflow_rejects_unknown_fields() {
        let server = spawn_test_server().await;
        let response = server
            .send(
                "PATCH",
                "/workflows/{id}",
                reqwest::Client::new()
                    .patch(server.url("/workflows/00000000-0000-4000-8000-000000000001"))
                    .json(&json!({ "enabled": true, "name": "x" })),
            )
            .await;

        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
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
