# AREHAJ Helm chart

Deploys the AREHAJ product to Kubernetes: the Rust API, the web client, an
optional worker, and an optional bundled PostgreSQL database.

## Layout

| Component   | Rendered resources                                            |
| ----------- | ------------------------------------------------------------- |
| API         | Deployment, Service named `backend`, ConfigMap, Secret wiring |
| Worker      | Deployment (disabled until a worker image exists)             |
| Web         | Deployment, Service                                           |
| Database    | StatefulSet, Service, init ConfigMap, credentials Secret      |
| Entry point | Ingress (optional) or the web Service                         |

The chart's probes use TCP sockets and `pg_isready`, so they do not depend on
the `SYS-HEALTH` endpoint.

## Prerequisites

- Kubernetes 1.25 or newer.
- Helm 3.
- An ingress controller only when `ingress.enabled` is true.
- A default StorageClass when the bundled database uses persistence.

## Install on a local cluster

Build the images locally and make them available to the cluster. For kind:

```sh
docker build -t arehaj/backend:local backend
docker build -t arehaj/web:local web
kind load docker-image arehaj/backend:local arehaj/web:local

helm install arehaj charts/arehaj -f charts/arehaj/values-local.yaml
```

For k3d, use `k3d image import arehaj/backend:local arehaj/web:local`.
For minikube, use `minikube image load arehaj/backend:local` and
`minikube image load arehaj/web:local`.

If the cluster has no default StorageClass (some kind setups), install one or
disable persistence with `--set database.persistence.enabled=false`.

The local values expose the web client with a NodePort Service:

```sh
kubectl get svc arehaj-web
```

Then open `http://<node-address>:<node-port>/`. Alternatively, port-forward:

```sh
kubectl port-forward svc/arehaj-web 8000:80
```

The evaluator can delete one API pod and still reach the API because
`api.replicaCount` defaults to 2.

## Use an external database

Disable the bundled database and point the API at another PostgreSQL service:

```sh
kubectl create secret generic arehaj-db-credentials \
  --from-literal=password='...'

helm install arehaj charts/arehaj \
  --set database.enabled=false \
  --set externalDatabase.host=db.example.com \
  --set externalDatabase.port=5432 \
  --set externalDatabase.name=arehaj \
  --set externalDatabase.user=arehaj \
  --set externalDatabase.existingSecret=arehaj-db-credentials \
  --set externalDatabase.sslMode=require
```

`externalDatabase.password` may be set instead, but a Secret is preferred so the
password does not end up in the release values. When the bundled database is
enabled and no password or existing Secret is supplied, the chart generates a
random password and preserves it across upgrades.

Changing `database.password` after the database has initialized does not change
the password stored inside PostgreSQL; update the database user as well. The
generated password lives in a Secret, so deleting the release while keeping the
PersistentVolumeClaim also deletes the password. Set `database.password` or
`database.existingSecret` before reinstalling against retained data.

Do not commit rendered manifests: with the bundled database, `helm template`
output contains the generated password.

`values-managed.yaml` shows a managed-cluster configuration with the bundled
database disabled and Ingress enabled.

## Upgrade, rollback, and uninstall

```sh
helm upgrade arehaj charts/arehaj -f charts/arehaj/values-local.yaml
helm history arehaj
helm rollback arehaj 1
helm uninstall arehaj
```

PostgreSQL data lives in a PersistentVolumeClaim. `helm uninstall` does not
delete a StatefulSet's claims; remove them explicitly if the data is no longer
needed.

## Image tags

`api.image.tag`, `web.image.tag`, and `worker.image.tag` fall back to
`Chart.appVersion` when empty. Managed deployments should pin a published
release tag:

```sh
helm upgrade arehaj charts/arehaj -f charts/arehaj/values-managed.yaml \
  --set api.image.tag=20261130 --set web.image.tag=20261130
```

## Values worth knowing

| Value                             | Default     | Purpose                                                          |
| --------------------------------- | ----------- | ---------------------------------------------------------------- |
| `database.enabled`                | `true`      | Deploy the bundled PostgreSQL StatefulSet                        |
| `externalDatabase.host`           | `""`        | External database hostname when the bundled one is disabled      |
| `externalDatabase.existingSecret` | `""`        | Secret containing the external database password                 |
| `externalDatabase.sslMode`        | `""`        | Optional libpq `sslmode`, for example `require`                  |
| `api.replicaCount`                | `2`         | API replicas                                                     |
| `worker.enabled`                  | `false`     | Enable the worker Deployment once its image exists               |
| `ingress.enabled`                 | `false`     | Render the Ingress                                               |
| `web.service.type`                | `ClusterIP` | Use `NodePort` for a local cluster without an ingress controller |
