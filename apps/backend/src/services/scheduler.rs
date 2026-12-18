//! Background scheduler. Today it fires the date-based automation trigger `date_arrives`:
//! once a minute it looks for cards whose date field (plus the automation's offset) fell into the
//! time since the previous tick and runs the automation for each of them.
//!
//! Several instances may run it: a tick takes a Postgres advisory lock for its duration, so only one
//! of them works at a time, and `automation_date_fires` makes every (automation, card, date) fire
//! at most once. After downtime the next tick catches up, but only over the last hour, so a long
//! outage cannot flood a workspace with stale runs.

use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde_json::{json, Value};
use sqlx::types::Json as SqlJson;
use uuid::Uuid;

use crate::{domain::automations, services::extensions::notices, state::AppState};

const JOB: &str = "date_triggers";
const TICK: Duration = Duration::from_secs(60);
/// First tick after a fresh start looks back this far; later ticks resume from the last one.
const FIRST_LOOKBACK: ChronoDuration = ChronoDuration::minutes(5);
const MAX_CATCH_UP: ChronoDuration = ChronoDuration::hours(1);
const MAX_PER_TICK: i64 = 500;
const LOCK_KEY: i64 = 0x7767_6b5f_7363_6864; // "wgk_schd": any constant, only used for this lock

/// How often a `scheduled` rule fires: `{"every": "day", "at": "08:00"}` (UTC). `every` is `hour`
/// (at the minute of `at`), `day`, `week` (on `weekday`, 0 = Monday) or `month` (on `day`, 1-28);
/// an optional `stage_id` runs the rule once for every issue in that status instead of once.
pub struct ScheduleConfig {
    every: String,
    hour: u32,
    minute: u32,
    weekday: u32,
    day: u32,
    pub stage_id: Option<Uuid>,
}

impl ScheduleConfig {
    pub fn parse(cfg: &Value) -> Result<Self, String> {
        let every = cfg["every"].as_str().unwrap_or("day");
        if !["hour", "day", "week", "month"].contains(&every) {
            return Err("every must be hour, day, week or month".into());
        }
        let at = cfg["at"].as_str().unwrap_or("08:00");
        let (h, m) = at
            .split_once(':')
            .and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m.parse::<u32>().ok()?)))
            .filter(|(h, m)| *h < 24 && *m < 60)
            .ok_or("at must be a time like 08:00")?;
        let weekday = cfg["weekday"].as_u64().unwrap_or(0);
        let day = cfg["day"].as_u64().unwrap_or(1);
        if weekday > 6 || !(1..=28).contains(&day) {
            return Err("weekday must be 0-6 and day 1-28".into());
        }
        let stage_id = match cfg["stage_id"].as_str().filter(|s| !s.is_empty()) {
            Some(s) => Some(Uuid::parse_str(s).map_err(|_| "stage_id must be a uuid")?),
            None => None,
        };
        Ok(Self {
            every: every.into(),
            hour: h,
            minute: m,
            weekday: weekday as u32,
            day: day as u32,
            stage_id,
        })
    }

    /// The latest moment in `(from, now]` at which the rule is due: one catch-up run at most, so a
    /// pause of the server never turns into a burst.
    pub fn last_due(&self, from: DateTime<Utc>, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        use chrono::{Datelike, NaiveTime, TimeZone};
        let mut best: Option<DateTime<Utc>> = None;
        let mut day = from.date_naive();
        while day <= now.date_naive() {
            let on_day = match self.every.as_str() {
                "week" => day.weekday().num_days_from_monday() == self.weekday,
                "month" => day.day() == self.day,
                _ => true,
            };
            if on_day {
                let hours: Vec<u32> = if self.every == "hour" {
                    (0..24).collect()
                } else {
                    vec![self.hour]
                };
                for h in hours {
                    if let Some(t) = NaiveTime::from_hms_opt(h, self.minute, 0) {
                        let at = Utc.from_utc_datetime(&day.and_time(t));
                        if at > from && at <= now && best.is_none_or(|b| at > b) {
                            best = Some(at);
                        }
                    }
                }
            }
            day = day.succ_opt()?;
        }
        best
    }
}

/// `{"field": "due_at", "offset_minutes": -60}`
pub struct DateConfig {
    pub field: String,
    pub offset_minutes: i64,
}

impl DateConfig {
    pub fn parse(cfg: &Value) -> Result<Self, String> {
        let field = match cfg.get("field") {
            None | Some(Value::Null) => "due_at".to_owned(),
            Some(Value::String(f)) if !f.is_empty() => f.clone(),
            Some(_) => return Err("field must be the slug of a date field".into()),
        };
        let ok = field.len() <= 63
            && field.starts_with(|c: char| c.is_ascii_lowercase())
            && field
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if !ok {
            return Err("field must be the slug of a date field".into());
        }
        let offset_minutes = match cfg.get("offset_minutes") {
            None | Some(Value::Null) => 0,
            Some(v) => v
                .as_i64()
                .filter(|m| (-43_200..=43_200).contains(m))
                .ok_or(
                    "offset_minutes must be a whole number between -43200 and 43200 (30 days)",
                )?,
        };
        Ok(Self {
            field,
            offset_minutes,
        })
    }
}

