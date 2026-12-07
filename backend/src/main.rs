use axum::{extract::Query, extract::State, http::StatusCode, routing::get, Json, Router};
use axum_extra::extract::cookie::Key;
use serde_json::{json, Value};
use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions};
use std::collections::HashMap;
use std::env;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone)]
struct AppState {
    db: PgPool,
}

async fn hello(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, (StatusCode, String)> {
    // A query with `?name=...` inserts a new user; without it we just read the latest.
    if let Some(name) = q.get("name").map(|n| n.trim()).filter(|n| !n.is_empty()) {
        sqlx::query("INSERT INTO users (name) VALUES ($1)")
            .bind(name)
            .execute(&state.db)
            .await
            .map_err(internal_error)?;
    }

    let name: String =
        sqlx::query_scalar("SELECT name FROM users ORDER BY created_at DESC, id DESC LIMIT 1")
            .fetch_one(&state.db)
            .await
            .map_err(internal_error)?;

    println!("user name: {name}");

    Ok(Json(
        json!({ "message": format!("Hello {name}, from our Rust backend 🦀") }),
    ))
}

fn internal_error(err: sqlx::Error) -> (StatusCode, String) {
    eprintln!("database error: {err}");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        "database error".to_owned(),
    )
}

async fn connect_with_retry(options: &PgConnectOptions) -> anyhow::Result<PgPool> {
    let mut retries = 0;
    loop {
        match PgPoolOptions::new()
            .max_connections(5)
            .connect_with(options.clone())
            .await
        {
            Ok(pool) => return Ok(pool),
            Err(err) if retries < 30 => {
                retries += 1;
                eprintln!("database not ready ({err}), retrying...");
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            Err(err) => return Err(err.into()),
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Connection settings come from the standard PG* environment variables.
    let db = connect_with_retry(&PgConnectOptions::new()).await?;
    sqlx::migrate!("./db/migrations").run(&db).await?;

    let cookie_secret = env::var("SECRET_BYTES")?;
    anyhow::ensure!(
        cookie_secret.len() == 64,
        "SECRET_BYTES must contain exactly 64 bytes for the login cookie key"
    );
    let cookie_key = Key::from(cookie_secret.as_bytes());
    let oauth_config = backend::oauth::GoogleOAuthConfig::from_env()?;
    let token_cipher = backend::oauth::TokenCipher::from_env()?;

    let mut registry = backend::workflow::Registry::default();
    backend::connectors::gmail::register(&mut registry).map_err(anyhow::Error::msg)?;
    let oauth_routes =
        backend::oauth::routes(db.clone(), cookie_key.clone(), oauth_config, token_cipher);
    let workflow_routes = backend::api::routes(Arc::new(registry), db.clone(), cookie_key);

    let app = Router::new()
        .route("/api/hello", get(hello))
        .with_state(AppState { db })
        .merge(oauth_routes)
        .merge(workflow_routes);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    println!("listening on :8080");
    axum::serve(listener, app).await?;

    Ok(())
}
