-- Events for apps that run their own server (`events:receive`). An event is written here when it
-- happens and delivered by a background job, so a slow or dead server never holds up a request.
CREATE TABLE extension_events (
    id              bigserial PRIMARY KEY,
    installation_id uuid        NOT NULL REFERENCES extension_installations(id) ON DELETE CASCADE,
    event           text        NOT NULL,
    payload         jsonb       NOT NULL,
    attempts        integer     NOT NULL DEFAULT 0,
    next_at         timestamptz NOT NULL DEFAULT now(),
    last_error      text,
    created_at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX extension_events_due_idx ON extension_events (next_at);
CREATE INDEX extension_events_installation_idx ON extension_events (installation_id);

-- Failed attempts in a row; an app whose server does not answer for long is switched off.
ALTER TABLE extension_installations ADD COLUMN event_failures integer NOT NULL DEFAULT 0;
