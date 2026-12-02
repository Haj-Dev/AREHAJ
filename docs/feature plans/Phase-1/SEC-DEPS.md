# SEC-DEPS - Dependency scanning

- **Status**: Accepted as consideration
- **Date**: 2026-11-25

## Added Features

- CI that scans project dependencies on every contribution and reports known vulnerabilities.
- Automation that that scans project dependencies and reports known vulnerabilities.

## - Decision

Use of Trivy for dependency scanning, as it is a widely used and actively maintained tool that supports multiple languages and package managers. It provides a comprehensive database of known vulnerabilities and integrates well with CI/CD pipelines.

## Done When

- Dependencies are scanned and vulnerabilities are reported on every contribution.
- The CI pipeline fails on detection of compromised dependencies.
- The team is notified of any detected vulnerabilities by the automation.

## Risks

- Failure to detect dependencies and/or fetch known vulnerabilities leading to use of compromised dependencies.

## References

- [SYS-SEC](SYS-SECRETS.md)


---
