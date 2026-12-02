# SYS-SECRETS - Secrets management

- **Status**: Accepted as planned
- **Date**: 2026-11-25

## Added Features

- CI that scans project for exposed secrets on every contribution and reports them.

## - Decision

Use of Trivy for secrets scanning, as it is a widely used and actively maintained tool that supports multiple languages and package managers. It provides a comprehensive database of known secrets and integrates well with CI/CD pipelines.

## Done When

- Secrets are scanned and reported on every contribution.

## Risks

- Failure to detect secrets and/or fetch known secrets leading to exposure of sensitive information.

## References

- [SEC-DEPS](SEC-DEPS.md)

---
