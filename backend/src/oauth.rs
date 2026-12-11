use crate::workflow::Credentials;
use anyhow::Context;
use axum::{
    extract::{FromRef, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
    Json,
};
use axum_extra::extract::cookie::{Key, PrivateCookieJar};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    ChaCha20Poly1305, Nonce,
};
use chrono::{Duration, Utc};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{postgres::PgPool, Row};
use std::{collections::HashMap, env};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

const GOOGLE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const GMAIL_PROFILE_URL: &str = "https://gmail.googleapis.com/gmail/v1/users/me/profile";
const GMAIL_READ_SCOPE: &str = "https://www.googleapis.com/auth/gmail.readonly";
const GMAIL_SEND_SCOPE: &str = "https://www.googleapis.com/auth/gmail.send";
const OAUTH_STATE_TTL_MINUTES: i64 = 10;

#[derive(Clone)]
struct OAuthState {
    db: PgPool,
    client: reqwest::Client,
    cookie_key: Key,
    config: GoogleOAuthConfig,
    cipher: TokenCipher,
}

impl FromRef<OAuthState> for Key {
    fn from_ref(state: &OAuthState) -> Self {
        state.cookie_key.clone()
    }
}

#[derive(Clone)]
pub struct GoogleOAuthConfig {
    client_id: String,
    client_secret: String,
    redirect_uri: String,
}

impl GoogleOAuthConfig {
    pub fn from_env() -> anyhow::Result<Self> {
        let client_id = required_env("GOOGLE_CLIENT_ID")?;
        let client_secret = required_env("GOOGLE_CLIENT_SECRET")?;
        let redirect_uri = required_env("GOOGLE_REDIRECT_URI")?;
        Self::new(client_id, client_secret, redirect_uri)
    }

    fn new(client_id: String, client_secret: String, redirect_uri: String) -> anyhow::Result<Self> {
        anyhow::ensure!(!client_id.trim().is_empty(), "Google client ID is empty");
        anyhow::ensure!(
            !client_secret.trim().is_empty(),
            "Google client secret is empty"
        );
        let redirect = Url::parse(&redirect_uri)?;
        let local_http = redirect.scheme() == "http"
            && matches!(
                redirect.host_str(),
                Some("localhost" | "127.0.0.1" | "[::1]")
            );
        anyhow::ensure!(
            redirect.scheme() == "https" || local_http,
            "GOOGLE_REDIRECT_URI must use HTTPS except for localhost development"
        );
        Ok(Self {
            client_id,
            client_secret,
            redirect_uri,
        })
    }
}

#[derive(Clone)]
pub struct TokenCipher {
    key: [u8; 32],
}

impl TokenCipher {
    pub fn from_env() -> anyhow::Result<Self> {
        let encoded_key = required_env("CONNECTION_ENCRYPTION_KEY")?;
        Self::from_encoded_key(&encoded_key)
    }

    fn from_encoded_key(encoded_key: &str) -> anyhow::Result<Self> {
        let decoded_key = URL_SAFE_NO_PAD.decode(encoded_key)?;
        let key: [u8; 32] = decoded_key
            .try_into()
            .map_err(|_| anyhow::anyhow!("CONNECTION_ENCRYPTION_KEY must decode to 32 bytes"))?;
        Ok(Self { key })
    }

    fn encrypt(&self, plaintext: &str, associated_data: &[u8]) -> anyhow::Result<Vec<u8>> {
        let cipher = ChaCha20Poly1305::new((&self.key).into());
        let nonce_bytes = Uuid::new_v4().as_bytes()[..12].to_vec();
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ciphertext = cipher
            .encrypt(
                nonce,
                Payload {
                    msg: plaintext.as_bytes(),
                    aad: associated_data,
                },
            )
            .map_err(|_| anyhow::anyhow!("token encryption failed"))?;
        let mut encrypted = nonce_bytes;
        encrypted.extend_from_slice(&ciphertext);
        Ok(encrypted)
    }

