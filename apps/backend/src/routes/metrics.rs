//! Flow metrics of a board, worked out from what is already recorded (when an issue was created,
//! when it moved between columns, which sprint it is in): how long work takes, how much gets
//! finished, what piles up, and how sprints went. Nothing here is stored; it is read each time.
//!
//! Definitions, kept simple so they can be explained on the page:
//! * **Lead time**: from creation to the last move into a completed column.
//! * **Cycle time**: from the first move out of the first column to the same moment.
//! * An issue counts as finished only while it sits in a completed column now.
//! * Sprint figures use the issues that are in the sprint now; issues carried over when a sprint
//!   closed are no longer counted as committed to it.

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    error::ApiResult,
    security::{
        auth::AuthUser,
        authz::{require_list_role, require_role, visible_cards_sql, Role},
    },
    state::AppState,
};

const MAX_ISSUES: i64 = 5000;
const MAX_FINISHED: usize = 300;
const MAX_SPRINTS: usize = 8;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(list_metrics))
}

#[derive(Serialize, ToSchema, Debug, PartialEq)]
pub struct FlowDay {
    pub date: NaiveDate,
    pub created: i64,
    pub done: i64,
    /// Issues created and not yet finished at the end of that day.
    pub open: i64,
}

/// How many issues were in each status at the end of a day; in the order of `Metrics::statuses`.
#[derive(Serialize, ToSchema, Debug, PartialEq)]
pub struct CfdDay {
    pub date: NaiveDate,
    pub counts: Vec<i64>,
}

#[derive(Serialize, ToSchema, Debug, PartialEq)]
pub struct Week {
    /// The Monday of the week.
    pub week_start: NaiveDate,
    pub done: i64,
    pub points: f64,
}

/// How long something takes, in days. All `null` when nothing was measured.
#[derive(Serialize, ToSchema, Debug, PartialEq, Default)]
pub struct Spread {
    pub count: i64,
    pub median: Option<f64>,
    /// Eight in ten were finished within this many days.
    pub p85: Option<f64>,
    pub average: Option<f64>,
}

#[derive(Serialize, ToSchema, Debug, PartialEq)]
pub struct Finished {
    pub card_id: Uuid,
    pub key: String,
    pub title: String,
    pub done_on: NaiveDate,
    pub lead_days: f64,
    pub cycle_days: Option<f64>,
}

#[derive(Serialize, ToSchema, Debug, PartialEq)]
pub struct SprintStat {
    pub id: Uuid,
    pub name: String,
    pub state: String,
    pub committed: f64,
    pub done: f64,
    pub issues: i64,
    pub issues_done: i64,
}

#[derive(Serialize, ToSchema, Debug, PartialEq)]
pub struct BurnDay {
    pub date: NaiveDate,
    pub ideal: f64,
    /// `null` for days that have not happened yet.
    pub remaining: Option<f64>,
}

#[derive(Serialize, ToSchema, Debug, PartialEq)]
pub struct Burndown {
    pub sprint_id: Uuid,
    pub name: String,
    pub total: f64,
    pub days: Vec<BurnDay>,
}

#[derive(Serialize, ToSchema, Debug, PartialEq)]
pub struct Metrics {
    pub days: i64,
    pub flow: Vec<FlowDay>,
    pub weeks: Vec<Week>,
    pub lead: Spread,
    pub cycle: Spread,
    /// Issues finished in the window, newest first.
    pub finished: Vec<Finished>,
    pub sprints: Vec<SprintStat>,
    pub burndown: Option<Burndown>,
    /// The names of the board's statuses, left to right: the layers of the cumulative flow.
    pub statuses: Vec<String>,
    /// The cumulative flow: issues per status at the end of each day of the window.
    pub cfd: Vec<CfdDay>,
}

// ---- input ----------------------------------------------------------------------------------

pub struct Item {
    pub id: Uuid,
    pub key: String,
    pub title: String,
    pub created: DateTime<Utc>,
    pub points: Option<f64>,
    pub stage: Uuid,
    pub sprint: Option<Uuid>,
}

