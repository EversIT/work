#!/usr/bin/env bash
# Installs work without Docker on Linux (Debian, Ubuntu, Fedora/RHEL family) and macOS.
# NixOS has its own module: see nixos/module.nix. Windows Server: install.ps1.
#
#   sudo bash install.sh --url https://work.example.com [--domain work.example.com] [--version 0.4.1]
#   sudo bash install.sh --url ... --bundle ./work-0.4.1-linux-x64.tar.gz     # from a file, no download
#   sudo bash install.sh uninstall [--purge]
#
# Running it again upgrades: the configuration, the database and the uploads stay as they are.
# On macOS run it as your normal user (Homebrew refuses root); it asks for sudo where it needs it.
set -euo pipefail

REPO="${WORK_REPO:-EversIT/work}"
NODE_MAJOR=24
ACTION=install URL="" DOMAIN="" VERSION="" BUNDLE="" PURGE=0

while [ $# -gt 0 ]; do
  case "$1" in
    install | uninstall) ACTION=$1 ;;
    --url) URL=${2:?--url needs a value}; shift ;;
    --domain) DOMAIN=${2:?--domain needs a value}; shift ;;
    --version) VERSION=${2:?--version needs a value}; VERSION=${VERSION#v}; shift ;;
    --bundle) BUNDLE=${2:?--bundle needs a value}; shift ;;
    --purge) PURGE=1 ;;
    -h | --help) sed -n '2,11p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
  shift
done

say() { printf '\033[1m==> %s\033[0m\n' "$*"; }
die() { echo "error: $*" >&2; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }

case "$(uname -s)" in
  Linux) OS=linux ;;
  Darwin) OS=macos ;;
  *) die "unsupported system $(uname -s)" ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) CPU=x64 ;;
  aarch64 | arm64) CPU=arm64 ;;
  *) die "unsupported CPU $(uname -m)" ;;
esac

if [ "$OS" = linux ]; then
  [ "$(id -u)" -eq 0 ] || die "run as root (sudo bash install.sh ...)"
  SUDO=""
  PREFIX=/opt/work CONF=/etc/work DATA=/var/lib/work LOGS=/var/log/work
  RUN_USER=work
else
  [ "$(id -u)" -ne 0 ] || die "on macOS run as your normal user, not root: Homebrew refuses root"
  SUDO=sudo
  PREFIX=/usr/local/work CONF=/usr/local/etc/work DATA=/usr/local/var/work LOGS=/usr/local/var/log/work
  RUN_USER=$(id -un)
fi
ENV_FILE="$CONF/work.env"

# ---------------------------------------------------------------- uninstall
if [ "$ACTION" = uninstall ]; then
  say "Stopping and removing the services"
  if [ "$OS" = linux ]; then
    for s in work-frontend work-backend; do
      systemctl disable --now "$s" 2>/dev/null || true
      rm -f "/etc/systemd/system/$s.service"
    done
    systemctl daemon-reload
  else
    for s in work-frontend work-backend work-postgres; do
      $SUDO launchctl bootout "system/com.eversit.$s" 2>/dev/null || true
      $SUDO rm -f "/Library/LaunchDaemons/com.eversit.$s.plist"
    done
  fi
  $SUDO rm -rf "${PREFIX:?}"
  if [ "$PURGE" -eq 1 ]; then
    say "Deleting configuration, uploads and the database (--purge)"
    if [ "$OS" = linux ] && have psql; then
      (cd /tmp && su postgres -c "psql -qc 'DROP DATABASE IF EXISTS work' -c 'DROP ROLE IF EXISTS work'") || true
    fi
    $SUDO rm -rf "${CONF:?}" "${DATA:?}" "${LOGS:?}"
  else
    echo "Kept $CONF, $DATA and the database. --purge deletes them too."
  fi
  exit 0
fi

[ -n "$URL" ] || die "--url is required: the address people type in the browser, e.g. https://work.example.com"
case "$URL" in http://* | https://*) ;; *) die "--url must start with http:// or https://" ;; esac
URL=${URL%/}
have curl || die "curl is required"
have tar || die "tar is required"
have openssl || die "openssl is required"

sha256() { if have sha256sum; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }
tmp=$(mktemp -d)
trap 'rm -rf "${tmp:?}"' EXIT