    fn decrypt(&self, encrypted: &[u8], associated_data: &[u8]) -> anyhow::Result<String> {
        anyhow::ensure!(encrypted.len() > 12, "encrypted token is truncated");
        let cipher = ChaCha20Poly1305::new((&self.key).into());
        let plaintext = cipher
            .decrypt(
                Nonce::from_slice(&encrypted[..12]),
                Payload {
                    msg: &encrypted[12..],
                    aad: associated_data,
                },
            )
            .map_err(|_| anyhow::anyhow!("token decryption failed"))?;
        String::from_utf8(plaintext).map_err(Into::into)
    }
}

#[derive(Clone)]
pub struct CredentialVault {
    db: PgPool,
    client: reqwest::Client,
    config: GoogleOAuthConfig,
    cipher: TokenCipher,
}

impl CredentialVault {
    pub fn new(db: PgPool, config: GoogleOAuthConfig, cipher: TokenCipher) -> Self {
        Self {
            db,
            client: reqwest::Client::new(),
            config,
            cipher,
        }
    }

    pub async fn load_for_user(
        &self,
        user_id: i32,
        connection_ids: &[Uuid],
    ) -> anyhow::Result<HashMap<Uuid, Credentials>> {
        let rows = sqlx::query(
            "SELECT id, access_token, refresh_token, expires_at \
               FROM connections \
              WHERE user_id = $1 AND id = ANY($2) AND status = 'active'",
        )
        .bind(user_id)
        .bind(connection_ids)
        .fetch_all(&self.db)
        .await?;
        let mut credentials = HashMap::with_capacity(rows.len());
        for row in rows {
            let id: Uuid = row.try_get("id")?;
            let encrypted_access: Vec<u8> = row.try_get("access_token")?;
            let encrypted_refresh: Option<Vec<u8>> = row.try_get("refresh_token")?;
            let expires_at: Option<chrono::DateTime<Utc>> = row.try_get("expires_at")?;
            let mut access_token = self
                .cipher
                .decrypt(&encrypted_access, b"gmail-access-token")
                .context("connection access token could not be decrypted")?;
            let refresh_token = encrypted_refresh
                .as_deref()
                .map(|token| self.cipher.decrypt(token, b"gmail-refresh-token"))
                .transpose()
                .context("connection refresh token could not be decrypted")?;

            if expires_at.is_some_and(|expiry| expiry <= Utc::now() + chrono::Duration::seconds(60))
            {
                let Some(refresh_token_value) = refresh_token.as_deref() else {
                    sqlx::query("UPDATE connections SET status = 'needs_reauth' WHERE id = $1")
                        .bind(id)
                        .execute(&self.db)
                        .await?;
                    anyhow::bail!("connection requires reauthorization");
                };
                let response = self
                    .client
                    .post(GOOGLE_TOKEN_URL)
                    .form(&[
                        ("client_id", self.config.client_id.as_str()),
                        ("client_secret", self.config.client_secret.as_str()),
                        ("refresh_token", refresh_token_value),
                        ("grant_type", "refresh_token"),
                    ])
                    .send()
                    .await
                    .context("Google token refresh request failed")?;
                if !response.status().is_success() {
                    if matches!(
                        response.status(),
                        reqwest::StatusCode::BAD_REQUEST | reqwest::StatusCode::UNAUTHORIZED
                    ) {
                        sqlx::query("UPDATE connections SET status = 'needs_reauth' WHERE id = $1")
                            .bind(id)
                            .execute(&self.db)
                            .await?;
                        anyhow::bail!("connection requires reauthorization");
                    }
                    anyhow::bail!("Google token refresh failed");
                }
                let refreshed: GoogleTokenResponse = response
                    .json()
                    .await
                    .context("Google token refresh response was invalid")?;
                access_token = refreshed.access_token;
                let encrypted = self.cipher.encrypt(&access_token, b"gmail-access-token")?;
                let expires_in = i64::try_from(refreshed.expires_in)?;
                sqlx::query(
                    "UPDATE connections SET access_token = $2, expires_at = $3 \
                      WHERE id = $1 AND user_id = $4",
                )
                .bind(id)
                .bind(encrypted)
                .bind(Utc::now() + chrono::Duration::seconds(expires_in))
                .bind(user_id)
                .execute(&self.db)
                .await?;
            }
            credentials.insert(
                id,
                Credentials {
                    access_token,
                    refresh_token,
                },
            );
        }
        Ok(credentials)
    }
}

