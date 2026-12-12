-- Whether new people may sign up, set in the admin panel. NULL keeps the instance's configured
-- default (WORK_REGISTRATION_ENABLED).
ALTER TABLE instance_policy ADD COLUMN registration_enabled boolean;
