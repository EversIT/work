-- Refresh token families get an absolute end, and a rotation is told apart from a revocation:
-- two tabs refreshing at the same moment present the same token, which is not a theft.
ALTER TABLE sessions
    ADD COLUMN family_started_at timestamptz,
    ADD COLUMN rotated_at        timestamptz;
UPDATE sessions s SET family_started_at = f.started
  FROM (SELECT family_id, min(created_at) AS started FROM sessions GROUP BY family_id) f
 WHERE f.family_id = s.family_id;
ALTER TABLE sessions ALTER COLUMN family_started_at SET NOT NULL,
                     ALTER COLUMN family_started_at SET DEFAULT now();
CREATE INDEX sessions_expires_idx ON sessions(expires_at);
