# Backend Architecture

This directory contains the Rust API and workflow engine foundation, plus the PostgreSQL image configuration and database maintenance scripts. The backend is one Rust package: `src/main.rs` is the executable entry point and `src/lib.rs` exposes the reusable modules.

## Layout

```text
backend/
├── Cargo.toml
├── Cargo.lock
├── Dockerfile
├── architecture.md
├── db/
│   ├── schema.sql
│   ├── backup.sh
│   ├── restore_backup.sh
│   ├── cleanup_logs.sh
│   ├── crontab
│   ├── entrypoint.sh
│   ├── postgresql.conf
│   └── ...
└── src/
    ├── main.rs
    ├── lib.rs
    ├── api.rs
    ├── metadata.rs
    ├── oauth.rs
    ├── openapi.rs
    ├── runner.rs
    ├── store.rs
    ├── user.rs
    ├── connectors/
    └── workflow/
```

## Rust Sources

| File | Responsibility |
| --- | --- |
| [`Cargo.toml`](Cargo.toml) | Package metadata, Rust edition, and direct dependency declarations. |
| [`Cargo.lock`](Cargo.lock) | Exact resolved dependency versions used by reproducible builds. |
| [`Dockerfile`](Dockerfile) | Multi-stage Rust build for the backend executable. |

### Application Modules

| File | Responsibility |
| --- | --- |
| [`src/main.rs`](src/main.rs) | Starts the PostgreSQL pool, loads cookie/OAuth secrets, registers Gmail connectors, starts the workflow runner, mounts the account, OAuth and workflow routers, and serves HTTP on port `8080`. Every route is served under `/api/v1` (`openapi::API_PREFIX`), the OpenAPI document included, except `GET /version`. |
| [`src/lib.rs`](src/lib.rs) | Declares the reusable `api`, `connectors`, `oauth`, `openapi`, `runner`, `store`, and `workflow` modules for the binary and tests. `user` and `metadata` are declared by `main.rs` and belong to the binary only. |
| [`src/user.rs`](src/user.rs) | Local accounts: `POST /user/register` (Argon2 hash, verification email over SMTP), `GET /user/verify`, `POST /user/login` (sets the encrypted private `id` cookie, refuses unverified accounts), `POST /user/logout`, and `DELETE /user/delete_me`. |
| [`src/metadata.rs`](src/metadata.rs) | `AppState` shared by the account routes: the database pool and the cookie key. |
| [`src/openapi.rs`](src/openapi.rs) | Serves the OpenAPI document at `GET /api/v1/openapi.json`, Swagger UI at `GET /api/v1/docs`, and the release tag at `GET /version`. Application routes are registered with `utoipa_axum::OpenApiRouter` and `#[utoipa::path]`; the document and UI delivery routes are plain Axum routes. Route tests call `assert_documented` to fail when a tested response's status or media type is missing from the document. |
| [`src/api.rs`](src/api.rs) | Workflow-facing HTTP routes under `/api/v1`: `GET /catalogue`, `GET /session`, `GET /connections`, `POST /workflows/validate`, the workflow routes `GET`/`POST /workflows` and `GET`/`PUT`/`PATCH`/`DELETE /workflows/{id}`, and the run history `GET /workflows/{id}/runs`. They are scoped to the user ID in the login flow's encrypted private cookie and load that user's connections. |
| [`src/oauth.rs`](src/oauth.rs) | Google authorization-code OAuth with PKCE and encrypted token storage; also provides the runner's credential vault for decrypting and refreshing Gmail access tokens. The start route requires the login flow's encrypted `id` cookie; the callback validates and consumes one-time DB state, exchanges the code, checks Gmail scopes, fetches the Gmail profile, and saves encrypted tokens in `connections`. |
| [`src/store.rs`](src/store.rs) | PostgreSQL repository for workflow CRUD, immutable versioning, trigger state, connections, and atomic node ID allocation. |
| [`src/connectors/mod.rs`](src/connectors/mod.rs) | Connector module index. |
| [`src/connectors/gmail.rs`](src/connectors/gmail.rs) | Gmail catalogue descriptors and executable connectors: `gmail.email_received` polls Gmail history and fetches messages; `gmail.send_email` composes mail, and `gmail.forward_email` forwards the trigger's sender, subject, and plain-text body to a configured recipient. |
| [`src/workflow/mod.rs`](src/workflow/mod.rs) | Public exports for workflow definitions, catalogue contracts, validation/compiled types, template parsing, and execution. Also includes the workflow unit-test module. |
| [`src/workflow/definition.rs`](src/workflow/definition.rs) | Serde data model for workflow definitions: trigger, ordered sequences, reactions, nested conditions, predicate operands/operators, IDs, and references. Unknown fields are rejected on the definition structs. |
| [`src/workflow/catalogue.rs`](src/workflow/catalogue.rs) | Service/action/reaction descriptors, value and parameter types, connector traits, connector errors, execution context, and the registry. The registry checks descriptors against executable connector implementations and only publishes registered implementations. |
| [`src/workflow/template.rs`](src/workflow/template.rs) | Small parser for `{{ node_id.output_key }}` references. It returns literal/reference segments and rejects malformed references. |
| [`src/workflow/validation.rs`](src/workflow/validation.rs) | Compiles a definition against the catalogue and user connection summaries. Checks structure limits, IDs, node visibility, params, templates, predicates, output types, and connection scopes; returns all validation errors or a compiled workflow. |
| [`src/workflow/engine.rs`](src/workflow/engine.rs) | Executor for compiled workflows: resolves values, evaluates predicates, executes only the selected branch, records step outcomes, enforces required outputs, and retries transient connector failures. |
| [`src/runner.rs`](src/runner.rs) | Background worker that leases due polling triggers and queued runs, deduplicates trigger events, invokes the executor, and persists run and step outcomes. Expired run leases are retried; connectors should use the run/node idempotency key when supported. |
| [`src/workflow/tests.rs`](src/workflow/tests.rs) | Unit tests for workflow parsing, compilation, reference scope, conditions, and runtime behavior. |

