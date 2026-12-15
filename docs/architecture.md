# AREHAJ Architecture

This is the entry point to the technical documentation. It describes the whole
system: its parts, how they communicate, and where each topic is documented in
depth. Read it before the component documents it links to.

| Topic                                                                                       | Document                                                                     |
| ------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| Workflow model, data between nodes, validation, failure semantics, hooks, persistence model | [ADR-0005: Workflow engine](ADR/0005-workflow-engine.md)                     |
| Backend modules, request flows, adding a connector                                          | [backend/architecture.md](../backend/architecture.md)                        |
| Technology choices                                                                          | [ADR index](ADR/README.md) and [comparative studies](comparative%20studies/) |
| Selected additional features                                                                | [Feature plans](feature%20plans/Phase-1/)                                    |
| Building and running the stack                                                              | [README.md](../README.md)                                                    |
| Kubernetes deployment                                                                       | [charts/arehaj/README.md](../charts/arehaj/README.md)                        |
| Database backup and restore                                                                 | [backend/db/restore_backup.md](../backend/db/restore_backup.md)              |
| Contribution process                                                                        | [CONTRIBUTING.md](../CONTRIBUTING.md)                                        |

## 1. System overview

```text
   ┌──────────────────────┐          ┌──────────────────────┐
   │  Web client (React)  │          │ Android client       │
   │  builder + dashboard │          │ (Flutter): list,     │
   │  served by nginx     │          │ enable/disable, runs │
   └──────────┬───────────┘          └──────────┬───────────┘
              │ /api/* (same origin,            │ http(s)://<server>/api/v1
              │ proxied by nginx)               │ (address set by the user)
              ▼                                 ▼
   ┌──────────────────────────────────────────────────────────┐
   │ Backend (one Rust binary, axum, port 8080)               │
   │                                                          │
   │  HTTP API ── /api/v1/*, OpenAPI document, Swagger UI     │
   │    user · session · catalogue · connections · workflows  │
   │    OAuth (Google)                                        │
   │                                                          │
   │  Runner (tokio task) ── polls triggers, executes runs    │
   │                                                          │
   │  Registry ── services, actions, reactions (Gmail)        │
   └───────┬──────────────────────────────┬───────────────────┘
           │ SQLx                         │ HTTPS
           ▼                              ▼
   ┌──────────────────┐          ┌─────────────────────────────┐
   │ PostgreSQL       │          │ Third parties: Google OAuth,│
   │ + cron backups   │          │ Gmail API, SMTP relay       │
   └──────────────────┘          └─────────────────────────────┘
```

All business rules live in the backend. The clients only present data and
collect input; they share no code with the server, and the OpenAPI document is
the contract between them.

| Component      | Technology                        | Source                            | Role                                                                                                                                   |
| -------------- | --------------------------------- | --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| Web client     | React 19, TypeScript, Vite, nginx | [`web/`](../web/)                 | Registration, login, workflow builder, dashboard, run history.                                                                         |
| Android client | Flutter                           | [`mobile/`](../mobile/)           | Login, list workflows, enable and disable them, show their runs. It cannot build workflows (out of scope by the subject).              |
| Backend        | Rust, axum, SQLx, utoipa          | [`backend/src/`](../backend/src/) | HTTP API, authentication, delegated access, catalogue, validation, workflow execution.                                                 |
| Database       | PostgreSQL                        | [`backend/db/`](../backend/db/)   | Users, connections, workflows and their versions, trigger state, runs. Backups and log cleanup run in the same container through cron. |

## 2. Backend

The backend is a single Cargo package that builds one binary. On startup,
[`main.rs`](../backend/src/main.rs):

1. connects to PostgreSQL (retrying while it starts);
2. loads the cookie key, the Google OAuth settings and the token-encryption key;
3. registers the connectors in a `Registry`;
4. starts the runner as a background task;
5. serves the HTTP API on port `8080`.

The registry is built once and shared: `/catalogue`, save-time validation and
execution all read from it, so the catalogue the clients see is exactly what
the server can validate and run.

Its internal layers, from the most pure to the most coupled:

| Layer               | Modules                                                                                       | Depends on IO?                                                  |
| ------------------- | --------------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| Workflow domain     | `workflow::{definition, template, validation, engine}`                                        | No database access; the engine calls connectors through traits. |
| Connector contracts | `workflow::catalogue` (descriptors, `PollingAction`, `WebhookAction`, `Reaction`, `Registry`) | No.                                                             |
| Connectors          | `connectors::gmail`                                                                           | Provider HTTP APIs only; never the database.                    |
| Persistence         | `store`                                                                                       | PostgreSQL.                                                     |
| Delivery            | `api`, `user`, `oauth`, `openapi` (HTTP), `runner` (background)                               | Database and network.                                           |

See [backend/architecture.md](../backend/architecture.md) for each file's
responsibilities.

### 2.1 HTTP API

Every application route is served under `/api/v1`. The only exception is
`GET /version`, which returns the release tag at the root.

