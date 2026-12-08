mod metadata;
mod user;

use crate::user::{delete_me, login, logout, register, verify_email};
use axum::{
    routing::{delete, get, post},
    Router,
};
use axum_extra::extract::cookie::Key;
use metadata::AppState;
use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions};
use std::env;
use std::time::Duration;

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
    let bytes: String = match env::var("SECRET_BYTES") {
        Ok(n) => n,
        Err(e) => {
            eprintln!("Error: {}", e);
            return Err(anyhow::Error::from(e));
        }
    };

    let key: Key = Key::from(bytes.as_bytes());

    let app = Router::new()
        .route("/api/v1/user/register", post(register))
        .route("/api/v1/user/login", post(login))
        .route("/api/v1/user/logout", post(logout))
        .route("/api/v1/user/delete_me", delete(delete_me))
        .route("/api/v1/user/verify", get(verify_email))
        .with_state(AppState { db, key });

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    println!("listening on :8080");
    axum::serve(listener, app).await?;

    Ok(())
}
