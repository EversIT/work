-- Extensions (apps) and the repositories they come from. A repository is a signed index of packages;
-- an instance pins the keys of a repository when an administrator adds it, and only releases signed with
-- a pinned key are installed. Packages are kept in file storage under `storage_key`, so they travel with
-- backups and every instance behind the same storage sees them.

CREATE TABLE extension_repositories (
    id           uuid PRIMARY KEY,
    -- The address of repository.json (https).
    url          text NOT NULL UNIQUE CHECK (char_length(url) <= 2000),
    -- The repository's own identifier and its description, from the last index that was accepted.
    slug         text NOT NULL,
    name         text NOT NULL,
    description  text NOT NULL DEFAULT '',
    maintainer   jsonb NOT NULL DEFAULT '{}',
    -- Keys an administrator confirmed: [{id, publicKey, fingerprint}]. Releases are checked against these only.
    keys         jsonb NOT NULL,
    -- Keys the index offers now that are not pinned yet; set when they differ, until an administrator confirms.
    pending_keys jsonb,
    status       text NOT NULL DEFAULT 'ok' CHECK (status IN ('ok','key_changed','error')),
    last_error   text,
    -- The last index that passed validation, as it was served.
    index        jsonb NOT NULL,
    fetched_at   timestamptz NOT NULL DEFAULT now(),
    enabled      boolean NOT NULL DEFAULT true,
    added_by     uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at   timestamptz NOT NULL DEFAULT now()
);

-- Packages a repository's index revoked, by hash. Applies to what was installed from that repository.
CREATE TABLE extension_revoked (
    repository_id uuid NOT NULL REFERENCES extension_repositories(id) ON DELETE CASCADE,
    sha256        text NOT NULL CHECK (sha256 ~ '^[a-f0-9]{64}$'),
    ext_id        text,
    version       text,
    reason        text NOT NULL DEFAULT '',
    since         timestamptz NOT NULL,
    PRIMARY KEY (repository_id, sha256)
);

-- A verified package: the file as it was signed, and the manifest read from it.
CREATE TABLE extension_packages (
    id            uuid PRIMARY KEY,
    sha256        text NOT NULL UNIQUE CHECK (sha256 ~ '^[a-f0-9]{64}$'),
    ext_id        text NOT NULL,
    version       text NOT NULL,
    size_bytes    bigint NOT NULL,
    storage_key   text NOT NULL,
    manifest      jsonb NOT NULL,
    -- Where it was downloaded from. Kept when the repository is removed, so an installed app can be named.
    repository_id uuid REFERENCES extension_repositories(id) ON DELETE SET NULL,
    source_label  text NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX extension_packages_ext_idx ON extension_packages (ext_id);

-- What is installed: at most one version of an app per instance.
CREATE TABLE extension_installations (
    id             uuid PRIMARY KEY,
    ext_id         text NOT NULL UNIQUE,
    package_id     uuid NOT NULL REFERENCES extension_packages(id),
    -- Updates are offered from this repository only (NULL: its repository was removed).
    repository_id  uuid REFERENCES extension_repositories(id) ON DELETE SET NULL,
    status         text NOT NULL DEFAULT 'enabled' CHECK (status IN ('enabled','disabled','revoked')),
    -- What the administrator agreed to.
    granted_scopes jsonb NOT NULL,
    granted_egress jsonb NOT NULL DEFAULT '[]',
    installed_by   uuid REFERENCES users(id) ON DELETE SET NULL,
    installed_at   timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now()
);
