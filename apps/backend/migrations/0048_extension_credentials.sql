-- Tokens that work obtains for an app and renews itself (OAuth). Sealed with the instance key, per
-- installation; a module never sees them, it only names the credential in a header.
CREATE TABLE extension_credentials (
    installation_id uuid NOT NULL REFERENCES extension_installations(id) ON DELETE CASCADE,
    key             text NOT NULL,
    access_enc      bytea,
    refresh_enc     bytea,
    expires_at      timestamptz,
    -- ok, or needs_connect: the service refused the grant, so nothing is tried again until the
    -- administrator connects again or changes the settings.
    status          text NOT NULL DEFAULT 'ok' CHECK (status IN ('ok', 'needs_connect')),
    -- Only an error code of the service (letters and underscores), never what it answered.
    last_error      text,
    connected_at    timestamptz,
    updated_at      timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (installation_id, key)
);

-- The one-time state of a browser login to a service for an app (authorization code with PKCE). Only the
-- hash of the state is stored. Bound to the administrator who started it and to the browser (cookie).
CREATE TABLE extension_oauth_states (
    state_hash      bytea PRIMARY KEY,
    installation_id uuid NOT NULL REFERENCES extension_installations(id) ON DELETE CASCADE,
    key             text NOT NULL,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    binding_hash    bytea NOT NULL,
    code_verifier   text NOT NULL,
    expires_at      timestamptz NOT NULL
);
CREATE INDEX extension_oauth_states_expiry_idx ON extension_oauth_states(expires_at);
