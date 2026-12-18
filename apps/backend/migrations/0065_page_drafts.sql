-- The unpublished changes of a page: what the editor saves while the page is being written.
-- Readers keep seeing the published body; publishing makes the draft a new version.
ALTER TABLE pages
    ADD COLUMN draft_body jsonb,
    ADD COLUMN draft_by   uuid REFERENCES users(id) ON DELETE SET NULL,
    ADD COLUMN draft_at   timestamptz;
