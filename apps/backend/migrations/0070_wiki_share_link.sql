-- A page can be shared with people who have no account: anybody with the link reads the published
-- page, nothing else. The token is the secret of that link; turning sharing off deletes it.
ALTER TABLE pages ADD COLUMN share_token text UNIQUE;
ALTER TABLE pages ADD COLUMN shared_at timestamptz;