pub async fn run(state: AppState) {
    // Let the server finish starting before the first tick.
    tokio::time::sleep(Duration::from_secs(5)).await;
    loop {
        if let Err(e) = tick(&state, Utc::now()).await {
            tracing::warn!(error = %e, "scheduler tick failed");
        }
        tokio::time::sleep(TICK).await;
    }
}

/// One pass. `now` is a parameter so tests can move time.
pub async fn tick(s: &AppState, now: DateTime<Utc>) -> Result<(), sqlx::Error> {
    let mut tx = s.db.begin().await?;
    let (locked,): (bool,) = sqlx::query_as("SELECT pg_try_advisory_xact_lock($1)")
        .bind(LOCK_KEY)
        .fetch_one(&mut *tx)
        .await?;
    if !locked {
        return Ok(()); // another instance is on it
    }
    let last: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT last_run FROM scheduler_state WHERE job = $1")
            .bind(JOB)
            .fetch_optional(&mut *tx)
            .await?;
    let from = match last {
        Some((t,)) => t.max(now - MAX_CATCH_UP),
        None => now - FIRST_LOOKBACK,
    };
    if from >= now {
        return Ok(());
    }

    let autos: Vec<(Uuid, Uuid, Option<Uuid>, SqlJson<Value>)> = sqlx::query_as(
        "SELECT id, workspace_id, created_by, trigger_config FROM automations
         WHERE is_enabled AND deleted_at IS NULL AND trigger_type = 'date_arrives'",
    )
    .fetch_all(&mut *tx)
    .await?;
    for (automation, workspace_id, creator, SqlJson(cfg)) in autos {
        let Ok(cfg) = DateConfig::parse(&cfg) else {
            continue; // validated on save; a hand-edited row is skipped, not fatal
        };
        // One automation's trouble must not stop the others, nor the tick: each runs in a
        // savepoint, and a failure is logged and skipped.
        let mut sp = sqlx::Acquire::begin(&mut *tx).await?;
        let fired = fire_due(
            s,
            &mut sp,
            &cfg,
            automation,
            workspace_id,
            creator,
            from,
            now,
        )
        .await;
        match fired {
            Ok(()) => sp.commit().await?,
            Err(e) => {
                tracing::warn!(error = %e, %automation, "date automation skipped in this tick");
                sp.rollback().await?;
            }
        }
    }
    let timed: Vec<(Uuid, Uuid, Option<Uuid>, SqlJson<Value>)> = sqlx::query_as(
        "SELECT id, workspace_id, created_by, trigger_config FROM automations
         WHERE is_enabled AND deleted_at IS NULL AND trigger_type = 'scheduled'",
    )
    .fetch_all(&mut *tx)
    .await?;
    for (automation, workspace_id, creator, SqlJson(cfg)) in timed {
        let Ok(cfg) = ScheduleConfig::parse(&cfg) else {
            continue;
        };
        let Some(moment) = cfg.last_due(from, now) else {
            continue;
        };
        // The marker is written outside the tick's transaction, like the date triggers' one: a run
        // cannot be undone, so neither can its marker.
        let fresh = sqlx::query(
            "INSERT INTO automation_scheduled_fires (automation_id, fire_at) VALUES ($1,$2)
             ON CONFLICT DO NOTHING",
        )
        .bind(automation)
        .bind(moment)
        .execute(&s.db)
        .await?
        .rows_affected();
        if fresh == 0 {
            continue;
        }
        let cards: Vec<(Option<Uuid>,)> = match cfg.stage_id {
            Some(stage) => sqlx::query_as(
                "SELECT DISTINCT cl.card_id FROM card_lists cl JOIN cards c ON c.id = cl.card_id
                  WHERE cl.list_stage_id = $1 AND c.workspace_id = $2 AND c.deleted_at IS NULL LIMIT 100",
            )
            .bind(stage)
            .bind(workspace_id)
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .map(|(c,): (Uuid,)| (Some(c),))
            .collect(),
            None => vec![(None,)],
        };
        for (card,) in cards {
            if let Some(c) = card {
                if !automations::card_in_scope(s, automation, c).await? {
                    continue;
                }
            }
            let trigger = json!({"type": "scheduled", "firedFor": moment});
            if let Err(e) =
                automations::run_scheduled(s, automation, creator, card, workspace_id, trigger)
                    .await
            {
                tracing::warn!(error = %e, %automation, "scheduled automation run failed");
            }
        }
    }
    sqlx::query(
        "INSERT INTO scheduler_state (job, last_run) VALUES ($1,$2)
         ON CONFLICT (job) DO UPDATE SET last_run = EXCLUDED.last_run",
    )
    .bind(JOB)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    // A run is written as `running` and finished when its steps are done. If the process died in
    // between, it would stay `running` for good; a run takes minutes at most.
    sqlx::query(
        "UPDATE automation_runs SET status = 'failed', error = 'interrupted (the server stopped during the run)',
                finished_at = now()
          WHERE status = 'running' AND started_at < $1",
    )
    .bind(now - ChronoDuration::hours(1))
    .execute(&mut *tx)
    .await?;
    // Fired rows of dates that are long past are of no use any more.
    sqlx::query("DELETE FROM automation_date_fires WHERE fire_at < $1")
        .bind(now - ChronoDuration::days(60))
        .execute(&mut *tx)
        .await?;
    retention(s, &mut tx, now).await?;
    // Mail about secrets that run out: marked in this transaction, sent only once it has been committed.
    let notices = {
        let mut sp = sqlx::Acquire::begin(&mut *tx).await?;
        match notices::expiry(s, &mut sp, now).await {
            Ok(m) => {
                sp.commit().await?;
                m
            }
            Err(e) => {
                tracing::warn!(error = %e, "expiry notices skipped in this tick");
                sp.rollback().await?;
                Vec::new()
            }
        }
    };
    tx.commit().await?;
    notices::send(s, notices).await;
    Ok(())
}