## Adding Connector Actions and Reactions

Connector implementations live under [`src/connectors/`](src/connectors/). Keep a provider's descriptors, API calls, response parsing, and provider-specific tests together in its own module, following [`src/connectors/gmail.rs`](src/connectors/gmail.rs).

### 1. Create a provider module

For a new provider, add a file such as `src/connectors/github.rs`, then export it from [`src/connectors/mod.rs`](src/connectors/mod.rs):

```rust
pub mod github;
```

If the provider needs a new external crate, confirm it before adding it to `Cargo.toml`.

### 2. Describe the service and nodes

Build one `ServiceDescriptor` containing the provider ID, localized name, auth kind, actions, and reactions. Use stable IDs such as `github.push` and `github.create_issue`; bump a node's `version` if its params or outputs change incompatibly.

Every descriptor should accurately declare:

- `params`: key, `ValueType`, whether it is required, whether it accepts templates, localized label, and enum options where applicable.
- `outputs`: key, `ValueType`, localized label, and whether it is guaranteed on success (`always`).
- For an action, its hook kind and poll interval when polling.

These declarations drive catalogue discovery and validation, so keep them aligned with what the implementation actually accepts and returns. V1 values are scalar; flatten provider arrays or objects into scalar outputs.

### 3. Implement an action or reaction

An **action** detects events and implements one of these traits from `workflow/catalogue.rs`:

- `PollingAction`: implement `init_cursor` and `poll`. The cursor is provider-owned JSON. Return stable event keys so the scheduler can deduplicate events. `init_cursor` should start at "now" when the trigger is enabled.
- `WebhookAction`: implement `subscribe`, `unsubscribe`, and `parse`. Verify provider signatures before accepting webhook payloads.

A **reaction** implements `Reaction::execute`. It receives resolved parameters and `ExecCtx` (credentials, shared HTTP client, and an optional idempotency key); return only declared outputs. Do not query PostgreSQL or read stored tokens in connector code.

Map provider failures to `ConnectorError` deliberately: use `Transient` for retryable failures (including `Retry-After` when available), `Permanent` for rejected requests, and `AuthRevoked` when authorization is no longer valid. Never include access tokens or other secrets in returned errors.

### 4. Register descriptors and implementations

Each provider module should expose a `register(&mut Registry)` function. The required order is:

1. Construct the service descriptor and the connector implementations from its node descriptors.
2. Call `registry.register_service(service)`.
3. Register each action with `registry.register_action(ActionImpl::Poll(...))` or `ActionImpl::Webhook(...)`.
4. Register each reaction with `registry.register_reaction(...)`.

The registry requires an action's implementation kind to match its declared `HookKind`, and requires the implementation's descriptor to exactly match the service descriptor. Unregistered descriptors are omitted from catalogue discovery and validation.

Then call the provider's registration function in `src/main.rs` alongside `gmail::register`. Map its registration error into the startup error type, as Gmail currently does. Startup registration is the single source of truth used by `/catalogue`, workflow validation, and execution.

### 5. Handle authorization and configuration

For a service using OAuth, declare the provider and scopes in `AuthKind::OAuth2`. Also update the OAuth flow in `src/oauth.rs` to request and verify any new scopes; otherwise users will see the service in the catalogue but cannot obtain a connection with the permissions it needs. Keep tokens in the connection store encrypted and let the future Vault layer supply credentials through `ExecCtx`.

