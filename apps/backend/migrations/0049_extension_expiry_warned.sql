-- Which expiry time of a secret setting the administrators were already mailed about:
-- {"<key>": "<the RFC 3339 time that was in secret_expires then>"}. A new time warns again, the same one never twice.
ALTER TABLE extension_installations ADD COLUMN secret_expiry_warned jsonb NOT NULL DEFAULT '{}'::jsonb;
