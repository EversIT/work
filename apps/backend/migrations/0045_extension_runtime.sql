-- What an app that runs its own server (runtime `http`) needs on the instance: the secret that
-- signs calls to it, the administrator's settings (secret values encrypted), and whether the
-- administrator agreed to a server on an internal address.
ALTER TABLE extension_installations
    ADD COLUMN secret_enc       bytea,
    ADD COLUMN settings         jsonb   NOT NULL DEFAULT '{}',
    ADD COLUMN settings_enc     bytea,
    ADD COLUMN allow_private    boolean NOT NULL DEFAULT false,
    -- Set once the `installed` call delivered the secret to the app; calls need it.
    ADD COLUMN connected_at     timestamptz;
