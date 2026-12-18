-- Work-in-progress limit of a board column: the board warns when a status holds more issues.
ALTER TABLE list_stages
    ADD COLUMN wip_limit integer CHECK (wip_limit BETWEEN 1 AND 1000);
