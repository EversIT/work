-- Lock-outs per account AND source address. A lock on the account alone let anybody lock a user
-- out of their own account (and of passkey and SSO sign-in) by sending five wrong passwords.
-- Now the guesser only locks themselves out, while the owner still signs in from elsewhere.
CREATE TABLE login_locks (
    user_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    source         text NOT NULL,
    failed_logins  int NOT NULL DEFAULT 0,
    last_failed_at timestamptz NOT NULL DEFAULT now(),
    locked_until   timestamptz,
    PRIMARY KEY (user_id, source)
);
CREATE INDEX login_locks_stale_idx ON login_locks(last_failed_at);

ALTER TABLE users
    DROP COLUMN failed_logins,
    DROP COLUMN last_failed_at,
    DROP COLUMN locked_until;
