-- Archiving an issue hides it like a deletion does (everything already skips `deleted_at`), but it
-- keeps `archived_at` so the archive can list it and bring it back. Sub-issues go with it.
ALTER TABLE cards ADD COLUMN archived_at timestamptz;
ALTER TABLE cards ADD COLUMN archived_by uuid REFERENCES users(id) ON DELETE SET NULL;
CREATE INDEX cards_archived_idx ON cards (workspace_id, archived_at DESC) WHERE archived_at IS NOT NULL;
