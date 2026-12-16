-- When a secret setting of an app stops being valid: {"<key>": "<RFC 3339 time>"}. Plain data on purpose (the
-- secrets themselves are one sealed blob), so that the administrator can be warned without opening it.
ALTER TABLE extension_installations ADD COLUMN secret_expires jsonb NOT NULL DEFAULT '{}'::jsonb;
