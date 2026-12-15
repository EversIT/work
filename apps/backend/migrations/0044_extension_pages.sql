-- What apps keep (the bridge's `storage.*`). It belongs to the app, not to one installation, so a new
-- version, or a reinstall, finds its data again. `scope = 'user'` rows belong to one person and go away
-- with them; `scope = 'app'` rows are shared by everyone who uses the app.
CREATE TABLE extension_storage (
    id         bigserial PRIMARY KEY,
    ext_id     text NOT NULL,
    scope      text NOT NULL CHECK (scope IN ('user','app')),
    user_id    uuid REFERENCES users(id) ON DELETE CASCADE,
    key        text NOT NULL CHECK (key ~ '^[A-Za-z0-9._:/-]{1,128}$'),
    value      jsonb NOT NULL,
    -- Bytes of key and value, for the app's quota.
    size       integer NOT NULL,
    version    bigint NOT NULL DEFAULT 1,
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((scope = 'user') = (user_id IS NOT NULL))
);
CREATE UNIQUE INDEX extension_storage_user_key ON extension_storage (ext_id, user_id, key) WHERE scope = 'user';
CREATE UNIQUE INDEX extension_storage_app_key ON extension_storage (ext_id, key) WHERE scope = 'app';