# ---------------------------------------------------------------- packages
say "Installing PostgreSQL"
if [ "$OS" = linux ]; then
  if have apt-get; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq postgresql ca-certificates >/dev/null
  elif have dnf; then
    dnf install -y -q postgresql-server postgresql-contrib ca-certificates
    [ -d /var/lib/pgsql/data/base ] || postgresql-setup --initdb
  else
    die "neither apt-get nor dnf found: install PostgreSQL 15+ yourself, create the database and set WORK_DATABASE_URL (see the docs)"
  fi
  systemctl enable --now postgresql >/dev/null 2>&1 || true
else
  have brew || die "Homebrew is required: https://brew.sh"
  brew list postgresql@17 >/dev/null 2>&1 || brew install postgresql@17
  PGBIN="$(brew --prefix postgresql@17)/bin"
fi

# ---------------------------------------------------------------- Node.js (private copy)
# The frontend needs Node.js 24+. A private copy under $PREFIX keeps the system's Node untouched.
node_ok() {
  [ -x "$PREFIX/node/bin/node" ] && [ "$("$PREFIX/node/bin/node" -p 'process.versions.node.split(".")[0]')" -ge "$NODE_MAJOR" ]
}
$SUDO mkdir -p "$PREFIX"
if ! node_ok; then
  say "Installing Node.js $NODE_MAJOR"
  NARCH=$([ "$CPU" = arm64 ] && echo arm64 || echo x64)
  NOS=$([ "$OS" = macos ] && echo darwin || echo linux)
  BASE="https://nodejs.org/dist/latest-v$NODE_MAJOR.x"
  curl -fsSL "$BASE/SHASUMS256.txt" -o "$tmp/SHASUMS256.txt"
  file=$(grep -oE "node-v[0-9.]+-$NOS-$NARCH\.tar\.gz" "$tmp/SHASUMS256.txt" | head -1)
  [ -n "$file" ] || die "no Node.js $NODE_MAJOR build for $NOS-$NARCH"
  curl -fsSL "$BASE/$file" -o "$tmp/$file"
  want=$(grep " $file\$" "$tmp/SHASUMS256.txt" | cut -d' ' -f1)
  [ "$(sha256 "$tmp/$file")" = "$want" ] || die "Node.js download does not match its checksum"
  $SUDO rm -rf "${PREFIX:?}/node"
  $SUDO mkdir -p "$PREFIX/node"
  $SUDO tar -xzf "$tmp/$file" -C "$PREFIX/node" --strip-components=1
fi

# ---------------------------------------------------------------- the bundle
if [ -z "$BUNDLE" ]; then
  if [ -z "$VERSION" ]; then
    say "Looking up the newest release"
    VERSION=$(curl -fsSL "https://api.github.com/repos/$REPO/releases/latest" | sed -n 's/.*"tag_name": *"v\{0,1\}\([^"]*\)".*/\1/p' | head -1)
    [ -n "$VERSION" ] || die "could not find the newest release; pass --version"
  fi
  name="work-$VERSION-$OS-$CPU.tar.gz"
  say "Downloading work $VERSION ($OS/$CPU)"
  curl -fsSL "https://github.com/$REPO/releases/download/v$VERSION/$name" -o "$tmp/$name" || die "no bundle $name in release v$VERSION"
  curl -fsSL "https://github.com/$REPO/releases/download/v$VERSION/$name.sha256" -o "$tmp/$name.sha256"
  [ "$(sha256 "$tmp/$name")" = "$(cut -d' ' -f1 "$tmp/$name.sha256")" ] || die "bundle does not match its checksum"
  BUNDLE="$tmp/$name"
fi
[ -f "$BUNDLE" ] || die "bundle not found: $BUNDLE"
mkdir "$tmp/unpack"
tar -xzf "$BUNDLE" -C "$tmp/unpack" --strip-components=1
VERSION=$(tr -d '\n' <"$tmp/unpack/VERSION")

# ---------------------------------------------------------------- user, folders
if [ "$OS" = linux ]; then
  id work >/dev/null 2>&1 || useradd --system --home-dir "$DATA" --shell /usr/sbin/nologin work
fi
$SUDO mkdir -p "$CONF" "$DATA/uploads" "$DATA/backups" "$LOGS"

say "Stopping the services for the update"
if [ "$OS" = linux ]; then
  systemctl stop work-frontend work-backend 2>/dev/null || true
else
  for s in work-frontend work-backend; do $SUDO launchctl bootout "system/com.eversit.$s" 2>/dev/null || true; done
fi

