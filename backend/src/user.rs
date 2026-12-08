use crate::metadata::AppState;
use argon2::{
    password_hash::{phc::PasswordHash, PasswordHasher, PasswordVerifier},
    Argon2,
};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    Json,
};
use axum_extra::extract::cookie::{Cookie, Key, PrivateCookieJar, SameSite};
use rand::distr::{Alphanumeric, SampleString};
use serde::Deserialize;
use serde_json::{
    json,
    Value::{self},
};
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

use anyhow::{Context, Result};
use lettre::{
    message::Mailbox, transport::smtp::authentication::Credentials, AsyncSmtpTransport,
    AsyncTransport, Message, Tokio1Executor,
};
use std::{collections::HashMap, env};

pub async fn send_verification_email(to: &str, verification_url: &str) -> Result<()> {
    let host = env::var("SMTP_HOST").unwrap_or_else(|_| "smtp.gmail.com".to_owned());
    let port = env::var("SMTP_PORT")
        .unwrap_or_else(|_| "587".to_owned())
        .parse::<u16>()
        .context("SMTP_PORT must be a valid port number")?;
    let username = env::var("SMTP_USERNAME").context("SMTP_USERNAME is missing")?;
    let password = env::var("SMTP_PASSWORD").context("SMTP_PASSWORD is missing")?;
    let from: Mailbox = env::var("MAIL_FROM")
        .context("MAIL_FROM is missing")?
        .parse()
        .context("MAIL_FROM must be a valid email address")?;
    let to: Mailbox = to
        .parse()
        .context("recipient must be a valid email address")?;

    let email = Message::builder()
        .from(from)
        .to(to)
        .subject("Verify your AREHAJ email")
        .body(format!(
            "Please verify your email address by opening this link:\n\n{verification_url}\n"
        ))?;

    let mailer = AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host)
        .context("could not configure SMTP relay")?
        .port(port)
        .credentials(Credentials::new(username, password))
        .build();

    mailer
        .send(email)
        .await
        .context("could not send verification email")?;

    Ok(())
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

    let string = Alphanumeric.sample_string(&mut rand::rng(), 255);

    match sqlx::query("INSERT INTO users (email, password, verify_hash) VALUES ($1, $2, $3)")
        .bind(&email)
        .bind(hash)
        .bind(&string)
        .execute(&state.db)
        .await
    {
        Ok(_) => {}
        Err(e)
            if let Some(error) = e.as_database_error()
                && error.is_unique_violation() =>
        {
            return Err((StatusCode::CONFLICT, "email already exists!".to_string()))
        }
        Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("error: {}", e))),
    }

    send_verification_email(
        &email,
        &format!(
            "{}/api/v1/user/verify?email={}&token={}",
            env::var("PUBLIC_APP_URL").unwrap_or_else(|_| "http://localhost:8000".to_string()),
            email,
            string
        ),
    )
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("error: {}", e)))?;
    Ok(Json(json!({ "message": "Registered successfully!" })))
}

pub async fn verify_email(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let email = q.get("email").map(|n| n.trim()).filter(|n| !n.is_empty());

    if email.is_none() {
        return Err((StatusCode::BAD_REQUEST, "email is required!".to_string()));
    }

    let token = q.get("token").map(|n| n.trim()).filter(|n| !n.is_empty());

    if token.is_none() {
        return Err((StatusCode::BAD_REQUEST, "token is required!".to_string()));
    }

    let email = email.unwrap();
    let token = token.unwrap();

    let row: PgRow = match sqlx::query("SELECT verify_hash FROM users WHERE email = $1")
        .bind(email)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return Err((StatusCode::NOT_FOUND, "email not found!".to_string())),
        Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("error: {}", e))),
    };

    let verify_hash: String = match row.try_get("verify_hash") {
        Ok(verify_hash) => verify_hash,
        Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("error: {}", e))),
    };

    if verify_hash != token {
        return Err((StatusCode::UNAUTHORIZED, "invalid token!".to_string()));
    }

    match sqlx::query("UPDATE users SET verified = true WHERE email = $1")
        .bind(email)
        .execute(&state.db)
        .await
    {
        Ok(_) => Ok(Json(json!({ "message": "Email verified successfully!" }))),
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

    let row: PgRow = match sqlx::query("SELECT id, password, verified FROM users WHERE email = $1")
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

    let verified: bool = match row.try_get("verified") {
        Ok(verified) => verified,
        Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("error: {}", e))),
    };

    if !verified {
        return Err((
            StatusCode::UNAUTHORIZED,
            "email not found or wrong password!".to_string(),
        ));
    }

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

pub async fn delete_me(
    State(state): State<AppState>,
    jar: PrivateCookieJar,
) -> Result<PrivateCookieJar, (StatusCode, String)> {
    let data = match jar.get("id") {
        Some(data) => data,
        None => return Err((StatusCode::UNAUTHORIZED, "No cookie found!".to_string())),
    };

    let id: i32 = match data.value().parse::<i32>() {
        Ok(id) => id,
        Err(e) => return Err((StatusCode::BAD_REQUEST, format!("error: {}", e))),
    };

    let cookie = Cookie::build(("id", "")).path("/").build();

    match sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await
    {
        Ok(res) => {
            if res.rows_affected() > 0 {
                Ok(jar.remove(cookie))
            } else {
                Err((StatusCode::UNAUTHORIZED, "No user found!".to_string()))
            }
        }
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, format!("error: {}", e))),
    }
}
