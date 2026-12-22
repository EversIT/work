# NixOS module for work, without Docker. PostgreSQL, the backend and the frontend run as systemd services.
#
#   # configuration.nix
#   imports = [ /path/to/module.nix ];
#   services.work = {
#     enable = true;
#     frontendUrl = "https://work.example.com";
#     domain = "work.example.com";                 # optional: Caddy gets the certificate
#     bundle = { version = "0.4.1"; hash = "sha256-..."; };
#     environmentFile = "/var/lib/work/secrets.env";  # not in the Nix store, see below
#   };
#
# The environment file holds the secrets, one KEY=value per line:
#   WORK_JWT_SECRET=...       openssl rand -base64 48
#   WORK_ENCRYPTION_KEY=...   openssl rand -base64 32   (optional: two-factor authentication, Slack)
#   chmod 600, owned by root. The database needs no password: the backend uses the local socket as user `work`.
#
# The hash of a release bundle:  nix-prefetch-url --type sha256 <url> | xargs nix hash to-sri --type sha256
# (the url is https://github.com/EversIT/work/releases/download/v<version>/work-<version>-linux-<x64|arm64>.tar.gz)
{ config, lib, pkgs, ... }:

let
  cfg = config.services.work;
  arch = if pkgs.stdenv.hostPlatform.isAarch64 then "arm64" else "x64";

  # The release bundle was built against a normal glibc Linux; autoPatchelf points it at the Nix store.
  bundlePackage = pkgs.stdenv.mkDerivation {
    pname = "work";
    version = cfg.bundle.version;
    src = pkgs.fetchurl {
      url = "https://github.com/EversIT/work/releases/download/v${cfg.bundle.version}/work-${cfg.bundle.version}-linux-${arch}.tar.gz";
      hash = cfg.bundle.hash;
    };
    nativeBuildInputs = [ pkgs.autoPatchelfHook ];
    buildInputs = [ pkgs.stdenv.cc.cc.lib pkgs.zlib pkgs.openssl ];
    # sharp (image resizing) brings its own libvips; the musl variants in the bundle are not used.
    autoPatchelfIgnoreMissingDeps = true;
    dontBuild = true;
    installPhase = ''
      mkdir -p $out
      cp -r bin frontend VERSION env.example $out/
    '';
  };