| Area             | Routes                                                                                                                        |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| Accounts         | `POST /user/register`, `GET /user/verify`, `POST /user/login`, `POST /user/logout`, `DELETE /user/delete_me`, `GET /session`  |
| Delegated access | `GET /oauth/google/start`, `GET /oauth/google/callback`, `GET /connections`                                                   |
| Catalogue        | `GET /catalogue`                                                                                                              |
| Workflows        | `POST /workflows/validate`, `GET`/`POST /workflows`, `GET`/`PUT`/`PATCH`/`DELETE /workflows/{id}`, `GET /workflows/{id}/runs` |
| Contract         | `GET /openapi.json`, `GET /docs` (Swagger UI)                                                                                 |

Routes are registered through `utoipa_axum::OpenApiRouter` with
`routes!(handler)`, so a route cannot be served without appearing in the
document. Route tests call `openapi::assert_documented` to check that each
tested status and media type is documented; a mismatch fails CI.

### 2.2 Runner

The subject's "hooks" are implemented by [`runner.rs`](../backend/src/runner.rs).
It runs inside the API process, as a tokio task, and loops:

1. Lease one due trigger (`trigger_state`, `FOR UPDATE SKIP LOCKED`), poll its
   action, insert one `trigger_events` row per new event key and one queued
   `runs` row per inserted event, then advance the cursor.
2. Lease one queued run, execute it with the engine, and persist its
   `run_steps` and final status.

Leases expire after 10 minutes, so a run claimed by a crashed process is picked
up again. Event keys are unique per workflow, so an event seen twice never
starts a second run. Transient connector failures are retried up to 3 times per
step. A failing poll is retried with exponential backoff, at most every 5
minutes; a revoked authorization pauses the trigger instead. The reasoning behind these rules is in ADR-0005 §7 and §8.4.

## 3. Identity and access

Two separate mechanisms exist, as the subject requires: one says **who the user
is**, the other says **what AREHAJ may do on the user's behalf**.

### 3.1 Local accounts (implemented)

- `POST /user/register` stores the email and an **Argon2** hash of the
  password, generates a random 255-character verification token and emails a
  link to `PUBLIC_APP_URL/api/v1/user/verify` through SMTP. If the email cannot
  be sent, the transaction rolls back and nothing is stored. Registering again
  with an unverified email and the same password sends a new link.
- `GET /user/verify` marks the account as verified when the token matches.
- `POST /user/login` refuses unverified accounts and wrong passwords with the
  same `401` message, so it does not reveal which emails exist. On success it
  sets the `id` cookie.
- The `id` cookie is a **private cookie** (encrypted and authenticated with the
  64-byte `SECRET_BYTES` key), `HttpOnly` and `SameSite=Strict`. It holds the
  user ID; every protected handler reads the user from it, never from the
  request body. It is not yet marked `Secure`.
- The web client sends the cookie automatically (same origin through nginx).
  The Android client stores the `Set-Cookie` value in memory and replays it.

### 3.2 External identity provider (OIDC)

Not implemented yet. The subject requires it, and ADR-0005 defers it to this
design. The link between an external identity and a local `users` row will be
documented here when it is built.

### 3.3 Delegated access to services (implemented for Google)

A **connection** is one user's authorization for one external account on one
service (`connections` table).

1. The signed-in user opens `GET /api/v1/oauth/google/start`. The server stores
   a hashed one-time `state` and an encrypted PKCE verifier in `oauth_states`.
2. Google redirects to `/api/v1/oauth/google/callback`. The server consumes the
   state, exchanges the code, checks the granted Gmail scopes and reads the
   account's address.
3. Access and refresh tokens are encrypted with **ChaCha20-Poly1305**
   (`CONNECTION_ENCRYPTION_KEY`) and upserted in `connections`.

Only the runner decrypts tokens, and refreshes them when they expire. Connector
code receives credentials through `ExecCtx` and never reads the database. A
revoked authorization marks the connection `needs_reauth` and pauses the
trigger that hit it.

## 4. Service discovery

`GET /api/v1/catalogue` returns:

```json
{
  "catalogue_version": "2026-12-07.1",
  "services": [
    /* ServiceDescriptor[] */
  ]
}
```

Each service lists its authentication kind, its actions (triggers) and its
reactions. Each node declares its parameters (type, required, template
support, enum options, localized label) and its outputs (type, guaranteed or
not). The builder renders forms from these descriptors, and save-time
validation checks definitions against the same descriptors, so clients never
hard-code the catalogue.

Versioning works at two levels:

- each action and reaction descriptor carries a `version`, bumped when its
  parameters or outputs change incompatibly (stored definitions do not record
  it yet, so an incompatible change must keep old definitions valid);
- `catalogue_version` identifies the response schema as a whole.

The descriptor types are defined in
[`workflow/catalogue.rs`](../backend/src/workflow/catalogue.rs) and explained in
ADR-0005 §3 and §9.4.

