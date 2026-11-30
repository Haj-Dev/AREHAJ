# SYS-HEALTH - Health checks

- **Status**: Accepted as planned
- **Date**: 2026-11-25

> "Tell me which dependency is failing."

## Added Features

- A machine-readable HTTP endpoint, for example `GET /health`, returning JSON.
- One status entry per dependency: at least the database, the third-party authentication providers, and the worker that runs the hooks.
- Each entry reports a status and a short, non-sensitive reason.
- A required dependency failure turns the overall answer into a failing status while optional failures remain visible.
- Every check has a deadline so the endpoint answers within one second even when a dependency is unreachable.
- The response exposes no secret, connection string, credential, stack trace, or internal host detail.

## Health Endpoint Decision

Expose a single JSON health endpoint with per-dependency checks and a shared one-second deadline.

- Use a documented shape, for example `{"status":"ok|degraded|fail","checks":[{"name":"database","required":true,"status":"ok","latency_ms":3}]}`.
- Return a failing status when a required dependency fails; report `degraded` when only optional checks fail.
- Run checks concurrently under the one-second budget; a timed-out check reports `fail` or `unknown` without holding the request open.
- Keep reasons stable and safe, for example `database: connection refused`, never a DSN, password, or stack trace.
- Give the worker its own heartbeat or queue check rather than inferring it from an HTTP request.
- Keep the endpoint cheap enough to call from Kubernetes readiness/liveness probes and external monitors.

A single opaque "OK" endpoint is rejected for this project because it cannot identify the failing dependency, which is the feature's purpose.

## Done When

- A machine-readable HTTP health endpoint reports each dependency separately: at least the database, the third-party authentication providers, and whatever runs the hooks.
- A required dependency failure turns the answer into a failing status.
- The evaluator stops the database container and sees it identified.
- Checks are bounded, so the endpoint answers within one second even when a dependency is unreachable.
- No secret, connection string, or stack trace is exposed.

## Risks

- Exposure of secrets, connection strings, or stack traces through error messages.
- A health check that is too expensive or blocks on a slow dependency.
- Readiness and liveness probes disagreeing and causing restart loops.
- Reporting a dependency as healthy when it is reachable but not usable.
- Coupling the endpoint to implementation details that change during deployment.

## References

- [Feature catalogue](../../../features.txt)
- [ADR-0004: PostgreSQL database](../../ADR/0004-use-postgresql-for-database.md)
- [ENG-ASYNC](ENG-ASYNC.md)
- [SYS-K8S](SYS-K8S.md)
- [SYS-RELEASE](SYS-RELEASE.md)
