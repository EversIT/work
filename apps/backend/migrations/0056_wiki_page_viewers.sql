-- Who has a wiki page open right now, and whether they are editing it or only reading. A browser
-- tab reports itself every few seconds; whoever has not been heard from for a while is gone.
CREATE TABLE page_viewers (
    page_id  uuid NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    user_id  uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    editing  boolean NOT NULL DEFAULT false,
    seen_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (page_id, user_id)
);
CREATE INDEX page_viewers_seen_idx ON page_viewers(seen_at);