in
{
  options.services.work = {
    enable = lib.mkEnableOption "work, the issue tracker and wiki";

    package = lib.mkOption {
      type = lib.types.package;
      default = bundlePackage;
      defaultText = "the release bundle selected by `bundle`";
      description = "A package with bin/work-backend and frontend/apps/frontend/server.js.";
    };

    bundle = {
      version = lib.mkOption { type = lib.types.str; example = "0.4.1"; description = "Release to install."; };
      hash = lib.mkOption { type = lib.types.str; example = "sha256-AAAA..."; description = "SRI hash of the release bundle for this system."; };
    };

    frontendUrl = lib.mkOption {
      type = lib.types.str;
      example = "https://work.example.com";
      description = "The address people type in the browser, including the scheme (WORK_FRONTEND_URL).";
    };

    domain = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      description = "If set, Caddy serves this domain over https and proxies to the frontend.";
    };

    environmentFile = lib.mkOption {
      type = lib.types.path;
      description = "File with WORK_JWT_SECRET and further secrets (see the top of this module). Read by systemd as root.";
    };

    settings = lib.mkOption {
      type = lib.types.attrsOf lib.types.str;
      default = { };
      example = { WORK_REGISTRATION_ENABLED = "false"; WORK_SMTP_HOST = "smtp.example.com"; };
      description = "More WORK_* variables, see the configuration reference. Secrets belong into environmentFile.";
    };

    nodePackage = lib.mkOption {
      type = lib.types.package;
      default = pkgs.nodejs_24;
      defaultText = "pkgs.nodejs_24";
      description = "Node.js that runs the frontend (24 or newer).";
    };

    dataDir = lib.mkOption { type = lib.types.path; default = "/var/lib/work"; description = "Uploads and backups."; };
  };

  config = lib.mkIf cfg.enable {
    users.users.work = { isSystemUser = true; group = "work"; home = cfg.dataDir; };
    users.groups.work = { };

    # citext (the only extension work needs) is a trusted extension: the database owner may create it.
    services.postgresql = {
      enable = true;
      ensureDatabases = [ "work" ];
      ensureUsers = [{ name = "work"; ensureDBOwnership = true; }];
    };

    systemd.tmpfiles.rules = [
      "d ${cfg.dataDir} 0750 work work -"
      "d ${cfg.dataDir}/uploads 0750 work work -"
      "d ${cfg.dataDir}/backups 0750 work work -"
    ];

    systemd.services.work-backend = {
      description = "work backend (API)";
      wantedBy = [ "multi-user.target" ];
      after = [ "postgresql.service" "network-online.target" ];
      requires = [ "postgresql.service" ];
      wants = [ "network-online.target" ];
      environment = {
        # Local socket, peer authentication as the system user `work`: no password to keep.
        WORK_DATABASE_URL = "postgres://work@localhost/work?host=/run/postgresql";
        WORK_FRONTEND_URL = cfg.frontendUrl;
        WORK_BIND_ADDR = "127.0.0.1:3001";
        WORK_UPLOAD_DIR = "${cfg.dataDir}/uploads";
        WORK_BACKUP_DIR = "${cfg.dataDir}/backups";
        WORK_TRUSTED_PROXY_HOPS = "1";
        WORK_VERSION = cfg.bundle.version;
      } // cfg.settings;
      serviceConfig = {
        User = "work";
        Group = "work";
        EnvironmentFile = cfg.environmentFile;
        ExecStart = "${cfg.package}/bin/work-backend";
        Restart = "always";
        RestartSec = 3;
        NoNewPrivileges = true;
        ProtectSystem = "strict";
        ProtectHome = true;
        PrivateTmp = true;
        ReadWritePaths = [ cfg.dataDir ];
      };
    };

    systemd.services.work-frontend = {
      description = "work frontend (web app)";
      wantedBy = [ "multi-user.target" ];
      after = [ "work-backend.service" ];
      wants = [ "work-backend.service" ];
      environment = {
        PORT = "3000";
        HOSTNAME = "127.0.0.1";
        BACKEND_URL = "http://127.0.0.1:3001";
        NODE_ENV = "production";
        NEXT_TELEMETRY_DISABLED = "1";
        WORK_VERSION = cfg.bundle.version;
      };
      serviceConfig = {
        User = "work";
        Group = "work";
        # The store is read-only; Next writes its image cache below the app, so work from a copy of the folder.
        StateDirectory = "work-frontend";
        WorkingDirectory = "/var/lib/work-frontend";
        ExecStartPre = "${pkgs.writeShellScript "work-frontend-prepare" ''
          set -eu
          rm -rf /var/lib/work-frontend/app
          cp -r --no-preserve=mode ${cfg.package}/frontend /var/lib/work-frontend/app
        ''}";
        ExecStart = "${pkgs.writeShellScript "work-frontend-start" ''
          cd /var/lib/work-frontend/app
          exec ${cfg.nodePackage}/bin/node apps/frontend/server.js
        ''}";
        Restart = "always";
        RestartSec = 3;
        NoNewPrivileges = true;
        ProtectSystem = "strict";
        ProtectHome = true;
        PrivateTmp = true;
      };
    };

    services.caddy = lib.mkIf (cfg.domain != null) {
      enable = true;
      virtualHosts.${cfg.domain}.extraConfig = "reverse_proxy 127.0.0.1:3000";
    };
    networking.firewall.allowedTCPPorts = lib.mkIf (cfg.domain != null) [ 80 443 ];
  };
}
