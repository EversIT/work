-- Casts that return NULL instead of failing. Card data and activity content are free-form JSON:
-- a field of one card type can hold text where another type keeps a number under the same slug,
-- and an old value can outlive a field that changed its type. A plain `::numeric` on such a
-- value fails the whole query (search, sort, the scheduler tick) for everyone.

CREATE FUNCTION work_try_numeric(v text) RETURNS numeric
LANGUAGE plpgsql IMMUTABLE PARALLEL SAFE AS $$
BEGIN
  RETURN v::numeric;
EXCEPTION WHEN others THEN
  RETURN NULL;
END $$;

CREATE FUNCTION work_try_boolean(v text) RETURNS boolean
LANGUAGE plpgsql IMMUTABLE PARALLEL SAFE AS $$
BEGIN
  RETURN v::boolean;
EXCEPTION WHEN others THEN
  RETURN NULL;
END $$;

-- STABLE, not IMMUTABLE: a value without an offset is read in the session's time zone.
CREATE FUNCTION work_try_timestamptz(v text) RETURNS timestamptz
LANGUAGE plpgsql STABLE PARALLEL SAFE AS $$
BEGIN
  RETURN v::timestamptz;
EXCEPTION WHEN others THEN
  RETURN NULL;
END $$;

-- A date-only value (`2026-03-01`) is midnight UTC, anything else a full timestamp.
CREATE FUNCTION work_try_due(v text) RETURNS timestamptz
LANGUAGE plpgsql STABLE PARALLEL SAFE AS $$
BEGIN
  IF v ~ '^\d{4}-\d{2}-\d{2}$' THEN
    RETURN v::date::timestamp AT TIME ZONE 'UTC';
  END IF;
  RETURN v::timestamptz;
EXCEPTION WHEN others THEN
  RETURN NULL;
END $$;
