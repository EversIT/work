# Run on Kubernetes

work ships a Helm chart for running it on Kubernetes with several replicas. This page covers installing it,
what is and is not highly available, and how to run it afterwards: upgrades, backups, scaling and what to watch.

The chart lives in the repository at `packages/deploy/helm/work`. Clone the repository (or download a release
archive) and install from that folder. It is not published to a chart repository yet.

::: tip Just trying it out?
[Install with Docker](/install) is the shortest way. Use Kubernetes when you already run it, or when work has to
survive the loss of a node or a zone.
:::

## What you get

```text
                     ┌───────────────┐
 browser ──https──▶  │    Ingress    │
                     └───────┬───────┘
                             │  /
                     ┌───────▼───────┐   2+ pods, stateless
                     │   frontend    │   serves the pages and passes /api/v1 on
                     └───────┬───────┘
                             │  /api/v1  (inside the cluster only)
                     ┌───────▼───────┐   2+ pods, stateless
                     │    backend    │   the API, realtime, scheduler, migrations
                     └───┬───────┬───┘
                         │       │
              ┌──────────▼──┐  ┌─▼────────────────────┐
              │ PostgreSQL  │  │ files: S3 / Azure    │
              │ (yours)     │  │ (or a shared volume) │
              └─────────────┘  └──────────────────────┘
```

- **Only the frontend is reachable from outside.** It passes every `/api/v1` call on to the backend, which has no
  ingress of its own. With `networkPolicy.enabled` the backend also refuses calls from any other pod.
- **Frontend and backend hold no state.** Everything is in the database and in file storage, so any pod can be
  stopped at any time.
- **Several backend pods work together.** Live updates (notifications, editing a card or a page together) are
  passed between the pods through PostgreSQL (`LISTEN/NOTIFY`). The scheduler (date triggers, scheduled backups,
  mail about secrets that run out) takes a lock in the database, so it runs on one pod at a time. Database
  migrations take a lock too, so pods that start together do not collide.

## Before you start

You need:

