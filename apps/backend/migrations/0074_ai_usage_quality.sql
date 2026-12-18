-- How long the model took and how well it did, per day and model: the time of the answers, the
-- requests that failed, and what people did with a written text (kept it or took it back).
-- Still no text is stored here.
ALTER TABLE ai_usage
    ADD COLUMN total_ms    bigint NOT NULL DEFAULT 0,
    ADD COLUMN slowest_ms  bigint NOT NULL DEFAULT 0,
    ADD COLUMN failures    bigint NOT NULL DEFAULT 0,
    ADD COLUMN kept        bigint NOT NULL DEFAULT 0,
    ADD COLUMN discarded   bigint NOT NULL DEFAULT 0;
