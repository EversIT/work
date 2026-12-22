# Install with Docker

From an empty server to your first sign-in in about ten minutes: four steps, all of them commands to copy.

::: info What you need

- A Linux server (amd64 or arm64) with **Docker Engine 24+** and the **Compose plugin** ([install Docker](https://docs.docker.com/engine/install/))
- **2 GB of RAM** and a few GB of disk
- For anything beyond a trial: a **DNS name** pointing at the server (e.g. `work.example.com`), so it gets an https certificate

:::

::: tip No Docker?
work also runs directly on Debian, Ubuntu, NixOS, macOS and Windows Server: [Install without Docker](/install-native).
:::

::: tip Running Kubernetes?
There is a Helm chart for several replicas, with notes on high availability and operation: [Run on Kubernetes](/kubernetes).
:::

work runs as three containers that Docker Compose starts together:

| Container  | Image                   | Role                                                                                        |
| ---------- | ----------------------- | ------------------------------------------------------------------------------------------- |
| `frontend` | `eversit/work-frontend` | The web app. The only container published to the host; it proxies `/api/v1` to the backend. |
| `backend`  | `eversit/work-backend`  | The API. Internal network only; runs its database migrations at startup.                    |
| `db`       | `postgres:17`           | PostgreSQL, internal only.                                                                  |

## Step 1: Get the compose file

On the server:

```sh
mkdir work && cd work
curl -fsSLO https://raw.githubusercontent.com/EversIT/work/main/packages/deploy/docker-compose.yml
```

## Step 2: Create `.env`

There are deliberately no default secrets: the backend and Compose refuse to start without them. Fill in your
address below, then press **Copy as command** and paste it into the server's terminal, in the `work` folder.

<ClientOnly>
  <EnvGenerator />
</ClientOnly>

::: details Rather write it by hand?

Start from the example file and generate the secrets with `openssl`:

```sh
curl -fsSL https://raw.githubusercontent.com/EversIT/work/main/packages/deploy/.env.example -o .env
chmod 600 .env
openssl rand -hex 24        # POSTGRES_PASSWORD (hex keeps the database URL free of special characters)
openssl rand -base64 48     # WORK_JWT_SECRET (at least 32 bytes)
openssl rand -base64 32     # WORK_ENCRYPTION_KEY (optional: two-factor authentication, Slack, encrypted files)
```

The minimum:

```ini
WORK_BACKEND_IMAGE=eversit/work-backend:<version>
WORK_FRONTEND_IMAGE=eversit/work-frontend:<version>

POSTGRES_USER=work
POSTGRES_DB=work
POSTGRES_PASSWORD=<generated>

WORK_JWT_SECRET=<generated>
WORK_FRONTEND_URL=https://work.example.com
```

:::

::: warning WORK_FRONTEND_URL must be exact
It is the address people type in the browser, including `https://`. It is used for links in e-mails, cookies
and passkeys, and passkeys only work on a hostname that does not change.
:::

Keep `.env` out of version control. Every other variable is in the [configuration reference](/CONFIGURATION).

## Step 3: Start

```sh
docker compose up -d
docker compose ps          # all services should be "healthy" or "running"
```

The first start pulls the images and takes a minute. `docker compose logs -f backend` shows what the backend is
doing. The app now listens on `127.0.0.1:3000`, reachable only from the server itself: step 4 puts https in
front of it.

::: tip Just trying it out?
Skip step 4: set `WORK_FRONTEND_URL=http://<server-ip>:3000` and `WORK_PUBLISH_ADDR=0.0.0.0` in `.env`, run
`docker compose up -d` again and open that address. Passkeys need https, so they will not work this way.
:::

## Step 4: HTTPS with a reverse proxy

Terminate TLS in front of the frontend container. [Caddy](https://caddyserver.com) fetches and renews the
certificate on its own; with nginx you bring the certificate (for example from certbot).

::: code-group

```caddy [Caddy: /etc/caddy/Caddyfile]
work.example.com {
    reverse_proxy 127.0.0.1:3000
}
```

```nginx [nginx: /etc/nginx/conf.d/work.conf]
server {
    listen 443 ssl;
    http2 on;
    server_name work.example.com;

    ssl_certificate     /etc/letsencrypt/live/work.example.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/work.example.com/privkey.pem;

    client_max_body_size 50m;

    location / {
        proxy_pass http://127.0.0.1:3000;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        # Overwrite, never append: the backend trusts this header for rate limiting.
        proxy_set_header X-Forwarded-For $remote_addr;
        proxy_set_header X-Forwarded-Proto $scheme;
    }

    # Live updates are server-sent events: they must not wait in a buffer.
    location /api/v1/ {
        proxy_pass http://127.0.0.1:3000;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $remote_addr;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_buffering off;
        proxy_read_timeout 1h;
    }
}

server {
    listen 80;
    server_name work.example.com;
    return 301 https://$host$request_uri;
}
```

:::

::: tip Forwarded addresses
Compose sets `WORK_TRUSTED_PROXY_HOPS=1` for the backend, because its only client is the frontend container,
which passes the client address on. Make sure your proxy **overwrites** `X-Forwarded-For` instead of passing
on what the client sent, or rate limiting and lock-out can be evaded. If another proxy that appends to the
header sits in front of yours (a CDN, a load balancer), set `WORK_TRUSTED_PROXY_HOPS=2` in `.env`.
:::

## Done: sign in

Open your address and register. **The first account becomes the instance administrator** and gets the
admin panel (name, accent colour, favicon, users, audit log), so create it yourself right away.

Then decide who may sign up: `WORK_REGISTRATION_ENABLED=false` closes self-registration and you invite people
instead. To make someone else an administrator:

```sh
docker compose exec backend app make-admin someone@example.com
```

**Next:** switch on the daily backup in **Administration → Backups** ([Upgrade and backup](/operate)), and invite
your team ([People and access](/access)).

## Optional settings

Add these to `.env` and apply them with `docker compose up -d`.

### E-mail

Needed for password reset, invitations, notifications and e-mail confirmation:

```ini
WORK_SMTP_HOST=smtp.example.com
WORK_SMTP_PORT=587
WORK_SMTP_USER=<user>
WORK_SMTP_PASS=<password>
WORK_SMTP_FROM=work <noreply@example.com>   # required as soon as WORK_SMTP_HOST is set
WORK_SMTP_TLS=starttls                      # starttls | tls | none
```

Once SMTP is set, new accounts must confirm their address by default (`WORK_REQUIRE_EMAIL_VERIFICATION`). To test
mail without a real server run Compose with `--profile dev`: it adds Mailpit with a web UI on `127.0.0.1:8025`
(`WORK_SMTP_HOST=mailpit`, port `1025`, TLS `none`).

### File storage

Attachments go to the `uploads` volume by default. For S3 (or a compatible service such as MinIO) or Azure Blob
Storage set `WORK_STORAGE=s3` or `azure` and the matching `WORK_S3_*` / `WORK_AZURE_*` variables. The bucket must
be private and must already exist: files are only ever served through the API, after a permission check.

### Single sign-on

Google, GitHub, Microsoft, Slack, any OpenID Connect provider and SAML 2.0. Register this redirect URI at the
provider and set its client id and secret in `.env`:

```
https://work.example.com/api/v1/auth/sso/<google|github|microsoft|slack>/callback
```

Microsoft needs a pinned tenant (`WORK_SSO_MICROSOFT_TENANT`); `common`, `organizations` and `consumers` are
refused. For SAML, mount the identity provider's metadata into the backend container and point
`WORK_SAML_IDP_METADATA_FILE` at it; the assertion must be signed. Accounts are never merged by e-mail address: an
SSO sign-in creates its own account or signs in to the one that was linked from the account settings.

## Images and versions

Both images are public on Docker Hub: [`eversit/work-backend`](https://hub.docker.com/r/eversit/work-backend) and
[`eversit/work-frontend`](https://hub.docker.com/r/eversit/work-frontend). Every release publishes these tags:

| Tag      | Meaning                                                                                 |
| -------- | --------------------------------------------------------------------------------------- |
| `1.4.2`  | Exactly this release. **Use this in production**, so an upgrade is a deliberate change. |
| `1.4`    | The newest patch release of 1.4.                                                        |
| `1`      | The newest release of major version 1.                                                  |
| `latest` | The newest release. Fine for trying it out.                                             |

Always run backend and frontend at the **same** version. What changed is in the
[release notes](https://github.com/EversIT/work/releases).

::: tip Nightly images
Besides the release tags there is a `nightly` tag (and `nightly-<yyyymmdd>` for a given night), built every
night from the current `main`. It is for trying what comes next, not for production: it is not a release,
so the instance does not offer updates and `latest` always stays the newest release.
:::

## Troubleshooting

| Symptom                                                         | Cause and fix                                                                                                            |
| --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `set POSTGRES_PASSWORD` (or similar) when running Compose       | A required value in `.env` is empty. Compose refuses to start rather than use a default.                                 |
| Backend restarts, log says `configuration error: … is required` | Exactly that variable is missing. `WORK_SMTP_FROM` is required as soon as `WORK_SMTP_HOST` is set.                       |
| Sign-in works but the session is lost, or passkeys fail         | `WORK_FRONTEND_URL` does not match the address in the browser (scheme, host or port).                                    |
| Everybody is rate limited at once                               | The proxy does not forward the real client address, so all requests count as one source.                                 |
| Live updates and notifications arrive late                      | The reverse proxy buffers responses. Disable buffering for `/api/v1/`.                                                   |
| Webhooks to an internal address are refused                     | By design: outgoing webhooks may only reach public https hosts. `WORK_WEBHOOK_ALLOW_PRIVATE` / `_ALLOW_HTTP` relax this. |

Health check for monitoring: `GET /api/v1/health`.