## 5. Workflows and persistence

ADR-0005 is the reference. In short:

- A workflow is a trigger followed by a **sequence** of nodes; a condition node
  splits into two branches that never merge. The group allows nested
  conditions (ADR-0005 §2.1), bounded by validation limits (50 nodes, depth 8).
- Nodes reference earlier outputs with `{{ node_id.key }}`. References are
  checked at save time; substitution only replaces data.
- The definition is stored as JSONB in **immutable** `workflow_versions`;
  everything the server queries (ownership, trigger state, runs, steps) is
  relational.
- Each run records which version it executed, and each step records its
  input, output, attempt and error.

| Table                            | Purpose                                                                      |
| -------------------------------- | ---------------------------------------------------------------------------- |
| `users`                          | Local accounts.                                                              |
| `connections`                    | Encrypted delegated credentials, one per user, service and external account. |
| `oauth_states`                   | One-time OAuth state and PKCE verifier.                                      |
| `workflows`, `workflow_versions` | Workflow identity and owner; immutable definitions.                          |
| `trigger_state`                  | Cursor, schedule and lease of each enabled trigger.                          |
| `trigger_events`                 | Seen event keys, for deduplication.                                          |
| `runs`, `run_steps`              | Execution history.                                                           |

The schema is [`backend/db/schema.sql`](../backend/db/schema.sql), with a copy in
[`charts/arehaj/files/schema.sql`](../charts/arehaj/files/schema.sql). It is
applied only when a database is first initialized; there are no migrations yet.

## 6. Clients

### 6.1 Web

[`web/app/`](../web/app/) is a single-page application without a routing or
state library:

- `Router.tsx` maps the URL to a page (`/login`, `/register`, `/dashboard`,
  `/edit`, `/edit/{id}`, `/history/{id}`) and calls `GET /session` before
  showing a protected page.
- `lib/api.ts` wraps `fetch` to `/api/v1`, with the cookie included, and
  converts error responses to `ApiError`.
- `edit/` is the workflow builder; it builds its forms from `/catalogue` and
  `/connections`, and shows the validation errors the server returns (`422`)
  when a workflow is saved.

In production nginx serves the build and proxies `/api/` to the backend, so the
browser sees a single origin. In development, Vite proxies `/api` the same way.

### 6.2 Android

[`mobile/lib/`](../mobile/lib/) has a login screen, a registration screen and a
dashboard. `api_client.dart` is a singleton that holds the server address and
the session cookie. The default address is `http://10.0.2.2:8080` on the
Android emulator, can be set at build time with `--dart-define=API_URL=...`, and
can be changed by the user on the login screen.

## 7. Deployment and delivery

| Target     | How                                                                                                                                                                         | Details                                    |
| ---------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ |
| Local      | Docker Compose ([`compose.yaml`](../compose.yaml)): `db`, `backend` (`:8080`), `web` (`:8000`), and an `android` profile that writes `out/app-release.apk`                  | [README.md](../README.md)                  |
| Kubernetes | Helm chart [`charts/arehaj/`](../charts/arehaj/): API and web deployments, a PostgreSQL StatefulSet, ingress. A `worker` deployment is prepared for ENG-ASYNC but disabled. | [Chart README](../charts/arehaj/README.md) |

- **CI** (Woodpecker, [`.woodpecker/`](../.woodpecker/)) runs on every
  contribution: backend clippy, tests and build; web lint, type check, tests and
  build; mobile analyze and tests; Trivy secret and dependency scanning.
- **Release** (GitHub Actions,
  [`.github/workflows/release.yaml`](../.github/workflows/release.yaml))
  publishes the backend and web images to `ghcr.io/haj-dev/arehaj` and builds
  the APK. Each artifact embeds the release tag, exposed by `GET /version` and
  in both clients.

## 8. Differences from ADR-0005

ADR-0005 was written before implementation. Where the code differs, this table
records the current state.

| ADR-0005                                                                                                  | Implemented                                                                       | Why / next step                                                                                                                       |
| --------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| §8.2: Cargo workspace with `domain`, `catalogue`, `connectors`, `store`, `engine`, `api`, `server` crates | One package; the same boundaries are modules (§2 above)                           | Fewer moving parts while the team is small. The domain modules still do no database IO. Splitting into crates remains possible.       |
| §8.1: three roles (`api`, `scheduler`, `executor`) chosen with `ROLES`                                    | One `runner` task does both scheduling and execution, always started with the API | Simpler for Compose. Running several replicas is already safe thanks to leases and `SKIP LOCKED`; role selection waits for ENG-ASYNC. |
| Webhook actions                                                                                           | Trait defined, no intake route                                                    | Only polling triggers (Gmail) exist so far.                                                                                           |
| Local + OIDC authentication                                                                               | Local only                                                                        | See §3.2.                                                                                                                             |
| Migrations in `store`                                                                                     | `schema.sql` applied on first initialization                                      | Existing volumes need manual SQL updates.                                                                                             |
