-- Time tracking on issues: an estimate, and the work people logged against it.
CREATE TABLE card_time (
    card_id           uuid PRIMARY KEY REFERENCES cards(id) ON DELETE CASCADE,
    original_minutes  integer CHECK (original_minutes BETWEEN 0 AND 600000),
    remaining_minutes integer CHECK (remaining_minutes BETWEEN 0 AND 600000)
);

CREATE TABLE worklogs (
    id         uuid PRIMARY KEY,
    card_id    uuid NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
    author_id  uuid REFERENCES users(id) ON DELETE SET NULL,
    minutes    integer NOT NULL CHECK (minutes BETWEEN 1 AND 10080),
    started_on date NOT NULL,
    comment    text NOT NULL DEFAULT '' CHECK (char_length(comment) <= 1000),
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX worklogs_card_idx ON worklogs(card_id, started_on DESC, created_at DESC);