pub struct Stage {
    pub id: Uuid,
    pub name: String,
    pub completed: bool,
    /// The first column of the board: moving out of it starts the work.
    pub first: bool,
}

pub struct Move {
    pub card: Uuid,
    pub at: DateTime<Utc>,
    pub to: Uuid,
}

pub struct SprintIn {
    pub id: Uuid,
    pub name: String,
    pub state: String,
    pub starts: Option<DateTime<Utc>>,
    pub ends: Option<DateTime<Utc>>,
    pub created: DateTime<Utc>,
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn days_between(a: DateTime<Utc>, b: DateTime<Utc>) -> f64 {
    round1(((b - a).num_seconds().max(0)) as f64 / 86_400.0)
}

fn spread(mut v: Vec<f64>) -> Spread {
    if v.is_empty() {
        return Spread::default();
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    let median = if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    };
    // Nearest rank.
    let p85 = v[((n as f64 * 0.85).ceil() as usize).clamp(1, n) - 1];
    Spread {
        count: n as i64,
        median: Some(round1(median)),
        p85: Some(round1(p85)),
        average: Some(round1(v.iter().sum::<f64>() / n as f64)),
    }
}

/// Everything on the page, from the recorded facts. Pure, so it can be tested without a database.
pub fn compute(
    items: &[Item],
    stages: &[Stage],
    moves: &[Move],
    sprints: &[SprintIn],
    today: NaiveDate,
    days: i64,
) -> Metrics {
    let stage: HashMap<Uuid, &Stage> = stages.iter().map(|s| (s.id, s)).collect();
    let completed = |id: Uuid| stage.get(&id).is_some_and(|s| s.completed);
    let first = |id: Uuid| stage.get(&id).is_some_and(|s| s.first);

    let mut by_card: HashMap<Uuid, Vec<&Move>> = HashMap::new();
    for m in moves {
        by_card.entry(m.card).or_default().push(m);
    }
    for v in by_card.values_mut() {
        v.sort_by_key(|m| m.at);
    }

    // (finished at, started at) of every issue that is finished now.
    let mut done_at: HashMap<Uuid, (DateTime<Utc>, Option<DateTime<Utc>>)> = HashMap::new();
    for it in items.iter().filter(|i| completed(i.stage)) {
        let mv = by_card.get(&it.id).map(Vec::as_slice).unwrap_or(&[]);
        let finished = mv
            .iter()
            .rev()
            .find(|m| completed(m.to))
            .map_or(it.created, |m| m.at);
        let started = mv.iter().find(|m| !first(m.to)).map(|m| m.at.min(finished));
        done_at.insert(it.id, (finished, started));
    }

    let from = today - Duration::days(days - 1);
    let day_of = |t: DateTime<Utc>| t.date_naive();

    let mut flow: Vec<FlowDay> = (0..days)
        .map(|i| FlowDay {
            date: from + Duration::days(i),
            created: 0,
            done: 0,
            open: 0,
        })
        .collect();
    let len = flow.len();
    let index = |d: NaiveDate| {
        usize::try_from((d - from).num_days())
            .ok()
            .filter(|i| *i < len)
    };
    let mut created_before = 0i64;
    let mut done_before = 0i64;
    for it in items {
        match index(day_of(it.created)) {
            Some(i) => flow[i].created += 1,
            None if day_of(it.created) < from => created_before += 1,
            None => {}
        }
        if let Some((d, _)) = done_at.get(&it.id) {
            match index(day_of(*d)) {
                Some(i) => flow[i].done += 1,
                None if day_of(*d) < from => done_before += 1,
                None => {}
            }
        }
    }
    let mut open = created_before - done_before;
    for d in &mut flow {
        open += d.created - d.done;
        d.open = open.max(0);
    }

    // Weeks, Monday to Sunday, that touch the window.
    let monday = |d: NaiveDate| d - Duration::days(d.weekday().num_days_from_monday() as i64);
    let mut weeks: Vec<Week> = Vec::new();
    let mut w = monday(from);
    while w <= today {
        weeks.push(Week {
            week_start: w,
            done: 0,
            points: 0.0,
        });
        w += Duration::days(7);
    }
    let points_of: HashMap<Uuid, f64> = items
        .iter()
        .map(|i| (i.id, i.points.unwrap_or(0.0)))
        .collect();
    let mut finished: Vec<Finished> = Vec::new();
    let (mut lead, mut cycle) = (Vec::new(), Vec::new());
    for it in items {
        let Some((fin, started)) = done_at.get(&it.id) else {
            continue;
        };
        let d = day_of(*fin);
        if d < from || d > today {
            continue;
        }
        let wk = monday(d);
        if let Some(week) = weeks.iter_mut().find(|x| x.week_start == wk) {
            week.done += 1;
            week.points += points_of[&it.id];
        }
        let l = days_between(it.created, *fin);
        let c = started.map(|s| days_between(s, *fin));
        lead.push(l);
        cycle.extend(c);
        finished.push(Finished {
            card_id: it.id,
            key: it.key.clone(),
            title: it.title.clone(),
            done_on: d,
            lead_days: l,
            cycle_days: c,
        });
    }
    finished.sort_by(|a, b| b.done_on.cmp(&a.done_on).then_with(|| a.key.cmp(&b.key)));
    finished.truncate(MAX_FINISHED);

    // Sprints, oldest first; the last few.
    let mut ordered: Vec<&SprintIn> = sprints.iter().collect();
    ordered.sort_by_key(|s| s.created);
    let stat = |s: &SprintIn| {
        let own: Vec<&Item> = items.iter().filter(|i| i.sprint == Some(s.id)).collect();
        SprintStat {
            id: s.id,
            name: s.name.clone(),
            state: s.state.clone(),
            committed: own.iter().map(|i| i.points.unwrap_or(0.0)).sum(),
            done: own
                .iter()
                .filter(|i| completed(i.stage))
                .map(|i| i.points.unwrap_or(0.0))
                .sum(),
            issues: own.len() as i64,
            issues_done: own.iter().filter(|i| completed(i.stage)).count() as i64,
        }
    };
    let skip = ordered.len().saturating_sub(MAX_SPRINTS);
    let sprint_stats = ordered.iter().skip(skip).map(|s| stat(s)).collect();

    let burndown = sprints.iter().find(|s| s.state == "active").map(|s| {
        let start = day_of(s.starts.unwrap_or(s.created));
        let end = s
            .ends
            .map_or(start + Duration::days(14), day_of)
            .max(start + Duration::days(1));
        let own: Vec<&Item> = items.iter().filter(|i| i.sprint == Some(s.id)).collect();
        let total: f64 = own.iter().map(|i| i.points.unwrap_or(0.0)).sum();
        let span = (end - start).num_days();
        let days = (0..=span)
            .map(|i| {
                let d = start + Duration::days(i);
                BurnDay {
                    date: d,
                    ideal: round1(total * (1.0 - i as f64 / span as f64)),
                    remaining: (d <= today).then(|| {
                        let burnt: f64 = own
                            .iter()
                            .filter(|it| done_at.get(&it.id).is_some_and(|(f, _)| day_of(*f) <= d))
                            .map(|it| it.points.unwrap_or(0.0))
                            .sum();
                        round1(total - burnt)
                    }),
                }
            })
            .collect();
        Burndown {
            sprint_id: s.id,
            name: s.name.clone(),
            total,
            days,
        }
    });

    // Cumulative flow: where every issue stood at the end of each day. Before its first recorded
    // move an issue was in the first status; without any move it is where it is now.
    let order: HashMap<Uuid, usize> = stages.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
    let cfd: Vec<CfdDay> = flow
        .iter()
        .map(|f| {
            let end = (f.date + Duration::days(1))
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc();
            let mut counts = vec![0i64; stages.len()];
            for it in items.iter().filter(|i| i.created < end) {
                let at = match by_card.get(&it.id) {
                    Some(mv) => {
                        let n = mv.partition_point(|m| m.at < end);
                        if n == 0 {
                            stages.first().map(|s| s.id)
                        } else {
                            Some(mv[n - 1].to)
                        }
                    }
                    None => Some(it.stage),
                };
                if let Some(i) = at.and_then(|s| order.get(&s)) {
                    counts[*i] += 1;
                }
            }
            CfdDay {
                date: f.date,
                counts,
            }
        })
        .collect();

    Metrics {
        days,
        flow,
        weeks,
        lead: spread(lead),
        cycle: spread(cycle),
        finished,
        sprints: sprint_stats,
        burndown,
        statuses: stages.iter().map(|s| s.name.clone()).collect(),
        cfd,
    }
}

// ---- endpoint -------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct Window {
    /// How many days back to look: 14 to 365, 90 by default.
    days: Option<i64>,
}