Document any provider-specific environment variables in `.env.example` and Compose. Do not hard-code client secrets, API keys, or tokens in source. Services using a new auth mechanism may need additional approved dependencies and corresponding OAuth/configuration work.

### 6. Test the connector locally

Add tests inside the provider module for descriptor IDs and declared params/outputs, provider response parsing, missing or malformed fields, event-key stability, MIME/request construction, and error classification. Keep parsing and formatting logic in pure helpers where possible so tests do not need network access or real credentials. Use a mock HTTP server if request/response behavior needs to be exercised.

Before considering a connector ready, verify that:

- Every descriptor has a matching registered implementation.
- Every output marked `always` is present and non-null on success.
- Optional outputs are omitted rather than fabricated when the provider has no value.
- Poll cursors advance safely and event keys are stable across overlapping polls.
- Reactions use the supplied idempotency key when the provider supports idempotency.
- Required scopes and configuration are documented and granted by OAuth.

## Database Files

| File | Responsibility |
| --- | --- |
| [`db/schema.sql`](db/schema.sql) | Creates the users, connections, workflows, versions, trigger state/events, runs, run steps, and OAuth state tables and indexes. PostgreSQL applies it only when initializing a new data directory; it does not update an existing volume. |
| [`db/Dockerfile`](db/Dockerfile) | Builds the PostgreSQL image with initialization, maintenance scripts, cron configuration, log rotation, and PostgreSQL configuration. |
| [`db/backup.sh`](db/backup.sh) | Creates a compressed `pg_dump` backup and removes backups older than seven days. |
| [`db/restore_backup.sh`](db/restore_backup.sh) | Validates and restores a selected compressed SQL backup. Restoring replaces the target database contents. |
| [`db/restore_backup.md`](db/restore_backup.md) | Documents the manual restore command and destructive effect. |
| [`db/cleanup_logs.sh`](db/cleanup_logs.sh) | Deletes PostgreSQL log files older than six days. |
| [`db/crontab`](db/crontab) | Schedules database backups and log cleanup at midnight in the container's local time. |
| [`db/backup_logrotate`](db/backup_logrotate) | Logrotate policy for the backup log. |
| [`db/entrypoint.sh`](db/entrypoint.sh) | Starts cron maintenance and then launches the PostgreSQL container command. |
| [`db/postgresql.conf`](db/postgresql.conf) | PostgreSQL server configuration used by the database image. |

## Startup and Request Flow

1. The PostgreSQL image runs `db/schema.sql` when creating a fresh data directory.
2. `main.rs` creates a PostgreSQL pool using SQLx `PgConnectOptions` and retries while the database starts; it does not apply schema changes.
3. Startup loads `SECRET_BYTES`, `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `GOOGLE_REDIRECT_URI`, and `CONNECTION_ENCRYPTION_KEY`. The SMTP variables and `PUBLIC_APP_URL` are read when a verification email is sent.
4. Gmail action/reaction implementations are registered in a shared `Registry`; the runner starts polling active triggers and draining queued runs.
5. The account, OAuth and workflow API routers are merged and nested under `/api/v1`; `GET /version` is added at the root.

Account flow:

1. `POST /api/v1/user/register` stores the email and an Argon2 password hash, and emails a verification link built from `PUBLIC_APP_URL`. If the email cannot be sent, nothing is stored.
2. `GET /api/v1/user/verify` marks the account as verified.
3. `POST /api/v1/user/login` checks the password of a verified account and sets the private `id` cookie, which every protected route reads.

OAuth connection flow:

1. The signed-in browser opens `GET /api/v1/oauth/google/start`.
2. The server reads the user ID from the encrypted private cookie, creates one-time state and a PKCE verifier, and stores the hashed state and encrypted verifier in PostgreSQL.
3. Google redirects to `GET /api/v1/oauth/google/callback`.
4. The callback consumes valid, unexpired state, exchanges the authorization code, verifies the required Gmail read/send scopes, fetches the Gmail account email, encrypts tokens, and upserts the user's Gmail connection.

## Using the Workflow API with curl

Set the API base URL first:

```sh
API=http://localhost:8080/api/v1
```

Inspect the registered services, actions, and reactions before composing a definition:

```sh
curl --fail-with-body --silent --show-error "$API/catalogue"
```

The OpenAPI document for the mounted routes is available at:

```sh
curl --fail-with-body --silent --show-error "$API/openapi.json"
```

`POST /workflows/validate` accepts a raw definition and checks it against the authenticated user's connections:

```sh
curl --include --silent --show-error \
    --request POST "$API/workflows/validate" \
    --header 'Content-Type: application/json' \
    --data-binary '{
        "schema_version": 1,
        "trigger": {
            "action": "gmail.email_received",
            "connection_id": "00000000-0000-4000-8000-000000000001",
            "params": {}
        },
        "body": {
            "steps": [
                {
                    "id": "node_1",
                    "reaction": "gmail.send_email",
                    "connection_id": "00000000-0000-4000-8000-000000000001",
                    "params": {
                        "to": "{{ trigger.from }}",
                        "subject": "Re: {{ trigger.subject }}",
                        "body": "We received your email."
                    }
                }
            ]
        }
    }'
