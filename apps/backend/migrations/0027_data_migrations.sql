-- Changes to stored data that need the server's own code (see `domain/data_migrations.rs`). They run
-- once, after the schema migrations, and are recorded here so they never run twice.
CREATE TABLE data_migrations (
    name    text PRIMARY KEY,
    done_at timestamptz NOT NULL DEFAULT now()
);