say "Installing work $VERSION into $PREFIX"
$SUDO rm -rf "${PREFIX:?}/bin" "${PREFIX:?}/frontend"
$SUDO mkdir -p "$PREFIX/bin"
$SUDO cp "$tmp/unpack/bin/work-backend" "$PREFIX/bin/work-backend"
$SUDO cp -R "$tmp/unpack/frontend" "$PREFIX/frontend"
$SUDO cp "$tmp/unpack/env.example" "$CONF/env.example"
$SUDO mkdir -p "$PREFIX/frontend/dist/apps/frontend/cache"
$SUDO chown -R "$RUN_USER" "$DATA" "$LOGS" "$PREFIX/frontend/dist/apps/frontend/cache"
$SUDO chmod -R go-w "$PREFIX"

# ---------------------------------------------------------------- database and configuration
if [ ! -f "$ENV_FILE" ]; then
  say "Creating the database and $ENV_FILE"
  DBPASS=$(openssl rand -hex 24)
  JWT=$(openssl rand -base64 48 | tr -d '\n')
  ENC=$(openssl rand -base64 32 | tr -d '\n')
  if [ "$OS" = linux ]; then
    (cd /tmp && su postgres -c "psql -v ON_ERROR_STOP=1 -qc \"CREATE ROLE work LOGIN PASSWORD '$DBPASS'\" -c 'CREATE DATABASE work OWNER work'")
  else
    PGDATA="$DATA/pgdata"
    if [ ! -d "$PGDATA" ]; then
      "$PGBIN/initdb" -D "$PGDATA" -U postgres --auth-local=trust --auth-host=scram-sha-256 -E UTF8 >/dev/null
      echo "listen_addresses = '127.0.0.1'" >>"$PGDATA/postgresql.conf"
    fi
    cat >"$tmp/work-postgres.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>com.eversit.work-postgres</string>
<key>UserName</key><string>$RUN_USER</string>
<key>ProgramArguments</key><array><string>$PGBIN/postgres</string><string>-D</string><string>$PGDATA</string></array>
<key>RunAtLoad</key><true/><key>KeepAlive</key><true/>
<key>StandardErrorPath</key><string>$LOGS/postgres.log</string>
</dict></plist>
PLIST
    $SUDO install -m 644 -o root -g wheel "$tmp/work-postgres.plist" /Library/LaunchDaemons/com.eversit.work-postgres.plist
    $SUDO launchctl bootstrap system /Library/LaunchDaemons/com.eversit.work-postgres.plist
    for _ in $(seq 30); do "$PGBIN/pg_isready" -q -h 127.0.0.1 && break; sleep 1; done
    "$PGBIN/psql" -h 127.0.0.1 -U postgres -v ON_ERROR_STOP=1 -qc "CREATE ROLE work LOGIN PASSWORD '$DBPASS'" -c 'CREATE DATABASE work OWNER work'
  fi
  cat >"$tmp/work.env" <<ENV
# Written by install.sh. Every setting of env.example (next to this file) works here as well.
# After a change restart the services: systemctl restart work-backend work-frontend
WORK_DATABASE_URL=postgres://work:$DBPASS@127.0.0.1:5432/work
WORK_JWT_SECRET=$JWT
WORK_ENCRYPTION_KEY=$ENC
WORK_FRONTEND_URL=$URL
WORK_BIND_ADDR=127.0.0.1:3001
WORK_UPLOAD_DIR=$DATA/uploads
WORK_BACKUP_DIR=$DATA/backups
WORK_TRUSTED_PROXY_HOPS=1
BACKEND_URL=http://127.0.0.1:3001
PORT=3000
HOSTNAME=127.0.0.1
NODE_ENV=production
NEXT_TELEMETRY_DISABLED=1
ENV
  $SUDO install -m 600 -o "$([ "$OS" = linux ] && echo root || echo "$RUN_USER")" "$tmp/work.env" "$ENV_FILE"
else
  say "Keeping the existing $ENV_FILE"
fi
# The version shown in the app: kept apart from the user's file so an upgrade can change it.
echo "WORK_VERSION=$VERSION" | $SUDO tee "$CONF/version.env" >/dev/null

# ---------------------------------------------------------------- services
say "Setting up the services"
if [ "$OS" = linux ]; then
  PGUNIT=postgresql.service
  cat >/etc/systemd/system/work-backend.service <<UNIT
[Unit]
Description=work backend (API)
After=network-online.target $PGUNIT
Wants=network-online.target
Requires=$PGUNIT

[Service]
User=work
EnvironmentFile=$ENV_FILE
EnvironmentFile=$CONF/version.env
ExecStart=$PREFIX/bin/work-backend
Restart=always
RestartSec=3
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
ReadWritePaths=$DATA

