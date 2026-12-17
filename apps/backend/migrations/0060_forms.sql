-- Forms: a board's intake form. People who can see the board fill in a few chosen questions and
-- an issue is created from the answers (as them), without needing the rights to create issues
-- anywhere else on the board. The questions are fields of the issue type, in order.
CREATE TABLE forms (
    id           uuid PRIMARY KEY,
    list_id      uuid NOT NULL REFERENCES lists(id) ON DELETE CASCADE,
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    intro        text NOT NULL DEFAULT '' CHECK (char_length(intro) <= 2000),
    card_type_id uuid REFERENCES card_types(id) ON DELETE SET NULL,
    -- [{ "slug": "...", "required": true, "label": "...", "help": "..." }]
    questions    jsonb NOT NULL DEFAULT '[]',
    enabled      boolean NOT NULL DEFAULT true,
    submissions  integer NOT NULL DEFAULT 0,
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX forms_list_idx ON forms(list_id, created_at);
