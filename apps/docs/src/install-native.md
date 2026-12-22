# Install without Docker

The same work, installed straight onto the operating system: PostgreSQL, the backend and the frontend run as
normal services, started at boot and restarted when they stop. One script per system, from an empty machine to
your first sign-in in about ten minutes.

| System                                    | How                                                                       |
| ----------------------------------------- | ------------------------------------------------------------------------- |
| Debian, Ubuntu, Fedora, RHEL, Rocky, Alma | [`install.sh`](#linux-debian-ubuntu-fedora-and-rhel): systemd             |
| NixOS                                     | [A NixOS module](#nixos): declarative                                     |
| macOS (Apple silicon and Intel)           | [`install.sh`](#macos): launchd, PostgreSQL from Homebrew                 |
| Windows Server 2019+, Windows 10/11       | [`install.ps1`](#windows-server): scheduled tasks under their own account |

::: info What you need

- amd64 or arm64 (Windows: amd64), **2 GB of RAM** and a few GB of disk
- Internet access during the installation (PostgreSQL, Node.js and the release come from there)
- For anything beyond a trial: a **DNS name** pointing at the machine, so it gets an https certificate

:::

::: tip Docker is still the easier way
If you can run Docker, [Install with Docker](/install) has fewer moving parts and the same upgrade path for
every system. Choose this page when Docker is not allowed or not available.
:::

## What gets installed

| Part       | What                                                                                                  |
| ---------- | ----------------------------------------------------------------------------------------------------- |
| PostgreSQL | From the system's package manager (Homebrew, winget or Chocolatey on macOS and Windows). Version 15+. |
| Node.js 24 | A private copy next to work (checksum verified). Your system's Node.js stays as it is.                |
| work       | The release bundle from GitHub: the backend binary and the built frontend. Checksum verified.         |
| Caddy      | Only with `--domain`: the reverse proxy that fetches and renews the https certificate.                |

The installer generates the database password, the JWT secret and the encryption key and writes them to a
configuration file only administrators can read. Nothing listens on the network except the proxy: the frontend
binds `127.0.0.1:3000`, the backend `127.0.0.1:3001`.

Get the scripts from the repository (they are small, read them before you run them):

```sh
curl -fsSLO https://raw.githubusercontent.com/EversIT/work/main/packages/deploy/native/install.sh
```

## Linux: Debian, Ubuntu, Fedora and RHEL

As root, with the address people will type in the browser:

```sh
sudo bash install.sh --url https://work.example.com --domain work.example.com
```

`--domain` also sets up [Caddy](https://caddyserver.com) for https. Leave it out to put your own proxy in front
(the [nginx and Caddy examples](/install#step-4-https-with-a-reverse-proxy) apply unchanged), or to try it out
over plain http with `--url http://<server-ip>:3000` (the frontend then needs `HOSTNAME=0.0.0.0` in the
configuration file, and passkeys will not work).

| Path                 | Contents                                    |
| -------------------- | ------------------------------------------- |
| `/opt/work`          | The program (replaced on every upgrade)     |
| `/etc/work/work.env` | Configuration and secrets (kept on upgrade) |
| `/var/lib/work`      | Uploads and local backups                   |

```sh
systemctl status work-backend work-frontend
journalctl -u work-backend -u work-frontend -f        # logs
sudo systemctl restart work-backend work-frontend     # after editing /etc/work/work.env
```

## NixOS

NixOS does not run generic Linux binaries as they are, so there is a module that patches the release bundle
into the Nix store and declares the services, PostgreSQL and Caddy. Copy
[`module.nix`](https://github.com/EversIT/work/blob/main/packages/deploy/native/nixos/module.nix) next to your
configuration and import it:

```nix
{
  imports = [ ./work.nix ];

  services.work = {
    enable = true;
    frontendUrl = "https://work.example.com";
    domain = "work.example.com";                  # Caddy and the certificate
    bundle = { version = "0.4.1"; hash = "sha256-…"; };
    environmentFile = "/var/lib/work/secrets.env"; # outside the Nix store
    settings.WORK_REGISTRATION_ENABLED = "false";  # any other WORK_* setting
  };
}
```

The secrets file is a plain `KEY=value` list, `chmod 600`, owned by root:

```ini
WORK_JWT_SECRET=<openssl rand -base64 48>
WORK_ENCRYPTION_KEY=<openssl rand -base64 32>
```

Get the `hash` of the bundle for your architecture (`x64` or `arm64`) with:

```sh
nix-prefetch-url --type sha256 https://github.com/EversIT/work/releases/download/v0.4.1/work-0.4.1-linux-x64.tar.gz \
  | xargs nix hash to-sri --type sha256
```

Then `sudo nixos-rebuild switch`. The database needs no password: the backend talks to PostgreSQL over the local
socket as the system user `work`. To upgrade, change `version` and `hash`.

## macOS

Run the script as your **normal user**, not root: Homebrew refuses root, and the script asks for `sudo` where it
needs it. [Homebrew](https://brew.sh) must be installed.

```sh
bash install.sh --url https://work.example.com --domain work.example.com
```

PostgreSQL 17, the backend and the frontend become launchd daemons that start at boot, before anybody logs in,
and run as your user. Files: `/usr/local/work` (program), `/usr/local/etc/work/work.env` (configuration),
`/usr/local/var/work` (database, uploads), `/usr/local/var/log/work` (logs).

```sh
tail -f /usr/local/var/log/work/backend.log /usr/local/var/log/work/frontend.log
sudo launchctl kickstart -k system/com.eversit.work-backend     # restart after editing work.env
sudo launchctl kickstart -k system/com.eversit.work-frontend
```

::: warning A Mac is a fine place to try work, not the best place to host it
It has to stay awake (System Settings → Energy) and does not start after a power cut until someone has
logged in on newer macOS versions with FileVault. Use Linux for a server others depend on.
:::

## Windows Server

In an elevated PowerShell (Run as administrator):

```powershell
Invoke-WebRequest https://raw.githubusercontent.com/EversIT/work/main/packages/deploy/native/install.ps1 -OutFile install.ps1
.\install.ps1 -Url https://work.example.com -Domain work.example.com
```

The script installs PostgreSQL 17 with `winget` or, if that is missing (Windows Server before 2025), Chocolatey. If
you have neither, or already run a PostgreSQL server, create a database and a user yourself and pass
`-DatabaseUrl postgres://user:password@host:5432/work`; the user must be able to create the `citext` extension
(any database owner can).

work runs as the scheduled tasks `work-backend` and `work-frontend` (and `work-caddy` with `-Domain`), started at
boot under the local account `work-svc`, which has no rights beyond its own folders. The tasks restart a
program that stops. Windows Firewall opens ports 80 and 443 only, and only with `-Domain`.

| Path                           | Contents                                |
| ------------------------------ | --------------------------------------- |
| `C:\Program Files\work`        | The program (replaced on every upgrade) |
| `C:\ProgramData\work\work.env` | Configuration and secrets (kept)        |
| `C:\ProgramData\work\data`     | Uploads, backups and logs (`data\logs`) |

```powershell
Get-ScheduledTask work-* | Get-ScheduledTaskInfo
Stop-ScheduledTask work-frontend; Stop-ScheduledTask work-backend    # after editing work.env:
Start-ScheduledTask work-backend; Start-ScheduledTask work-frontend  # stop, then start
```

## Done: sign in

Open your address and register. **The first account becomes the instance administrator**, so create it yourself
right away. Then continue as in the Docker guide: [who may sign up](/install#done-sign-in), the
[configuration reference](/CONFIGURATION) (every `WORK_*` variable goes into the configuration file named above) and
the daily backup in **Administration → Backups**.

To make someone else an administrator, run the backend binary with the configuration loaded, for example on Linux:

```sh
sudo systemd-run --pty --collect -p User=work -p EnvironmentFile=/etc/work/work.env /opt/work/bin/work-backend make-admin someone@example.com
```

## Upgrade

Run the installer again. It stops the services, replaces the program and starts it again; the configuration, the
database and the uploads stay. The database migrations run when the backend starts.

```sh
sudo bash install.sh --url https://work.example.com            # newest release
sudo bash install.sh --url https://work.example.com --version 0.4.2
```

Back up first (**Administration → Backups**, plus a `pg_dump` of the `work` database if you want a copy outside
the app). To go back, install the older version with `--version`; migrations are not reverted, so restore the
backup taken before the upgrade if the newer version changed the database.

## Installing from a file

Servers without internet access: download `work-<version>-<system>-<cpu>.tar.gz` from the
[releases](https://github.com/EversIT/work/releases) on another machine, copy it over and pass it with
`--bundle` (`-Bundle` on Windows). PostgreSQL and Node.js must then be installed by other means: the script
still tries to download Node.js, so put a Node.js 24 into `/opt/work/node` beforehand.

## Remove

```sh
sudo bash install.sh uninstall            # removes the program and the services, keeps data
sudo bash install.sh uninstall --purge    # also deletes the configuration, uploads and the database
```

On Windows: `.\install.ps1 -Uninstall` (and `-Purge`, which leaves the database to drop in PostgreSQL).

## Troubleshooting

| Symptom                                                         | Cause and fix                                                                                             |
| --------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| `no bundle work-… in release`                                   | That release has no bundle for your system yet. Pick another `--version` or check the release's assets.   |
| Backend restarts, log says `configuration error: … is required` | The setting named in the message is missing from the configuration file.                                  |
| Sign-in works but the session is lost, or passkeys fail         | `WORK_FRONTEND_URL` does not match the address in the browser (scheme, host or port).                     |
| `GLIBC_… not found` on an old Linux                             | The bundle needs a glibc of 2.35 or newer (Debian 12, Ubuntu 22.04, RHEL 9). On older systems use Docker. |
| Everything else                                                 | The [troubleshooting table of the Docker guide](/install#troubleshooting) applies here as well.           |
