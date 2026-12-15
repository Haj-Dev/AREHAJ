# ADR-0006: Backend Dependency Stack

- **Status**: Accepted
- **Date**: 2026-12-15
- **Scope**: Direct Rust dependencies and package configuration for the backend

## Context

The backend package was introduced with the initial project structure. Its `Cargo.toml` declares the Rust edition, package identity, and direct dependencies used to build the HTTP API, access PostgreSQL, communicate with providers, and handle authentication-related data.

This ADR records the roles of the dependencies declared in the manifest. `Cargo.toml` and `Cargo.lock` remain authoritative for dependency constraints and resolved versions.

## Decision

Keep the backend as the `backend` Rust package, version `0.1.0`, using edition 2021. Use the dependency groups currently declared in [`backend/Cargo.toml`](../../backend/Cargo.toml):

| Responsibility | Declared crates |
| -------------- | --------------- |
| HTTP service and async runtime | `axum`, `axum-extra`, `tokio` |
| PostgreSQL access | `sqlx` |
| Serialization and API documentation | `serde`, `serde_json`, `utoipa`, `utoipa-axum` |
| Outbound HTTP and email | `reqwest`, `lettre` |
| Password and token cryptography | `argon2`, `base64`, `chacha20poly1305`, `rand`, `sha2` |
| Shared types and error handling | `anyhow`, `async-trait`, `chrono`, `uuid` |

## Rationale

- The dependencies cover the backend's declared server, database, API-schema, provider-integration, and cryptographic responsibilities.
- SQLx provides the PostgreSQL driver and runtime integration declared by the package.
- Axum and Tokio provide the HTTP and asynchronous execution stack used by the service.

This record describes the selected dependencies; it does not claim that alternatives were benchmarked or that the stack meets production performance or security objectives without validation.

## Alternatives Considered

| Alternative | Why not |
| ----------- | ------- |
| Replace the HTTP stack, database driver, or cryptographic crates | No replacement is selected by the current manifest; any change should be justified against the backend's requirements and recorded when it changes the architecture. |
| Record resolved transitive versions here | The lockfile already records those versions and is the appropriate source for reproducible resolution. |

## Consequences

### Positive

- Direct dependencies and their enabled features are explicit in the package manifest.
- The lockfile can preserve a reproducible resolved dependency graph for builds.

### Costs and Risks

- The backend inherits maintenance, update, and security-review obligations for its direct and transitive dependencies.
- Declared cryptographic libraries do not by themselves guarantee correct key management or secure application behavior.
- Dependency changes can affect binary size, build time, runtime behavior, and API compatibility.

## Follow-up Decisions and Validation

Keep dependency versions and feature flags in `Cargo.toml`; review the lockfile and relevant tests when changing them. Evaluate significant framework, database-driver, or cryptography replacements separately rather than treating this ADR as evidence of a completed comparative evaluation.

## References

- [ADR-0001: Use Rust for the backend](0001-use-rust-for-backend.md)
- [Backend architecture](../../backend/architecture.md)