[Install]
WantedBy=multi-user.target
UNIT
  cat >/etc/systemd/system/work-frontend.service <<UNIT
[Unit]
Description=work frontend (web app)
After=work-backend.service
Wants=work-backend.service

[Service]
User=work
WorkingDirectory=$PREFIX/frontend
EnvironmentFile=$ENV_FILE
EnvironmentFile=$CONF/version.env
ExecStart=$PREFIX/node/bin/node apps/frontend/server.js
Restart=always
RestartSec=3
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
ReadWritePaths=$PREFIX/frontend/dist/apps/frontend/cache

[Install]
WantedBy=multi-user.target
UNIT
  systemctl daemon-reload
  systemctl enable work-backend work-frontend >/dev/null 2>&1
  systemctl restart work-backend work-frontend
else
  # launchd has no EnvironmentFile: a small wrapper loads both files.
  for s in backend frontend; do
    if [ "$s" = backend ]; then
      run="exec $PREFIX/bin/work-backend"
      dir="$PREFIX"
    else
      run="exec $PREFIX/node/bin/node apps/frontend/server.js"
      dir="$PREFIX/frontend"
    fi
    cat >"$tmp/run-$s.sh" <<WRAP
#!/bin/sh
set -a; . "$ENV_FILE"; . "$CONF/version.env"; set +a
cd "$dir"
$run
WRAP
    $SUDO install -m 755 "$tmp/run-$s.sh" "$PREFIX/bin/run-$s.sh"
    cat >"$tmp/work-$s.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>com.eversit.work-$s</string>
<key>UserName</key><string>$RUN_USER</string>
<key>ProgramArguments</key><array><string>$PREFIX/bin/run-$s.sh</string></array>
<key>RunAtLoad</key><true/><key>KeepAlive</key><true/>
<key>StandardOutPath</key><string>$LOGS/$s.log</string>
<key>StandardErrorPath</key><string>$LOGS/$s.log</string>
</dict></plist>
PLIST
    $SUDO install -m 644 -o root -g wheel "$tmp/work-$s.plist" "/Library/LaunchDaemons/com.eversit.work-$s.plist"
    $SUDO launchctl bootstrap system "/Library/LaunchDaemons/com.eversit.work-$s.plist"
  done
fi

# ---------------------------------------------------------------- HTTPS (optional)
if [ -n "$DOMAIN" ]; then
  say "Setting up Caddy for https://$DOMAIN"
  if [ "$OS" = linux ]; then
    if have apt-get; then
      apt-get install -y -qq caddy >/dev/null
    elif have dnf; then
      dnf install -y -q caddy || die "could not install Caddy; install it yourself (see the docs)"
    fi
    CADDYFILE=/etc/caddy/Caddyfile
  else
    brew list caddy >/dev/null 2>&1 || brew install caddy
    CADDYFILE="$(brew --prefix)/etc/Caddyfile"
  fi
  # Only overwrite a Caddyfile that is empty or the packaged sample (a few lines of comments).
  if [ -s "$CADDYFILE" ] && [ "$(grep -cvE '^\s*(#|$)' "$CADDYFILE")" -gt 3 ] && ! grep -q "reverse_proxy 127.0.0.1:3000" "$CADDYFILE"; then
    echo "$CADDYFILE already has content; add this block yourself:"
    printf '\n%s {\n    reverse_proxy 127.0.0.1:3000\n}\n\n' "$DOMAIN"
  else
    printf '%s {\n    reverse_proxy 127.0.0.1:3000\n}\n' "$DOMAIN" | $SUDO tee "$CADDYFILE" >/dev/null
    if [ "$OS" = linux ]; then
      systemctl enable caddy >/dev/null 2>&1
      systemctl restart caddy
    else
      $SUDO brew services restart caddy || true
    fi
  fi
fi

say "Waiting for the app"
ok=0
for _ in $(seq 40); do
  if curl -fsS http://127.0.0.1:3000/api/v1/health >/dev/null 2>&1; then ok=1; break; fi
  sleep 2
done
if [ "$ok" = 1 ]; then
  echo "work $VERSION is running. Open $URL and register: the first account becomes the administrator."
else
  echo "The app did not answer yet. Look at the logs:"
  if [ "$OS" = linux ]; then echo "  journalctl -u work-backend -u work-frontend -e"; else echo "  tail $LOGS/backend.log $LOGS/frontend.log"; fi
  exit 1
fi
