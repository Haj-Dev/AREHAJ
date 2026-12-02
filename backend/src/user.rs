use crate::metadata::AppState;
use argon2::{
    password_hash::{phc::PasswordHash, PasswordHasher, PasswordVerifier},
    Argon2,
};
use axum::{extract::State, http::StatusCode, Json};
use axum_extra::extract::cookie::{Cookie, Key, PrivateCookieJar, SameSite};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{postgres::PgRow, Row};

#[derive(Deserialize)]
pub struct RegisterData {
    email: String,
    password: String,
}

fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    let hash = Argon2::default().hash_password(password.as_bytes())?;
    Ok(hash.to_string())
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

pub async fn register(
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

pub async fn login(
    jar: PrivateCookieJar,
    State(state): State<AppState>,
    Json(data): Json<RegisterData>,
) -> Result<PrivateCookieJar, (StatusCode, String)> {
    let email: String = data.email;
    let password: String = data.password;

    let row: PgRow = match sqlx::query("SELECT id, password FROM users WHERE email = $1")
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

pub async fn logout(State(_): State<AppState>, jar: PrivateCookieJar) -> PrivateCookieJar {
    let cookie = Cookie::build(("id", "")).path("/").build();

    jar.remove(cookie)
}