| What                                                       | Why                                                                                                        |
| ---------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| Kubernetes 1.27 or newer, Helm 3 or 4                      | The chart uses `policy/v1` and `autoscaling/v2`.                                                           |
| An ingress controller and a name for work                  | The address people open, for example `https://work.example.com`, with a certificate.                       |
| **PostgreSQL 15 or newer, that you make highly available** | work keeps everything there. See [the database](#the-database).                                            |
| **Object storage (S3 or Azure) for files**                 | Several pods cannot share a disk that only one node mounts. See [files](#files).                           |
| A way to keep secrets                                      | The chart reads passwords and keys from a `Secret`. Use Sealed Secrets, External Secrets, SOPS or similar. |

## Install

**1. Make the secrets.** Make them yourself and keep them in your secret store; the chart only reads them.

```sh
kubectl create namespace work

kubectl --namespace work create secret generic work-secrets \
  --from-literal=jwt-secret="$(openssl rand -base64 48)" \
  --from-literal=encryption-key="$(openssl rand -base64 32)" \
  --from-literal=backup-key="$(openssl rand -base64 32)" \
  --from-literal=database-url='postgres://work:<password>@<host>:5432/work?sslmode=require'
```

| Key                                                         | Needed  | What it is                                                                                                                                                          |
| ----------------------------------------------------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `jwt-secret`                                                | yes     | Signs sign-in tokens. Changing it signs everybody out.                                                                                                              |
| `database-url`                                              | yes     | Where the database is. Use `sslmode=require` (or `verify-full`) unless the network is trusted.                                                                      |
| `encryption-key`                                            | advised | Encrypts stored two-factor secrets, secrets of apps and integrations, and (with it set) uploaded files. **If you lose it, what it encrypted cannot be read again.** |
| `backup-key`                                                | advised | Encrypts backups. Without the key an encrypted backup cannot be restored. Keep it somewhere other than the backups.                                                 |
| `smtp-password`, `s3-secret-access-key`, `azure-access-key` | if used | Passwords of mail and storage. With IAM roles or workload identity you need no storage key.                                                                         |

**2. Write your values.** A starting point for a highly available instance (save it as `my-values.yaml`):

```yaml
image:
  tag: 1.0.0 # the release to run: pin it, so an upgrade is a decision

externalUrl: https://work.example.com

secrets:
  existingSecret: work-secrets

ingress:
  enabled: true
  className: nginx
  host: work.example.com
  annotations:
    cert-manager.io/cluster-issuer: letsencrypt
    nginx.ingress.kubernetes.io/proxy-body-size: 25m # at least the largest upload
    nginx.ingress.kubernetes.io/proxy-read-timeout: '3600' # live updates are long requests
    nginx.ingress.kubernetes.io/proxy-buffering: 'off' # and must not be held back

config:
  storage:
    type: s3
    s3:
      bucket: work-files
      region: eu-central-1
  smtp:
    host: smtp.example.com
    from: work@example.com

backend:
  replicaCount: 3
frontend:
  replicaCount: 2

serviceAccount:
  annotations:
    eks.amazonaws.com/role-arn: arn:aws:iam::<account>:role/work # S3 access without keys
```

**3. Install.**

```sh
helm install work ./packages/deploy/helm/work --namespace work -f my-values.yaml
kubectl --namespace work rollout status deployment/work-backend
helm test work --namespace work
```

The first person who signs up becomes the administrator. Register straight away, or set
`config.registrationEnabled=false` and make an administrator from the command line:

```sh
kubectl --namespace work exec deploy/work-backend -- /usr/local/bin/app make-admin you@example.com
```

::: details Try it out on a laptop (not highly available)
For a quick look the chart can bring its own single PostgreSQL pod. Do not use this for anything you care about.

```sh
helm install work ./packages/deploy/helm/work --namespace work --create-namespace \
  --set image.tag=1.0.0 \
  --set externalUrl=http://localhost:3000 \
  --set postgresql.enabled=true \
  --set secrets.values.postgresPassword="$(openssl rand -hex 16)" \
  --set secrets.values.jwtSecret="$(openssl rand -base64 48)" \
  --set backend.replicaCount=1 --set frontend.replicaCount=1 \
  --set config.rateLimitBackend=memory

kubectl --namespace work port-forward service/work-frontend 3000:3000
```

:::

## High availability

What the chart does for you, and what you must provide.

| Failure                        | What happens                                                                                                                                                                                                                                            |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A frontend or backend pod dies | The Service stops sending requests to it at once (readiness) and the Deployment starts another. The others carry on.                                                                                                                                    |
| A node is lost or drained      | Pods are spread over nodes and zones (`spreadPods`), and a PodDisruptionBudget keeps a drain from taking the last pod of a part.                                                                                                                        |
| A rollout of a new version     | `maxUnavailable: 0`: a new pod must be ready before an old one goes. Stopped pods finish their running requests (see below).                                                                                                                            |
| **The database fails over**    | The backend pods lose their connections and make new ones. A live update sent in the few seconds in between is not delivered; the content itself is safe in the database. **Your database must be highly available**: the chart cannot do that for you. |
| **The object store is down**   | Files cannot be loaded or saved. Everything else works.                                                                                                                                                                                                 |
| A whole zone is lost           | With pods in more than one zone, the others carry on. Your database and object store have to be in more than one zone too.                                                                                                                              |

### What the chart does for you

- **At least two replicas** of frontend and backend, spread over nodes and zones when the cluster has them.
- **Readiness is the database.** `GET /api/v1/ready` answers 200 only while the database answers, so a pod that
  lost it is taken out of service and not restarted for it. `GET /api/v1/health` only says the process is alive and is
  used for liveness. The first start of a version runs the migrations: the startup probe gives the pod up to ten minutes.
- **Stopping is orderly.** A stopping pod leaves the Service first (a short `preStop` pause), then gets `SIGTERM`
  and finishes the requests that are running, up to `terminationGracePeriodSeconds`.
- **The limits of sign-in are shared.** `config.rateLimitBackend: postgres` keeps the lock-out and rate-limit
  counters in the database, so every replica counts the same attempts. The chart **refuses** more than one backend
  replica with `memory`.
- **Hardened pods.** Not root, read-only root file system, no capabilities, `RuntimeDefault` seccomp, no
  Kubernetes API token mounted. With `networkPolicy.enabled` the backend only accepts the frontend and the
  database only the backend.

### What you must provide

#### The database

- **PostgreSQL 15 or newer** with replication and automatic failover: a managed service (RDS, Cloud SQL, Azure
  Database) with a standby, or an operator such as CloudNativePG, Zalando or Crunchy.
- **Connect directly or through a pooler in _session_ mode.** The backend listens for notifications to pass live
  updates between pods. A pooler in _transaction_ mode (the PgBouncer default) breaks that.
- **`max_connections`:** every backend pod holds up to 10 connections plus one for listening. For 6 pods that is 66,
  plus some for yourself and for `make-admin` pods. Size the database for the largest number of pods, not for today's.
- Use a **read-write service name** that follows the primary, not a pod address.
- **Back it up as well** (see [Backups](#backups)). Replication is not a backup.

`postgresql.enabled` exists to try work out. It is one pod with one volume: no failover, no backup.

#### Files

work stores attachments, images and wiki files in object storage or on a disk.

- **Several backend pods: use S3 or Azure** (`config.storage.type`). The bucket must be private and exist already;
  files are only served through the API, after a permission check. Give the pods access with an IAM role or
  workload identity (`serviceAccount.annotations`) rather than keys.
- **`local`** stores files in a volume. With more than one backend pod the volume must be `ReadWriteMany`
  (`persistence.uploads.accessModes`); the chart refuses a volume that only one node can mount.
- Without `persistence.uploads.enabled` files are lost with the pod.

#### The address and the proxies

- `externalUrl` is the address in the browser, without a path. SSO redirects, links in mails and cookies depend on it.
  Register `<externalUrl>/api/v1/auth/sso/<provider>/callback` at an SSO provider.
- `config.trustedProxyHops` says how many proxies sit between a browser and the backend, so lock-outs and rate limits
  see the browser's address and not the proxy's. With an ingress controller in front of the frontend it is **2**
  (the default). If you also have a load balancer that adds its own entry, raise it; if the ingress passes no
  forwarded address, lower it. Check it: sign in and look at the address that is recorded for your session. It must
  be yours, not an address inside the cluster.

## Configuration

The chart has the settings that most instances need under `config`; anything else in
[Configuration](/CONFIGURATION) goes into `backend.extraEnv`. Keep secrets out of values: refer to them.

```yaml
backend:
  extraEnv:
    - name: WORK_SSO_GOOGLE_CLIENT_ID
      value: <client id>
    - name: WORK_SSO_GOOGLE_CLIENT_SECRET
      valueFrom:
        secretKeyRef: { name: work-sso, key: google-secret }
```

| Value                                           | Default    | Meaning                                                                                |
| ----------------------------------------------- | ---------- | -------------------------------------------------------------------------------------- |
| `image.tag`                                     | (required) | The release to run, for both parts. `image.backend.digest` pins one exact build.       |
| `externalUrl`                                   | (required) | Where people open work.                                                                |
| `backend.replicaCount`, `frontend.replicaCount` | `2`        | Replicas. With `autoscaling.enabled` they are scaled on CPU instead.                   |
| `config.rateLimitBackend`                       | `postgres` | `memory` only with a single backend replica.                                           |
| `config.trustedProxyHops`                       | `2`        | Proxies in front of the backend.                                                       |
| `config.registrationEnabled`                    | `true`     | Whether anyone can sign up.                                                            |
| `config.storage.type`                           | `local`    | `local`, `s3` or `azure`.                                                              |
| `spreadPods`                                    | `true`     | Spread replicas over nodes and zones (best effort: a pod is never kept from starting). |
| `podDisruptionBudget.maxUnavailable`            | `1`        | How many pods of a part a drain may take at once.                                      |
| `networkPolicy.enabled`                         | `false`    | Only the frontend may call the backend. Needs a CNI that enforces policies.            |
| `persistence.backups.enabled`                   | `false`    | A volume for backups on the server's disk. Better: a backup target in S3 or Azure.     |

All values are documented in `packages/deploy/helm/work/values.yaml`, and the chart checks them against a schema,
so a typo is an error and not a silent default.

## Running it

### Upgrade

1. Read the [release notes](https://github.com/EversIT/work/releases) of every version you skip.
2. **Back up** the database ([Backups](#backups)). Migrations only move forward; going back means restoring.
3. Change `image.tag` and apply, for both parts together:

   ```sh
   helm upgrade work ./packages/deploy/helm/work --namespace work -f my-values.yaml
   kubectl --namespace work rollout status deployment/work-backend
   ```

The first new backend pod runs the migrations while the old pods keep serving. A migration that the previous version
cannot work with would be named in the release notes; for such a release, scale the backend down to one pod
(`--set backend.replicaCount=1`) before you upgrade. If the chart changed, `helm upgrade` shows it in the diff you
review (`helm diff upgrade`, if you use that plugin).

Run the same version of frontend and backend. The account menu shows the version of each.

### Backups

There are **three** things to keep, and a backup of only one is not enough:

1. **The database.** Use your database's own backup with point-in-time recovery (the operator or the managed
   service). This is the backup that matters most.
2. **work's backups** (Administration → Backups): a daily archive of the data, written to a target you set up. **Use an
   S3 or Azure target**: a backup on the disk of a pod is lost with it. Archives are encrypted when `backup-key` is set.
3. **The files** in your bucket (versioning, replication) and **the keys**: `jwt-secret`, `encryption-key` and
   `backup-key`. Without `encryption-key` what it encrypted cannot be read after a restore.

**Test a restore** on another cluster before you need it. Restoring from the command line works inside a backend pod
(`kubectl exec deploy/work-backend -- /usr/local/bin/app restore <file> --yes`) with a file that is inside the pod;
restoring from a target in Administration → Backups needs no file transfer.

### Scale

Scale the backend with `backend.replicaCount` or `backend.autoscaling` (CPU). Every backend pod needs up to 11
database connections: raise `max_connections` before you raise the number of pods. The frontend carries every
`/api/v1` call through its proxy and scales with the traffic of the whole instance. Start with the defaults and look
at the CPU and memory of the pods under real use; the values in the chart are a starting point, not a measurement.

### Watch

- `kubectl get pods` shows restarts. A backend pod that restarts at start-up usually says why in `kubectl logs`: a
  database it cannot reach, a secret that is missing or a migration that fails.
- **Administration → Overview** shows the versions of both parts and the system state.
- Point your monitoring at `GET /api/v1/health` (alive) and `GET /api/v1/ready` (can reach the database). Neither
  tells anything about the instance, and neither needs a sign-in.
- The audit log (Administration) records what administrators do and what work does on its own, such as mailing
  the administrators about a secret that runs out.

### Uninstall

`helm uninstall work` removes the pods and Services. The volume claims for files and backups are **kept**
(`helm.sh/resource-policy: keep`), as is the database.

## Troubleshooting

| Symptom                                          | Look at                                                                                                                                      |
| ------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `helm install` stops with a message              | It says what to set: the chart refuses what cannot work (no tag, no `externalUrl`, `memory` with replicas, a one-node volume with replicas). |
| The backend is never ready                       | `kubectl logs deploy/work-backend`. `/api/v1/ready` is 503 while the database cannot be reached.                                             |
| Backend: `migrations failed`                     | The database user must be allowed to create tables and the `citext` extension (on a managed database, allow that extension).                 |
| Sign-in loops or lock-outs hit everybody at once | `config.trustedProxyHops` is too low: the backend sees one address for everyone.                                                             |
| SSO sends people to the wrong address            | `externalUrl` must be the address people use, with `https://`.                                                                               |
| Live updates arrive late, or only after a reload | The ingress buffers or times out long requests: see the annotations above. Also the database connection (a pooler in transaction mode).      |
| Uploads fail with 413                            | `nginx.ingress.kubernetes.io/proxy-body-size` (or your controller's setting) and `config.maxUploadBytes`.                                    |
| A pod is `Pending`                               | Not enough room, or a `ReadWriteOnce` volume on another node. Use object storage.                                                            |
