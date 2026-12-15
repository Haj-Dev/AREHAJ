mod metadata;
mod user;

use axum_extra::extract::cookie::Key;
use metadata::AppState;
use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions};
use std::env;
use std::sync::Arc;
use std::time::Duration;
use utoipa::OpenApi;
use utoipa_axum::{router::OpenApiRouter, routes};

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
    let registry = Arc::new(registry);
    backend::runner::start(
        db.clone(),
        registry.clone(),
        oauth_config.clone(),
        token_cipher.clone(),
    )?;
    let oauth_routes =
        backend::oauth::routes(db.clone(), cookie_key.clone(), oauth_config, token_cipher);
    let workflow_routes = backend::api::routes(registry, db.clone(), cookie_key.clone());

    let app_routes = OpenApiRouter::new()
        .routes(routes!(user::register))
        .routes(routes!(user::login))
        .routes(routes!(user::logout))
        .routes(routes!(user::delete_me))
        .routes(routes!(user::verify_email))
        .with_state(AppState {
            db,
            key: cookie_key,
        });

    let api_routes = OpenApiRouter::new()
        .merge(app_routes)
        .merge(oauth_routes)
        .merge(workflow_routes);

    // Every route is registered with its OpenAPI operation, and every route,
    // the OpenAPI document included, is served under `API_PREFIX`. The
    // document is assembled from the same routers that serve the requests,
    // so its paths carry the prefix too.
    let (app, document) = OpenApiRouter::with_openapi(backend::openapi::ApiDoc::openapi())
        .merge(backend::openapi::version_routes())
        .nest(backend::openapi::API_PREFIX, api_routes)
        .split_for_parts();
    let app = app.nest(
        backend::openapi::API_PREFIX,
        backend::openapi::routes(document),
    );

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    println!("listening on :8080");
    axum::serve(listener, app).await?;

    Ok(())
}
