# ADR-0007: Web Application Dependencies and Tooling

- **Status**: Accepted
- **Date**: 2026-12-15
- **Scope**: Browser application's package manifest, runtime dependencies, and development scripts

## Context

The web package was introduced with the initial three-component CI setup. [`web/package.json`](../../web/package.json) declares a private ECMAScript module package, its runtime dependencies, development and test tooling, and the commands used to work with the browser application.

## Decision

Keep the browser application as the private `app` package at version `0.1.0`. Use React and React DOM as runtime dependencies, with Vite and the React Vite plugin for development and production builds. Use TypeScript, ESLint, and Vitest with Testing Library and jsdom for static checks and tests.

The package scripts define the supported commands: `dev`, `build` (`tsc && vite build`), `preview`, `lint`, `typecheck`, and `test`. The manifest's `allowScripts` entry permits the declared `esbuild@0.25.12` install script.

The package manifest and its lockfile are authoritative for dependency ranges and resolved versions.

## Rationale

- React matches the browser frontend decision in [ADR-0002](0002-use-react-with-typescript-for-web-frontend.md).
- Vite supplies the development server and production bundling commands declared for the app.
- Separate typecheck, lint, and test scripts make the package's verification steps directly runnable.
- Testing Library and jsdom support component-level tests in the package's existing test setup.

## Alternatives Considered

| Alternative | Why not |
| ----------- | ------- |
| Add a second UI framework or runtime framework | The current package uses React with Vite and does not declare another application framework. |
| Treat transitive dependencies as direct application choices | The lockfile resolves transitive packages; `package.json` records direct dependencies and scripts. |

## Consequences

### Positive

- Runtime dependencies are kept distinct from development, lint, typecheck, and test tooling.
- Build and verification commands are standardized in the package manifest.

### Costs and Risks

- The package uses semver ranges, so the lockfile and dependency-update process are important for reproducible installs.
- The allowed `esbuild` install script is an explicit install-time permission that should be reviewed when dependency versions change.

## Follow-up Decisions and Validation

Keep package scripts and dependency declarations in `package.json`; use the lockfile to resolve exact versions. Update CI and local workflows if these scripts change.

## References

- [ADR-0002: React with TypeScript web frontend](0002-use-react-with-typescript-for-web-frontend.md)
- [Web package manifest](../../web/package.json)