```

Replace the example connection ID with the UUID of the user's connected Gmail account. Validation requires the login flow's encrypted private cookie. Get it by logging in with a verified account; a plain `id` cookie is rejected:

```sh
curl --fail-with-body --silent --show-error \
    --cookie-jar cookies.txt \
    --request POST "$API/user/login" \
    --header 'Content-Type: application/json' \
    --data '{"email": "you@example.com", "password": "your-password"}'
```

Then add `--cookie cookies.txt` to the validation request.

To create and persist it, send a name and a nested definition to `POST /workflows`:

```sh
curl --include --silent --show-error \
    --cookie cookies.txt \
    --request POST "$API/workflows" \
    --header 'Content-Type: application/json' \
    --data-binary '{
        "name": "Reply to incoming email",
        "definition": {
            "schema_version": 1,
            "trigger": {
                "action": "gmail.email_received",
                "connection_id": "00000000-0000-4000-8000-000000000001",
                "params": {}
            },
            "body": {
                "steps": [
                    {
                        "id": "node_1",
                        "reaction": "gmail.send_email",
                        "connection_id": "00000000-0000-4000-8000-000000000001",
                        "params": {
                            "to": "{{ trigger.from }}",
                            "subject": "Re: {{ trigger.subject }}",
                            "body": "We received your email."
                        }
                    }
                ]
            }
        }
    }'
```

Replace the connection ID and `cookies.txt` with the signed-in user's real Gmail connection and private login cookie jar. The owner ID is read from the authenticated cookie, never from the request body. The handler confirms that user exists, validates the definition against only that user's connections and scopes, then inserts the workflow and immutable version 1. Success returns HTTP `201`; malformed or invalid definitions return `422`, and missing/invalid authentication returns `401`. The database foreign key to `users(id)` provides the final ownership integrity check.

## Configuration

The expected variables are listed in the repository's [`.env.example`](../.env.example):

- `SECRET_BYTES`: 64-byte secret expected by the login flow's private cookie key.
- `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET`: Google OAuth web-client credentials.
- `GOOGLE_REDIRECT_URI`: registered callback URL, `/api/v1/oauth/google/callback`; HTTPS is required except for localhost development.
- `CONNECTION_ENCRYPTION_KEY`: base64url without padding for a random 32-byte token-encryption key.
- `SMTP_HOST`, `SMTP_PORT`, `SMTP_USERNAME`, `SMTP_PASSWORD`, `MAIL_FROM`: SMTP relay used for verification emails (STARTTLS; defaults `smtp.gmail.com:587`).
- `PUBLIC_APP_URL`: public base URL used to build verification links (default `http://localhost:8000`).
- PostgreSQL credentials and connection variables: configured by Compose for the database and backend.

The OAuth callback URL must exactly match an authorized redirect URI in Google Cloud Console, and the Gmail API must be enabled for that Google project.

## Current Integration Boundaries

- The workflow runner currently supports polling triggers. Webhook actions need an intake route and subscription lifecycle before they can run.
- Runs use leases and are retried after worker crashes; an external reaction may execute more than once if the process crashes before its outcome is persisted. Connector idempotency is important.
- Database schema changes must be reflected in `db/schema.sql` and will only be applied automatically to newly initialized PostgreSQL data directories. Existing volumes require a deliberate, separately applied SQL update or recreation after backing up data. Keep the corresponding files in `charts/arehaj/files/` in sync.
- Startup reads the standard PostgreSQL environment variables (`PGHOST`, `PGPORT`, `PGUSER`, `PGPASSWORD`, `PGDATABASE`) through `PgConnectOptions`; Compose and the Helm chart set them. `DATABASE_URL` is not read.
- External identity (OIDC) login is not implemented yet; only local accounts exist.

## Development Checks

From the repository root, run:

```sh
cargo test --manifest-path backend/Cargo.toml
cargo clippy --all-targets --manifest-path backend/Cargo.toml -- -D warnings
cargo build --release --manifest-path backend/Cargo.toml
```
