# work Helm chart

Runs [work](https://github.com/EversIT/work) on Kubernetes with several replicas of the backend and the frontend.

**How to install it, what is highly available and how to run it afterwards:
[Run on Kubernetes](../../../../apps/docs/src/kubernetes.md)** (the same page is part of the documentation site).

```sh
helm install work ./packages/deploy/helm/work --namespace work --create-namespace \
  -f my-values.yaml          # at least image.tag, externalUrl and a Secret (secrets.existingSecret)
helm test work --namespace work
```

- `values.yaml` documents every value; `values.schema.json` checks them, so a typo is an error.
- The chart refuses what cannot work, with a message that says what to set: no image tag, no `externalUrl`, no
  secrets, several backend replicas with an in-memory rate limit, several replicas with files in a volume that one
  node mounts.
- No secret has a default. Give them with `secrets.existingSecret` (a Secret you make) or, for a quick start, with
  `secrets.values.*` from a values file that is not in git.
- `ci/` holds the values CI renders the chart with (`.github/workflows/helm.yml`).

Needs a work release that has `GET /api/v1/ready` and answers `SIGTERM` by finishing its requests. With an older image
set `backend.readinessProbe.path` to `/api/v1/health`; a rollout then cuts running requests.
