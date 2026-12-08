-- Live updates reach every backend instance through LISTEN/NOTIFY on the channel `work_hub`.
-- A NOTIFY payload is capped at 8000 bytes; larger messages (e.g. a big collaborative edit) are
-- parked here and the notification carries only their id. Rows are removed after a minute.
CREATE TABLE hub_messages (
    id         uuid PRIMARY KEY,
    payload    text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX hub_messages_created_idx ON hub_messages(created_at);
