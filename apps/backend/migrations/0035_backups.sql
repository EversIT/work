-- Backups of the whole instance: every table and every stored file in one archive, written to
-- the server's backup directory, an S3-compatible bucket or an Azure Blob container, by hand or
-- on a schedule. These tables are left alone by a restore, so the way back keeps working.

-- Where backups go. Keys and passwords are encrypted with WORK_ENCRYPTION_KEY (bound to the row).
CREATE TABLE backup_targets (
    id         uuid PRIMARY KEY,
    name       text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    kind       text NOT NULL CHECK (kind IN ('local','s3','azure')),
    -- Non-secret settings: folder, bucket, region, endpoint, account, container, prefix.
    config     jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(config) = 'object'),
    secret     bytea,
    -- Part of the scheduled backup.
    scheduled  boolean NOT NULL DEFAULT true,
    -- How many backups to keep here; older ones are deleted after a successful run. 0: all.
    keep       integer NOT NULL DEFAULT 14 CHECK (keep BETWEEN 0 AND 1000),
    created_by uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

-- One row: the schedule. Times are UTC.
CREATE TABLE backup_schedule (
    id          boolean PRIMARY KEY DEFAULT true CHECK (id),
    enabled     boolean NOT NULL DEFAULT false,
    -- Every day at this time (minutes after midnight, UTC).
    at_minute   integer NOT NULL DEFAULT 120 CHECK (at_minute BETWEEN 0 AND 1439),
    next_run_at timestamptz,
    updated_at  timestamptz NOT NULL DEFAULT now()
);
INSERT INTO backup_schedule (id) VALUES (true);

CREATE TABLE backup_runs (
    id          uuid PRIMARY KEY,
    kind        text NOT NULL CHECK (kind IN ('manual','scheduled','restore')),
    status      text NOT NULL DEFAULT 'running' CHECK (status IN ('running','completed','failed')),
    target_id   uuid REFERENCES backup_targets(id) ON DELETE SET NULL,
    target_name text NOT NULL DEFAULT '',
    object_key  text NOT NULL DEFAULT '',
    size_bytes  bigint,
    tables      integer,
    files       integer,
    error       text,
    started_by  uuid REFERENCES users(id) ON DELETE SET NULL,
    started_at  timestamptz NOT NULL DEFAULT now(),
    finished_at timestamptz
);
CREATE INDEX backup_runs_started_idx ON backup_runs(started_at DESC);

-- A first target: the server's own backup directory (WORK_BACKUP_DIR). Not scheduled until the
-- schedule is switched on.
INSERT INTO backup_targets (id, name, kind, config, keep) VALUES (gen_random_uuid(), 'Server', 'local', '{"folder":"default"}', 7);
