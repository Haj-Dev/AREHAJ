# SYS-K8S - Container orchestration

- **Status**: Accepted as planned
- **Date**: 2026-11-25

> "Run the product on an orchestrated cluster and survive the loss of one application instance."

## Added Features

- A Helm chart that deploys the whole product: API, worker, web, and the database used by local deployments.
- The bundled database is optional: it can be disabled so the API connects to an external or managed PostgreSQL service instead.
- The same chart deploys to a local cluster and a managed cluster through different values files.
- The API can run with multiple replicas; the worker is a separate deployment that can be scaled independently.
- Non-sensitive configuration is supplied through chart values and ConfigMaps.
- Sensitive configuration is supplied through Kubernetes Secrets.
- Services expose the API and web components, with one entry point for the web client.
- Deployments use readiness and liveness probes.
- Resource requests and limits are set for each container.
- The chart carries its own minimal probe and secret wiring; it does not depend on SYS-HEALTH or SYS-SECRETS.

## Chart Decision

Use a **Helm chart** to package the Kubernetes manifests.

- One chart renders the whole product; local and managed clusters differ through values rather than separate manifest sets.
- Values cover replica counts, image tags, resource limits, ingress, and database settings.
- A single switch, `database.enabled`, decides whether the chart deploys PostgreSQL. When it is false, the chart renders no database objects and the API is wired to `externalDatabase` settings or an existing credentials Secret.
- The chart renders plain Kubernetes YAML, so the cluster receives the same objects as a manual manifest deployment.
- Helm is chosen over separate plain-YAML sets because those would duplicate or hand-edit manifests for each environment.
- The chart lives under `charts/arehaj/` and is versioned with the application.

## Deliverables

- A chart under `charts/arehaj/` with `Chart.yaml`, `values.yaml`, `values-local.yaml`, `values-managed.yaml`, and `templates/`.
- Templates for Deployments, Services, ConfigMaps, Secrets, probes, and the ingress or entry point.
- Values that toggle the bundled database and select an external PostgreSQL service, including its host, port, database, user, TLS mode, and an existing credentials Secret.
- A worker deployment template that stays disabled until ENG-ASYNC provides a worker image.
- A short README with install, upgrade, rollback, and uninstall commands.
- No application code changes are required to deploy.
- The feature does not provision a cluster or a managed Kubernetes service.

## Done When

- The Kubernetes manifests for the whole product are versioned in a dedicated directory, covering deployments, services, the entry point, configuration, and secrets.
- `helm install` deploys the product to a local cluster using the local values file.
- The evaluator reaches the web client through its entry point.
- The evaluator installs once with the bundled database and once with `database.enabled=false` pointing at a separate PostgreSQL service.
- The server runs with multiple replicas and keeps answering when the evaluator deletes one.
- Configuration and secrets come from cluster objects, not from images or container files.
- The evaluator diagnoses a deliberately broken component with the cluster command line.
- Pods become ready, serve traffic, and recover after a pod restart.
- The same chart deploys to a managed cluster using the managed values file.

## Risks

- Secrets committed to Git or exposed in values files, rendered manifests, or logs.
- Chart values drift from the application's actual configuration.
- Local-only assumptions such as storage class, ingress, or image registry break on a managed cluster.
- Missing or excessive resource limits cause eviction or wasted capacity.
- Misconfigured probes cause restart loops.
- An external database is unreachable, unencrypted, or rejects the cluster network while the bundled database worked locally.
- Database credentials diverge from the external service across upgrades when the values, Secret, or generated password are changed independently.
- Helm release state drifts from the cluster; upgrades need review.
- A required component left at one replica makes pod deletion a visible outage.

## References

- [Feature catalogue](../../../features.txt)
- [ADR-0004: PostgreSQL database](../../ADR/0004-use-postgresql-for-database.md)
- [ENG-ASYNC](ENG-ASYNC.md)
- [SYS-HEALTH](SYS-HEALTH.md)
- [SYS-RELEASE](SYS-RELEASE.md)
- [SYS-SECRETS](SYS-SECRETS.md)
