use argon2::{
    password_hash::{phc::PasswordHash, PasswordHasher, PasswordVerifier},
    Argon2,
};
use axum::{
    extract::Query, extract::State, http::StatusCode, routing::get, routing::post, Json, Router,
};
use axum_extra::extract::cookie::{Cookie, Key, PrivateCookieJar, SameSite};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{
    postgres::{PgConnectOptions, PgPool, PgPoolOptions},
    Row,
};
use std::collections::HashMap;
use std::env;
use std::time::Duration;

#[derive(Clone)]
struct AppState {
    db: PgPool,
    key: Key,
}

#[derive(Deserialize)]
struct RegisterData {
    email: String,
    password: String,
}

fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    // Salt is generated internally via getrandom
    let hash = Argon2::default().hash_password(password.as_bytes())?;
    Ok(hash.to_string()) // $argon2id$v=19$m=19456,t=2,p=1$...
}

fn verify_password(password: &str, stored: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(stored) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

impl axum::extract::FromRef<AppState> for Key {
    fn from_ref(state: &AppState) -> Self {
        state.key.clone()
    }
}

async fn register(
    State(state): State<AppState>,
    Json(data): Json<RegisterData>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let email: String = data.email;
    let password: String = data.password;

    let hash = match hash_password(&password) {
        Ok(hash) => hash,
        Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("error: {}", e))),
    };

    match sqlx::query("INSERT INTO users (email, password) VALUES ($1, $2)")
        .bind(email)
        .bind(hash)
        .execute(&state.db)
        .await
    {
        Ok(_) => Ok(Json(json!({ "message": "Registered successfully!" }))),
        Err(e)
            if let Some(error) = e.as_database_error()
                && error.is_unique_violation() =>
        {
            Err((StatusCode::CONFLICT, "email already exists!".to_string()))
        }
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, format!("error: {}", e))),
    }
}

async fn login(
    jar: PrivateCookieJar,
    State(state): State<AppState>,
    Json(data): Json<RegisterData>,
) -> Result<PrivateCookieJar, (StatusCode, String)> {
    let email: String = data.email;
    let password: String = data.password;

    let row = match sqlx::query("SELECT id, password FROM users WHERE email = $1")
        .bind(&email)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return Err((
                StatusCode::UNAUTHORIZED,
                "email not found or wrong password!".to_string(),
            ))
        }
        Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("error: {}", e))),
    };

    let hash: String = match row.try_get("password") {
        Ok(hash) => hash,
        Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("error: {}", e))),
    };

    if !verify_password(&password, &hash) {
        return Err((
            StatusCode::UNAUTHORIZED,
            "email not found or wrong password!".to_string(),
        ));
    }

    let id: i32 = match row.try_get("id") {
        Ok(id) => id,
        Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("error: {}", e))),
    };

    let cookie = Cookie::build(("id", id.to_string()))
        .path("/")
        .http_only(true)
        .secure(false)
        .same_site(SameSite::Strict)
        .build();
    Ok(jar.add(cookie))
}

async fn logout(State(_): State<AppState>, jar: PrivateCookieJar) -> PrivateCookieJar {
    let cookie = Cookie::build(("id", "")).path("/").build();

    jar.remove(cookie)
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
    } else {
        return Err((StatusCode::BAD_REQUEST, "name is required".to_string()));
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
    let bytes: String = match env::var("SECRET_BYTES") {
        Ok(n) => n,
        Err(e) => {
            eprintln!("Error: {}", e);
            return Err(anyhow::Error::from(e));
        }
    };

    let key: Key = Key::from(bytes.as_bytes());

    let app = Router::new()
        .route("/api/hello", get(hello))
        .route("/api/v1/register", post(register))
        .route("/api/v1/login", post(login))
        .route("/api/v1/logout", post(logout))
        .with_state(AppState { db, key });

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    println!("listening on :8080");
    axum::serve(listener, app).await?;

    Ok(())
}