pub fn routes(
    db: PgPool,
    cookie_key: Key,
    config: GoogleOAuthConfig,
    cipher: TokenCipher,
) -> OpenApiRouter {
    let state = OAuthState {
        db,
        client: reqwest::Client::new(),
        cookie_key,
        config,
        cipher,
    };
    OpenApiRouter::new()
        .routes(routes!(start_google_oauth))
        .routes(routes!(google_oauth_callback))
        .with_state(state)
}

/// Starts the Google authorization-code flow (PKCE) for the signed-in user.
#[utoipa::path(
    get,
    path = "/oauth/google/start",
    tag = "oauth",
    responses(
        (status = 307, description = "Redirect to Google's consent screen",
            headers(("location" = String, description = "Google authorization URL"))),
        (status = 401, description = "Not signed in", body = String, content_type = "text/plain"),
        (status = 500, description = "State could not be stored", body = String, content_type = "text/plain")
    )
)]
async fn start_google_oauth(
    State(state): State<OAuthState>,
    jar: PrivateCookieJar,
) -> Result<Redirect, (StatusCode, String)> {
    let user_id = jar
        .get("id")
        .and_then(|cookie| cookie.value().parse::<i32>().ok())
        .filter(|id| *id > 0)
        .ok_or((StatusCode::UNAUTHORIZED, "Sign in first".to_owned()))?;

    let user_exists: Option<i32> = sqlx::query_scalar("SELECT id FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| internal_error())?;
    if user_exists.is_none() {
        return Err((StatusCode::UNAUTHORIZED, "Sign in first".to_owned()));
    }

    let state_token = Uuid::new_v4().simple().to_string();
    let (verifier, challenge) = create_pkce_pair();
    let encrypted_verifier = state
        .cipher
        .encrypt(&verifier, b"google-oauth-verifier")
        .map_err(|_| internal_error())?;
    let state_hash = hash_oauth_state(&state_token);
    let expires_at = Utc::now() + Duration::minutes(OAUTH_STATE_TTL_MINUTES);

    sqlx::query("DELETE FROM oauth_states WHERE expires_at <= now()")
        .execute(&state.db)
        .await
        .map_err(|_| internal_error())?;
    sqlx::query(
        "INSERT INTO oauth_states (state_hash, user_id, provider, code_verifier, expires_at) \
         VALUES ($1, $2, 'google', $3, $4)",
    )
    .bind(state_hash)
    .bind(user_id)
    .bind(encrypted_verifier)
    .bind(expires_at)
    .execute(&state.db)
    .await
    .map_err(|_| internal_error())?;

    let authorization_url = build_authorization_url(&state.config, &state_token, &challenge)
        .map_err(|_| internal_error())?;
    Ok(Redirect::temporary(authorization_url.as_str()))
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
struct CallbackQuery {
    /// One-time state issued by `/oauth/google/start`.
    state: String,
    /// Authorization code, present when the user granted access.
    code: Option<String>,
    /// Error code, present when the user refused or Google failed.
    error: Option<String>,
}

#[derive(Serialize, utoipa::ToSchema)]
struct ConnectedAccount {
    id: Uuid,
    service_id: &'static str,
    external_account: String,
    status: &'static str,
}

/// Google redirects here; stores the user's encrypted Gmail tokens.
#[utoipa::path(
    get,
    path = "/oauth/google/callback",
    tag = "oauth",
    params(CallbackQuery),
    responses(
        (status = 200, description = "Gmail connection stored", body = ConnectedAccount),
        (status = 400, description = "Missing, invalid, expired or reused state; authorization refused; or missing code", body = String, content_type = "text/plain"),
        (status = 403, description = "Google did not grant the required Gmail scopes", body = String, content_type = "text/plain"),
        (status = 500, description = "Persistence or encryption failure", body = String, content_type = "text/plain"),
        (status = 502, description = "Google request failed, or no refresh token was issued", body = String, content_type = "text/plain")
    )
)]
async fn google_oauth_callback(
    State(state): State<OAuthState>,
    Query(query): Query<CallbackQuery>,
) -> Result<Json<ConnectedAccount>, (StatusCode, String)> {
    if !valid_oauth_state(&query.state) {
        return Err((
            StatusCode::BAD_REQUEST,
            "OAuth state is invalid, expired, or already used".to_owned(),
        ));
    }
    let state_hash = hash_oauth_state(&query.state);
    let stored_state = sqlx::query(
        "DELETE FROM oauth_states \
          WHERE state_hash = $1 AND provider = 'google' AND expires_at > now() \
      RETURNING user_id, code_verifier",
    )
    .bind(state_hash)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| internal_error())?
    .ok_or((
        StatusCode::BAD_REQUEST,
        "OAuth state is invalid, expired, or already used".to_owned(),
    ))?;

    if query.error.is_some() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Google authorization was not completed".to_owned(),
        ));
    }
    let code = query
        .code
        .filter(|code| !code.is_empty())
        .ok_or((StatusCode::BAD_REQUEST, "Missing OAuth code".to_owned()))?;
    let user_id: i32 = stored_state
        .try_get("user_id")
        .map_err(|_| internal_error())?;
    let encrypted_verifier: Vec<u8> = stored_state
        .try_get("code_verifier")
        .map_err(|_| internal_error())?;
    let verifier = state
        .cipher
        .decrypt(&encrypted_verifier, b"google-oauth-verifier")
        .map_err(|_| internal_error())?;

    let token_response = state
        .client
        .post(GOOGLE_TOKEN_URL)
        .form(&[
            ("code", code.as_str()),
            ("client_id", state.config.client_id.as_str()),
            ("client_secret", state.config.client_secret.as_str()),
            ("redirect_uri", state.config.redirect_uri.as_str()),
            ("grant_type", "authorization_code"),
            ("code_verifier", verifier.as_str()),
        ])
        .send()
        .await
        .map_err(|_| upstream_error())?;
    if !token_response.status().is_success() {
        return Err(upstream_error());
    }
    let token: GoogleTokenResponse = token_response.json().await.map_err(|_| upstream_error())?;

    let granted_scopes: Vec<String> = token
        .scope
        .as_deref()
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    if !has_required_gmail_scopes(&granted_scopes) {
        return Err((
            StatusCode::FORBIDDEN,
            "Google did not grant the required Gmail permissions".to_owned(),
        ));
    }

    let profile_response = state
        .client
        .get(GMAIL_PROFILE_URL)
        .bearer_auth(&token.access_token)
        .send()
        .await
        .map_err(|_| upstream_error())?;
    if !profile_response.status().is_success() {
        return Err(upstream_error());
    }
    let profile: GmailProfile = profile_response
        .json()
        .await
        .map_err(|_| upstream_error())?;
    let external_account = profile
        .email_address
        .filter(|email| !email.is_empty())
        .ok_or_else(upstream_error)?;

    if token.refresh_token.is_none() {
        let existing_refresh_token: Option<bool> = sqlx::query_scalar(
            "SELECT refresh_token IS NOT NULL FROM connections \
              WHERE user_id = $1 AND service_id = 'gmail' AND external_account = $2",
        )
        .bind(user_id)
        .bind(&external_account)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| internal_error())?;
        if !existing_refresh_token.unwrap_or(false) {
            return Err((
                StatusCode::BAD_GATEWAY,
                "Google did not issue a refresh token; remove this app's Google access and connect again".to_owned(),
            ));
        }
    }

    let encrypted_access_token = state
        .cipher
        .encrypt(&token.access_token, b"gmail-access-token")
        .map_err(|_| internal_error())?;
    let encrypted_refresh_token = token
        .refresh_token
        .as_deref()
        .map(|token| state.cipher.encrypt(token, b"gmail-refresh-token"))
        .transpose()
        .map_err(|_| internal_error())?;
    let expires_in = i64::try_from(token.expires_in).map_err(|_| internal_error())?;
    let expires_at = Utc::now() + Duration::seconds(expires_in);

    let row = sqlx::query(
        "INSERT INTO connections \
            (id, user_id, service_id, external_account, scopes, access_token, refresh_token, expires_at, status) \
         VALUES ($1, $2, 'gmail', $3, $4, $5, $6, $7, 'active') \
         ON CONFLICT (user_id, service_id, external_account) DO UPDATE SET \
            scopes = EXCLUDED.scopes, \
            access_token = EXCLUDED.access_token, \
            refresh_token = COALESCE(EXCLUDED.refresh_token, connections.refresh_token), \
            expires_at = EXCLUDED.expires_at, \
            status = 'active' \
         RETURNING id",
    )
    .bind(Uuid::new_v4())
    .bind(user_id)
    .bind(&external_account)
    .bind(granted_scopes)
    .bind(encrypted_access_token)
    .bind(encrypted_refresh_token)
    .bind(expires_at)
    .fetch_one(&state.db)
    .await
    .map_err(|_| internal_error())?;
    let connection_id: Uuid = row.try_get("id").map_err(|_| internal_error())?;

    Ok(Json(ConnectedAccount {
        id: connection_id,
        service_id: "gmail",
        external_account,
        status: "active",
    }))
}

