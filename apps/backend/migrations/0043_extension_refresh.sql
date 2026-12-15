-- When a repository's index is read again by the background job. Instances share the work: the job
-- claims a due repository by moving this forward, so two instances never read the same one at once.
ALTER TABLE extension_repositories ADD COLUMN next_check_at timestamptz NOT NULL DEFAULT now();
CREATE INDEX extension_repositories_due_idx ON extension_repositories (next_check_at) WHERE enabled;