/// Once a day: removes records about people that are older than their retention period
/// (`Config::retention`, GDPR storage limitation). Runs under the scheduler's lock.
async fn retention(
    s: &AppState,
    tx: &mut sqlx::PgConnection,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let last: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT last_run FROM scheduler_state WHERE job = 'retention'")
            .fetch_optional(&mut *tx)
            .await?;
    if last.is_some_and(|(t,)| now - t < ChronoDuration::days(1)) {
        return Ok(());
    }
    let r = &s.config.retention;
    let cutoff = |days: u32| now - ChronoDuration::days(i64::from(days));
    let mut removed = 0u64;
    let mut run = async |days: u32, sql: &str| -> Result<(), sqlx::Error> {
        if days > 0 {
            removed += sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(cutoff(days))
                .execute(&mut *tx)
                .await?
                .rows_affected();
        }
        Ok(())
    };
    run(r.audit_days, "DELETE FROM admin_audit WHERE at < $1").await?;
    run(
        r.notifications_days,
        "DELETE FROM notifications WHERE created_at < $1",
    )
    .await?;
    run(
        r.automation_runs_days,
        "DELETE FROM automation_runs WHERE started_at < $1 AND status <> 'running'",
    )
    .await?;
    // Ended sessions keep the IP address and browser they were used from.
    run(
        r.sessions_days,
        "DELETE FROM sessions WHERE coalesce(revoked_at, expires_at) < $1",
    )
    .await?;
    // Finished imports: their problems, the access secret, and the raw copies of the source
    // unless an import that is not finished still reads them.
    run(
        r.imports_days,
        "DELETE FROM import_problems p USING import_jobs j
          WHERE p.job_id = j.id AND j.status IN ('completed','failed','cancelled') AND j.finished_at < $1",
    )
    .await?;
    run(
        r.imports_days,
        "UPDATE import_jobs SET secret = NULL
          WHERE secret IS NOT NULL AND status IN ('completed','failed','cancelled') AND finished_at < $1",
    )
    .await?;
    run(
        r.imports_days,
        "DELETE FROM import_raw x WHERE x.fetched_at < $1
            AND NOT EXISTS (SELECT 1 FROM import_jobs j WHERE j.source_key = x.source_key
                               AND j.status IN ('draft','running','paused'))",
    )
    .await?;
    sqlx::query(
        "INSERT INTO scheduler_state (job, last_run) VALUES ('retention', $1)
         ON CONFLICT (job) DO UPDATE SET last_run = EXCLUDED.last_run",
    )
    .bind(now)
    .execute(&mut *tx)
    .await?;
    if removed > 0 {
        tracing::info!(
            removed,
            "retention: removed records past their retention period"
        );
    }
    Ok(())
}