type IssueRow = (
    Uuid,
    String,
    String,
    DateTime<Utc>,
    Option<f64>,
    Uuid,
    Option<Uuid>,
);
type SprintRow = (
    Uuid,
    String,
    String,
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
    DateTime<Utc>,
);

/// Lead time, cycle time, throughput, the flow of issues in and out, sprint velocity and the
/// burndown of the active sprint, for the issues of the board the caller may see.
#[utoipa::path(get, operation_id = "getListMetrics", path = "/lists/{id}/metrics", tag = "reports",
    params(("id" = Uuid, Path), ("days" = Option<i64>, Query, description = "14 to 365, default 90")),
    responses((status = 200, body = Metrics), (status = 404)), security(("bearer" = [])))]
async fn list_metrics(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Query(w): Query<Window>,
) -> ApiResult<Json<Metrics>> {
    let scope = require_list_role(&s.db, user.id, id, Role::Viewer).await?;
    let admin = require_role(&s.db, user.id, scope.project_id, Role::Viewer).await? >= Role::Admin;
    let days = w.days.unwrap_or(90).clamp(14, 365);

    let vis = visible_cards_sql("c", 3, 2);
    let sql = format!(
        "SELECT c.id,
                (SELECT w.key_prefix || '-' || c.number FROM workspaces w WHERE w.id = c.workspace_id),
                COALESCE((SELECT c.data ->> tf.slug FROM fields tf WHERE (tf.card_type_id = c.card_type_id OR tf.card_type_id IS NULL) AND tf.is_title AND tf.deleted_at IS NULL LIMIT 1), ''),
                c.created_at, NULLIF(c.data ->> 'story_points', '')::float8, cl.list_stage_id, cl.sprint_id
           FROM cards c JOIN card_lists cl ON cl.card_id = c.id AND cl.list_id = $1
          WHERE c.deleted_at IS NULL AND {vis}
          ORDER BY c.created_at LIMIT {MAX_ISSUES}"
    );
    let rows: Vec<IssueRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(user.id)
        .bind(admin)
        .fetch_all(&s.db)
        .await?;
    let items: Vec<Item> = rows
        .into_iter()
        .map(|(id, key, title, created, points, stage, sprint)| Item {
            id,
            key,
            title,
            created,
            points,
            stage,
            sprint,
        })
        .collect();

    let st: Vec<(Uuid, bool, String)> = sqlx::query_as(
        "SELECT id, is_completed, name FROM list_stages WHERE list_id = $1 ORDER BY sort_order, name",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    let stages: Vec<Stage> = st
        .iter()
        .enumerate()
        .map(|(i, (sid, completed, name))| Stage {
            id: *sid,
            name: name.clone(),
            completed: *completed,
            first: i == 0,
        })
        .collect();

    let mv: Vec<(Uuid, DateTime<Utc>, Option<String>)> = sqlx::query_as(
        "SELECT h.card_id, h.changed_at, h.to_value #>> '{}' FROM card_history h
          WHERE h.field = 'status' AND h.list_id = $1 ORDER BY h.changed_at",
    )
    .bind(id)
    .fetch_all(&s.db)
    .await?;
    let moves: Vec<Move> = mv
        .into_iter()
        .filter_map(|(card, at, to)| {
            Some(Move {
                card,
                at,
                to: to?.parse().ok()?,
            })
        })
        .collect();

    let sp: Vec<SprintRow> =
        sqlx::query_as(
            "SELECT id, name, state, starts_at, ends_at, created_at FROM sprints WHERE list_id = $1 ORDER BY created_at",
        )
        .bind(id)
        .fetch_all(&s.db)
        .await?;
    let sprints: Vec<SprintIn> = sp
        .into_iter()
        .map(|(id, name, state, starts, ends, created)| SprintIn {
            id,
            name,
            state,
            starts,
            ends,
            created,
        })
        .collect();

    Ok(Json(compute(
        &items,
        &stages,
        &moves,
        &sprints,
        Utc::now().date_naive(),
        days,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: u32, hour: u32) -> DateTime<Utc> {
        NaiveDate::from_ymd_opt(2026, 12, day)
            .unwrap()
            .and_hms_opt(hour, 0, 0)
            .unwrap()
            .and_utc()
    }

    fn setup() -> (Vec<Stage>, [Uuid; 3]) {
        let ids = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
        let stages = vec![
            Stage {
                id: ids[0],
                name: "To do".into(),
                completed: false,
                first: true,
            },
            Stage {
                id: ids[1],
                name: "Doing".into(),
                completed: false,
                first: false,
            },
            Stage {
                id: ids[2],
                name: "Done".into(),
                completed: true,
                first: false,
            },
        ];
        (stages, ids)
    }

    fn item(created: DateTime<Utc>, stage: Uuid, points: f64) -> Item {
        Item {
            id: Uuid::new_v4(),
            key: "A-1".into(),
            title: "t".into(),
            created,
            points: Some(points),
            stage,
            sprint: None,
        }
    }

    #[test]
    fn spread_is_median_p85_and_average() {
        let s = spread(vec![1.0, 2.0, 3.0, 4.0, 10.0]);
        assert_eq!(
            (s.count, s.median, s.p85, s.average),
            (5, Some(3.0), Some(10.0), Some(4.0))
        );
        assert_eq!(spread(vec![]), Spread::default());
        assert_eq!(spread(vec![2.0, 4.0]).median, Some(3.0));
    }

    #[test]
    fn lead_and_cycle_time_count_from_creation_and_from_the_first_move() {
        let (stages, [todo, doing, done]) = setup();
        let a = item(at(1, 9), done, 3.0);
        let moves = vec![
            Move {
                card: a.id,
                at: at(3, 9),
                to: doing,
            },
            Move {
                card: a.id,
                at: at(5, 9),
                to: done,
            },
        ];
        let m = compute(&[a], &stages, &moves, &[], at(10, 0).date_naive(), 30);
        assert_eq!(m.lead.median, Some(4.0));
        assert_eq!(m.cycle.median, Some(2.0));
        assert_eq!(m.finished.len(), 1);
        assert_eq!(m.finished[0].done_on, at(5, 0).date_naive());
        let _ = todo;
    }

    #[test]
    fn a_reopened_issue_counts_only_while_it_is_finished_and_from_its_last_finish() {
        let (stages, [_, doing, done]) = setup();
        let a = item(at(1, 9), done, 1.0);
        let b = item(at(1, 9), doing, 1.0);
        let moves = vec![
            Move {
                card: a.id,
                at: at(2, 9),
                to: done,
            },
            Move {
                card: a.id,
                at: at(3, 9),
                to: doing,
            },
            Move {
                card: a.id,
                at: at(6, 9),
                to: done,
            },
            Move {
                card: b.id,
                at: at(2, 9),
                to: done,
            },
            Move {
                card: b.id,
                at: at(3, 9),
                to: doing,
            },
        ];
        let m = compute(&[a, b], &stages, &moves, &[], at(10, 0).date_naive(), 30);
        assert_eq!(m.finished.len(), 1);
        assert_eq!(m.finished[0].lead_days, 5.0);
    }

    #[test]
    fn flow_counts_what_came_in_what_left_and_what_is_open_each_day() {
        let (stages, [todo, _, done]) = setup();
        let old = item(at(1, 9), todo, 1.0); // before the window
        let a = item(at(8, 9), done, 1.0);
        let b = item(at(9, 9), todo, 1.0);
        let moves = vec![Move {
            card: a.id,
            at: at(9, 15),
            to: done,
        }];
        let m = compute(
            &[old, a, b],
            &stages,
            &moves,
            &[],
            at(10, 0).date_naive(),
            4,
        );
        let by = |d: u32| {
            m.flow
                .iter()
                .find(|f| f.date == at(d, 0).date_naive())
                .unwrap()
        };
        assert_eq!((by(7).created, by(7).open), (0, 1));
        assert_eq!((by(8).created, by(8).open), (1, 2));
        assert_eq!((by(9).created, by(9).done, by(9).open), (1, 1, 2));
        assert_eq!(by(10).open, 2);
    }

    #[test]
    fn weeks_start_on_monday_and_sum_points() {
        let (stages, [_, _, done]) = setup();
        // 2026-12-14 is a Monday.
        let a = item(at(10, 9), done, 5.0);
        let b = item(at(10, 9), done, 2.0);
        let moves = vec![
            Move {
                card: a.id,
                at: at(15, 9),
                to: done,
            },
            Move {
                card: b.id,
                at: at(13, 9),
                to: done,
            },
        ];
        let m = compute(&[a, b], &stages, &moves, &[], at(16, 0).date_naive(), 14);
        let w = m
            .weeks
            .iter()
            .find(|w| w.week_start == at(14, 0).date_naive())
            .unwrap();
        assert_eq!((w.done, w.points), (1, 5.0));
        let before = m
            .weeks
            .iter()
            .find(|w| w.week_start == at(7, 0).date_naive())
            .unwrap();
        assert_eq!((before.done, before.points), (1, 2.0));
    }

    #[test]
    fn sprints_report_committed_and_done_and_the_active_one_burns_down() {
        let (stages, [todo, _, done]) = setup();
        let sprint = Uuid::new_v4();
        let mut a = item(at(1, 9), done, 5.0);
        a.sprint = Some(sprint);
        let mut b = item(at(1, 9), todo, 3.0);
        b.sprint = Some(sprint);
        let moves = vec![Move {
            card: a.id,
            at: at(12, 9),
            to: done,
        }];
        let sp = SprintIn {
            id: sprint,
            name: "S1".into(),
            state: "active".into(),
            starts: Some(at(10, 9)),
            ends: Some(at(14, 9)),
            created: at(9, 9),
        };
        let m = compute(&[a, b], &stages, &moves, &[sp], at(12, 12).date_naive(), 30);
        assert_eq!((m.sprints[0].committed, m.sprints[0].done), (8.0, 5.0));
        let b = m.burndown.unwrap();
        assert_eq!(b.total, 8.0);
        assert_eq!(b.days.len(), 5);
        let rem: Vec<Option<f64>> = b.days.iter().map(|d| d.remaining).collect();
        assert_eq!(rem, vec![Some(8.0), Some(8.0), Some(3.0), None, None]);
        assert_eq!((b.days[0].ideal, b.days[4].ideal), (8.0, 0.0));
    }

    #[test]
    fn the_cumulative_flow_counts_issues_per_status_at_the_end_of_each_day() {
        let (stages, [_, doing, done]) = setup();
        let a = item(at(1, 9), done, 1.0);
        let b = item(at(4, 9), doing, 1.0);
        let moves = vec![
            Move {
                card: a.id,
                at: at(3, 9),
                to: doing,
            },
            Move {
                card: a.id,
                at: at(5, 9),
                to: done,
            },
        ];
        let m = compute(&[a, b], &stages, &moves, &[], at(6, 0).date_naive(), 14);
        assert_eq!(m.statuses, vec!["To do", "Doing", "Done"]);
        let on = |d: u32| {
            &m.cfd
                .iter()
                .find(|x| x.date == at(d, 0).date_naive())
                .unwrap()
                .counts
        };
        // Day 2: the first issue waits in the first status; day 4: one doing, one new
        // issue is already in "Doing"; day 5: the first one is done.
        assert_eq!(on(2), &vec![1, 0, 0]);
        assert_eq!(on(4), &vec![0, 2, 0]);
        assert_eq!(on(5), &vec![0, 1, 1]);
        // Before anything existed there is nothing.
        assert_eq!(m.cfd[0].counts.iter().sum::<i64>(), 0);
    }
}
