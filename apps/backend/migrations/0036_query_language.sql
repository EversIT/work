-- Query language: full-text search over issues, a history of changes for WAS/CHANGED, saved
-- filters and views that hold a query.

-- Every string in an issue's data (title, text fields, the text of rich descriptions), for
-- `text ~ "..."`. The 'simple' configuration: issues are written in many languages.
ALTER TABLE cards ADD COLUMN search tsvector
    GENERATED ALWAYS AS (jsonb_to_tsvector('simple'::regconfig, data, '["string"]'::jsonb)) STORED;
CREATE INDEX cards_search_idx ON cards USING gin (search);

-- One row per change of a field: an issue field (by slug), `status` or `sprint` (per list).
-- Values are as stored: field values, stage ids, sprint ids.
CREATE TABLE card_history (
    id         uuid PRIMARY KEY,
    card_id    uuid NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
    field      text NOT NULL CHECK (field ~ '^[a-z][a-z0-9_]{0,62}$'),
    list_id    uuid REFERENCES lists(id) ON DELETE CASCADE,
    from_value jsonb,
    to_value   jsonb,
    changed_by uuid REFERENCES users(id) ON DELETE SET NULL,
    changed_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX card_history_card_idx ON card_history (card_id, field, changed_at);

-- The field changes recorded so far, from the activity feed.
INSERT INTO card_history (id, card_id, field, from_value, to_value, changed_by, changed_at)
SELECT gen_random_uuid(), a.card_id, ch ->> 'field',
       NULLIF(ch -> 'from', 'null'::jsonb), NULLIF(ch -> 'to', 'null'::jsonb), a.created_by, a.created_at
  FROM card_activities a
 CROSS JOIN LATERAL jsonb_array_elements(
           CASE WHEN jsonb_typeof(a.content -> 'changes') = 'array' THEN a.content -> 'changes' ELSE '[]'::jsonb END) ch
 WHERE a.type = 'update' AND (ch ->> 'field') ~ '^[a-z][a-z0-9_]{0,62}$';

-- Saved filters: a named query, private to its owner or shared with the project.
CREATE TABLE saved_filters (
    id          uuid PRIMARY KEY,
    project_id  uuid NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    owner_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name        text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    description text CHECK (char_length(description) <= 1000),
    query       text NOT NULL CHECK (char_length(query) <= 4000),
    shared      boolean NOT NULL DEFAULT false,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX saved_filters_project_idx ON saved_filters (project_id, owner_id);

CREATE TABLE saved_filter_favourites (
    filter_id  uuid NOT NULL REFERENCES saved_filters(id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (filter_id, user_id)
);
CREATE INDEX saved_filter_favourites_user_idx ON saved_filter_favourites (user_id);

-- A view can hold a query instead of (or as well as) a JSON filter.
ALTER TABLE views ADD COLUMN query text CHECK (char_length(query) <= 4000);