#[derive(Deserialize)]
struct GoogleTokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
    scope: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GmailProfile {
    email_address: Option<String>,
}

fn required_env(name: &str) -> anyhow::Result<String> {
    let value = env::var(name)?;
    anyhow::ensure!(!value.trim().is_empty(), "{name} must not be empty");
    Ok(value)
}

fn create_pkce_pair() -> (String, String) {
    let verifier = format!(
        "{}{}{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

fn build_authorization_url(
    config: &GoogleOAuthConfig,
    state: &str,
    challenge: &str,
) -> anyhow::Result<Url> {
    let scope = format!("{GMAIL_READ_SCOPE} {GMAIL_SEND_SCOPE}");
    let mut authorization_url = Url::parse(GOOGLE_AUTH_URL)?;
    authorization_url.query_pairs_mut().extend_pairs([
        ("client_id", config.client_id.as_str()),
        ("redirect_uri", config.redirect_uri.as_str()),
        ("response_type", "code"),
        ("scope", scope.as_str()),
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("include_granted_scopes", "true"),
        ("state", state),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
    ]);
    Ok(authorization_url)
}

fn hash_oauth_state(state: &str) -> Vec<u8> {
    Sha256::digest(state.as_bytes()).to_vec()
}

fn valid_oauth_state(state: &str) -> bool {
    state.len() == 32 && state.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn has_required_gmail_scopes(scopes: &[String]) -> bool {
    scopes.iter().any(|scope| scope == GMAIL_READ_SCOPE)
        && scopes.iter().any(|scope| scope == GMAIL_SEND_SCOPE)
}

fn internal_error() -> (StatusCode, String) {
    eprintln!("OAuth persistence or encryption operation failed");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        "OAuth operation failed".to_owned(),
    )
}

fn upstream_error() -> (StatusCode, String) {
    (
        StatusCode::BAD_GATEWAY,
        "Google OAuth request failed".to_owned(),
    )
}

impl IntoResponse for ConnectedAccount {
    fn into_response(self) -> Response {
        Json(json!(self)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_https_and_localhost_redirect_uris_only() {
        assert!(GoogleOAuthConfig::new(
            "client".to_owned(),
            "secret".to_owned(),
            "https://example.com/api/v1/oauth/google/callback".to_owned(),
        )
        .is_ok());
        assert!(GoogleOAuthConfig::new(
            "client".to_owned(),
            "secret".to_owned(),
            "http://localhost:8080/api/v1/oauth/google/callback".to_owned(),
        )
        .is_ok());
        assert!(GoogleOAuthConfig::new(
            "client".to_owned(),
            "secret".to_owned(),
            "http://example.com/api/v1/oauth/google/callback".to_owned(),
        )
        .is_err());
        assert!(GoogleOAuthConfig::new(
            "client".to_owned(),
            "secret".to_owned(),
            "not a URL".to_owned(),
        )
        .is_err());
    }

    #[test]
    fn rejects_empty_oauth_client_credentials() {
        assert!(GoogleOAuthConfig::new(
            " ".to_owned(),
            "secret".to_owned(),
            "https://example.com/callback".to_owned(),
        )
        .is_err());
        assert!(GoogleOAuthConfig::new(
            "client".to_owned(),
            "".to_owned(),
            "https://example.com/callback".to_owned(),
        )
        .is_err());
    }

    #[test]
    fn token_cipher_rejects_bad_key_encodings() {
        assert!(TokenCipher::from_encoded_key("!").is_err());
        assert!(TokenCipher::from_encoded_key(&URL_SAFE_NO_PAD.encode([3; 31])).is_err());
        assert!(TokenCipher::from_encoded_key(&URL_SAFE_NO_PAD.encode([3; 33])).is_err());
        assert!(TokenCipher::from_encoded_key(&URL_SAFE_NO_PAD.encode([3; 32])).is_ok());
    }

    #[test]
    fn token_cipher_round_trips_and_authenticates_ciphertext() {
        let cipher = TokenCipher { key: [7; 32] };
        let encrypted = cipher
            .encrypt("access-token-secret", b"gmail-access-token")
            .unwrap();
        assert_ne!(encrypted, b"access-token-secret");
        assert_eq!(
            cipher.decrypt(&encrypted, b"gmail-access-token").unwrap(),
            "access-token-secret"
        );
        assert!(cipher.decrypt(&encrypted, b"gmail-refresh-token").is_err());
        let mut tampered = encrypted.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(cipher.decrypt(&tampered, b"gmail-access-token").is_err());
        assert!(cipher
            .decrypt(&encrypted[..12], b"gmail-access-token")
            .is_err());
        assert!(TokenCipher { key: [8; 32] }
            .decrypt(&encrypted, b"gmail-access-token")
            .is_err());
    }

    #[test]
    fn creates_pkce_verifier_and_s256_challenge() {
        let (verifier, challenge) = create_pkce_pair();
        assert!((43..=128).contains(&verifier.len()));
        assert!(verifier.bytes().all(|byte| byte.is_ascii_alphanumeric()));
        assert_eq!(challenge.len(), 43);
        assert_eq!(
            challenge,
            URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
        );
    }

    #[test]
    fn builds_authorization_url_with_required_oauth_parameters() {
        let config = GoogleOAuthConfig::new(
            "client id".to_owned(),
            "secret".to_owned(),
            "https://example.com/api/v1/oauth/google/callback".to_owned(),
        )
        .unwrap();
        let url = build_authorization_url(&config, "0123456789abcdef0123456789abcdef", "challenge")
            .unwrap();
        let query: std::collections::BTreeMap<String, String> = url
            .query_pairs()
            .map(|(key, value)| (key.into(), value.into()))
            .collect();

        assert_eq!(
            url.origin().ascii_serialization(),
            "https://accounts.google.com"
        );
        assert_eq!(
            query.get("client_id").map(String::as_str),
            Some("client id")
        );
        assert_eq!(
            query.get("redirect_uri").map(String::as_str),
            Some("https://example.com/api/v1/oauth/google/callback")
        );
        assert_eq!(
            query.get("state").map(String::as_str),
            Some("0123456789abcdef0123456789abcdef")
        );
        assert_eq!(
            query.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(
            query.get("access_type").map(String::as_str),
            Some("offline")
        );
        assert!(query.get("scope").is_some_and(|scope| {
            scope.contains(GMAIL_READ_SCOPE) && scope.contains(GMAIL_SEND_SCOPE)
        }));
    }

    #[test]
    fn validates_one_time_state_shape_and_hashing() {
        let state = Uuid::new_v4().simple().to_string();
        assert!(valid_oauth_state(&state));
        assert!(!valid_oauth_state("short"));
        assert!(!valid_oauth_state("0123456789abcdef0123456789abcdef!"));
        assert_ne!(hash_oauth_state(&state), state.as_bytes());
    }

    #[test]
    fn requires_both_gmail_scopes() {
        assert!(has_required_gmail_scopes(&[
            GMAIL_READ_SCOPE.to_owned(),
            GMAIL_SEND_SCOPE.to_owned(),
        ]));
        assert!(!has_required_gmail_scopes(&[GMAIL_READ_SCOPE.to_owned()]));
        assert!(!has_required_gmail_scopes(&[]));
    }
}
