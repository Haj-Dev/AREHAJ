# SYS-RELEASE - Release automation

- **Status**: Accepted as planned
- **Date**: 2026-11-25

> "I want to know exactly which version is running, and get yesterday's back in minutes when today's breaks."

## Added Features

- Every integration into the main branch builds the server and web client images once, tags them with the commit they come from, and publishes them to a registry.
- Pushing a version tag produces an automated release that references the published images, carries the installable Android application, and lists a changelog generated from the history since the previous release.
- Deployment runs the published images and never builds on the target.
- The running product reports a version that can be matched to a release and its commit.
- A deployment whose post-deployment check fails is stopped and the previous release is restored without human action.
- A single documented command or action redeploys any earlier release.
- A live status badge in `README.md` shows the state of the main branch and leads to its latest run.

## Release Decision

Use GitHub Actions for image builds and releases, and a deployment that consumes published images.

- Build backend and web images once per main-branch integration, tag them with the commit SHA, and push them to the container registry.
- Use the existing [release workflow](../../../.github/workflows/release.yaml) as the base; extend it to publish the server and web images and to attach the APK to a versioned release.
- Generate the release changelog from the commit history since the previous release.
- Make the deployment consume image tags rather than a local build, and record the deployed tag in the running product.
- Run a small post-deployment smoke test against the running product; it is independent of SYS-HEALTH.
- On a failed post-deployment check, redeploy the previous release automatically.
- Keep one rollback command or workflow input that accepts an earlier release tag.
- Point the status badge at the main-branch workflow.

Building on the deployment target is rejected for this project because it makes the running artifact differ from the tested image and makes rollback depend on rebuilding old source.

## Done When

- Every integration into the main branch builds the server and web client images once, tags them with the commit they come from, and publishes them to a registry, and the evaluator pulls one by its tag.
- Pushing a version tag produces a release by automation, referencing its published images, carrying the installable Android application, and listing a changelog generated from the history since the previous release.
- The deployment runs the published images and never builds on its target, and the evaluator matches the version reported by the running product to a release and its commit.
- A deployment whose post-deployment check fails is stopped and the previous release is put back without human action, shown in the automation history or provoked live with a deliberately broken release.
- A single documented command or action redeploys any earlier release, and the evaluator does it.
- A live status badge in `README.md` shows the state of the main branch and leads to its latest run.

## Risks

- Failure to roll back, or a rollback that restores a release with an incompatible database schema.
- Images published without the commit tag, making the running version untraceable.
- Building on the deployment target and shipping an artifact that was never tested.
- A post-deployment check that passes while the product is broken.
- Release automation that publishes the wrong changelog or the wrong APK.
- Registry credentials or release tokens exposed in logs.

## References

- [Feature catalogue](../../../features.txt)
- [ADR-0001: Rust backend](../../ADR/0001-use-rust-for-backend.md)
- [ADR-0002: React with TypeScript web frontend](../../ADR/0002-use-react-with-typescript-for-web-frontend.md)
- [ADR-0003: Flutter Android application](../../ADR/0003-use-flutter-for-android.md)
- [SYS-HEALTH](SYS-HEALTH.md)
- [SYS-K8S](SYS-K8S.md)
- [SYS-SECRETS](SYS-SECRETS.md)
