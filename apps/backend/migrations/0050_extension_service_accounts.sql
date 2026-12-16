-- An app that was granted the scope identity:service acts, where no person is present, as a user of its own.
-- That row is a role and not a login: its address is under the reserved .invalid domain, its password hash
-- is not a hash, it never gets a session or a token, and it can never be an instance administrator.
-- service_for is the installation it belongs to (no foreign key: a removed installation leaves the row, which
-- is marked deleted, because what it created points at it).
ALTER TABLE users ADD COLUMN service_for uuid UNIQUE;
ALTER TABLE users ADD CONSTRAINT users_service_is_no_admin CHECK (service_for IS NULL OR NOT is_instance_admin);