/// Runs one `date_arrives` automation for the cards whose moment fell into `(from, now]`.
#[allow(clippy::too_many_arguments)]
async fn fire_due(
    s: &AppState,
    tx: &mut sqlx::PgConnection,
    cfg: &DateConfig,
    automation: Uuid,
    workspace_id: Uuid,
    creator: Option<Uuid>,
    from: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    // The moment a card fires is its date plus the offset; date-only values mean 00:00 UTC.
    // `work_try_due` is NULL for a value that is no date (a text field picked by mistake, or
    // `2026-02-30`), so such a card never fires instead of failing the query.
    let due: Vec<(Uuid, DateTime<Utc>, String)> = sqlx::query_as(
        "WITH dated AS (
           SELECT c.id, work_try_due(c.data->>$2) AS due, c.data->>$2 AS raw
             FROM cards c
            WHERE c.workspace_id = $1 AND c.deleted_at IS NULL AND c.data ? $2
              AND c.data->>$2 ~ '^\\d{4}-\\d{2}-\\d{2}'
         )
         SELECT id, due + make_interval(mins => $5::int) AS fire_at, raw FROM dated
          WHERE due + make_interval(mins => $5::int) > $3 AND due + make_interval(mins => $5::int) <= $4
          ORDER BY fire_at LIMIT $6",
    )
    .bind(workspace_id)
    .bind(&cfg.field)
    .bind(from)
    .bind(now)
    .bind(cfg.offset_minutes as i32)
    .bind(MAX_PER_TICK)
    .fetch_all(&mut *tx)
    .await?;
    for (card_id, fire_at, raw) in due {
        // Recorded outside the tick's transaction: the run below cannot be undone, so its marker
        // must not be either. Otherwise a later failure in the tick would roll the marker back
        // and the next tick would run the automation again.
        let fresh = sqlx::query(
            "INSERT INTO automation_date_fires (automation_id, card_id, fire_at) VALUES ($1,$2,$3)
             ON CONFLICT DO NOTHING",
        )
        .bind(automation)
        .bind(card_id)
        .bind(fire_at)
        .execute(&s.db)
        .await?
        .rows_affected();
        if fresh == 0 || !automations::card_in_scope(s, automation, card_id).await? {
            continue;
        }
        let trigger = json!({
            "type": "date_arrives",
            "field": cfg.field,
            "date": raw,
            "offsetMinutes": cfg.offset_minutes,
            "firedFor": fire_at,
        });
        if let Err(e) =
            automations::run_scheduled(s, automation, creator, Some(card_id), workspace_id, trigger)
                .await
        {
            tracing::warn!(error = %e, %automation, %card_id, "scheduled automation run failed");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedules_find_their_latest_moment() {
        let at = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        let daily = ScheduleConfig::parse(&json!({"every": "day", "at": "08:00"})).unwrap();
        // Between two ticks over 08:00 it is due; before or after, it is not.
        assert_eq!(
            daily.last_due(at("2026-12-18T07:59:30Z"), at("2026-12-18T08:00:30Z")),
            Some(at("2026-12-18T08:00:00Z"))
        );
        assert_eq!(
            daily.last_due(at("2026-12-18T08:00:00Z"), at("2026-12-18T08:01:00Z")),
            None
        );
        // A catch-up over midnight finds the one moment, not a burst.
        let hourly = ScheduleConfig::parse(&json!({"every": "hour", "at": "00:15"})).unwrap();
        assert_eq!(
            hourly.last_due(at("2026-12-18T09:00:00Z"), at("2026-12-18T11:30:00Z")),
            Some(at("2026-12-18T11:15:00Z"))
        );
        // 2026-12-21 is a Monday.
        let weekly =
            ScheduleConfig::parse(&json!({"every": "week", "weekday": 0, "at": "09:30"})).unwrap();
        assert_eq!(
            weekly.last_due(at("2026-12-20T00:00:00Z"), at("2026-12-22T00:00:00Z")),
            Some(at("2026-12-21T09:30:00Z"))
        );
        let monthly =
            ScheduleConfig::parse(&json!({"every": "month", "day": 1, "at": "06:00"})).unwrap();
        assert_eq!(
            monthly.last_due(at("2026-12-31T00:00:00Z"), at("2027-01-01T07:00:00Z")),
            Some(at("2027-01-01T06:00:00Z"))
        );
        assert!(ScheduleConfig::parse(&json!({"at": "25:00"})).is_err());
        assert!(ScheduleConfig::parse(&json!({"every": "year"})).is_err());
    }

    #[test]
    fn config_defaults_and_limits() {
        let c = DateConfig::parse(&json!({})).unwrap();
        assert_eq!((c.field.as_str(), c.offset_minutes), ("due_at", 0));
        let c = DateConfig::parse(&json!({"field": "starts_at", "offset_minutes": -1440})).unwrap();
        assert_eq!((c.field.as_str(), c.offset_minutes), ("starts_at", -1440));
        for bad in [
            json!({"field": "Due At"}),
            json!({"field": "x'; drop table cards;--"}),
            json!({"field": 5}),
            json!({"offset_minutes": 1.5}),
            json!({"offset_minutes": 99999999}),
            json!({"offset_minutes": "soon"}),
        ] {
            assert!(DateConfig::parse(&bad).is_err(), "{bad}");
        }
    }
}
