-- Imports from Jira and Confluence (Cloud and Data Center).
--
-- * An import job holds where to read from, the encrypted credentials, what to import and how
--   (options), and how far it got (phase and cursor), so a stopped or crashed import continues
--   where it was. The credentials are encrypted with WORK_ENCRYPTION_KEY and deleted when the
--   job ends; a later delta run asks for them again.
-- * `import_ids` maps every source object to what it became here, per source instance, so a
--   second run (or a delta run) updates instead of duplicating.
-- * `import_raw` keeps every source object as it was read: whatever cannot be mapped is still
--   there, so an import never loses data.
-- * `import_problems` is the report: everything that was not taken over exactly.

CREATE TABLE import_jobs (
    id                uuid PRIMARY KEY,
    source            text NOT NULL CHECK (source IN ('jira','confluence')),
    flavor            text NOT NULL CHECK (flavor IN ('cloud','datacenter')),
    base_url          text NOT NULL CHECK (char_length(base_url) <= 500),
    -- Identifies the source instance across jobs (normalised base URL).
    source_key        text NOT NULL CHECK (char_length(source_key) <= 500),
    auth_kind         text NOT NULL CHECK (auth_kind IN ('basic','bearer')),
    secret            bytea,
    secret_hint       text NOT NULL DEFAULT '',
    target_project_id uuid NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    status            text NOT NULL DEFAULT 'draft'
                      CHECK (status IN ('draft','running','paused','completed','failed','cancelled')),
    dry_run           boolean NOT NULL DEFAULT false,
    phase             text NOT NULL DEFAULT '',
    cursor            jsonb NOT NULL DEFAULT '{}',
    options           jsonb NOT NULL DEFAULT '{}',
    counts            jsonb NOT NULL DEFAULT '{}',
    error             text,
    created_by        uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now(),
    started_at        timestamptz,
    finished_at       timestamptz,
    -- The worker that runs the job renews this; a job without a recent heartbeat is picked up again.
    heartbeat_at      timestamptz
);
CREATE INDEX import_jobs_runnable_idx ON import_jobs(status, heartbeat_at) WHERE status = 'running';

CREATE TABLE import_ids (
    source_key text NOT NULL,
    kind       text NOT NULL CHECK (char_length(kind) <= 50),
    source_id  text NOT NULL CHECK (char_length(source_id) <= 500),
    target_id  uuid NOT NULL,
    PRIMARY KEY (source_key, kind, source_id)
);

CREATE TABLE import_raw (
    source_key text NOT NULL,
    kind       text NOT NULL CHECK (char_length(kind) <= 50),
    source_id  text NOT NULL CHECK (char_length(source_id) <= 500),
    payload    jsonb NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (source_key, kind, source_id)
);

CREATE TABLE import_problems (
    id        bigserial PRIMARY KEY,
    job_id    uuid NOT NULL REFERENCES import_jobs(id) ON DELETE CASCADE,
    at        timestamptz NOT NULL DEFAULT now(),
    severity  text NOT NULL CHECK (severity IN ('info','warning','error')),
    kind      text NOT NULL CHECK (char_length(kind) <= 50),
    source_id text NOT NULL DEFAULT '' CHECK (char_length(source_id) <= 500),
    message   text NOT NULL CHECK (char_length(message) <= 2000)
);
CREATE INDEX import_problems_job_idx ON import_problems(job_id, id);
