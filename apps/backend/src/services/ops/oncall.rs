//! Who is on call: pure computation over a schedule's rotations and overrides, so it can be
//! tested without a database.
//!
//! A rotation hands over every `length` from `starts_at` on, to its participants in turn. Several
//! rotations of one schedule are on call side by side (a primary and a secondary, say). An override
//! replaces all of them while it lasts.

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Rotation {
    pub starts_at: DateTime<Utc>,
    pub ends_at: Option<DateTime<Utc>>,
    pub length_minutes: i64,
    pub participants: Vec<Uuid>,
}

#[derive(Debug, Clone)]
pub struct Override {
    pub user_id: Uuid,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
}

impl Rotation {
    fn active(&self, t: DateTime<Utc>) -> bool {
        t >= self.starts_at
            && self.ends_at.is_none_or(|e| t < e)
            && !self.participants.is_empty()
            && self.length_minutes > 0
    }

    /// The participant whose turn covers `t`.
    pub fn at(&self, t: DateTime<Utc>) -> Option<Uuid> {
        if !self.active(t) {
            return None;
        }
        let turn = (t - self.starts_at).num_minutes() / self.length_minutes;
        let i = usize::try_from(turn).ok()? % self.participants.len();
        Some(self.participants[i])
    }

    /// The first handover after `t` (start, a turn's end, or the rotation's end).
    fn next_boundary(&self, t: DateTime<Utc>) -> Option<DateTime<Utc>> {
        if t < self.starts_at {
            return Some(self.starts_at);
        }
        if self.ends_at.is_some_and(|e| t >= e) {
            return None;
        }
        let len = Duration::minutes(self.length_minutes);
        let turns = (t - self.starts_at).num_minutes() / self.length_minutes + 1;
        let next = self.starts_at + len * i32::try_from(turns).ok()?;
        Some(match self.ends_at {
            Some(e) if e < next => e,
            _ => next,
        })
    }
}

/// Everyone on call at `t`, without duplicates, in rotation order.
pub fn on_call_at(rotations: &[Rotation], overrides: &[Override], t: DateTime<Utc>) -> Vec<Uuid> {
    let mut out: Vec<Uuid> = overrides
        .iter()
        .filter(|o| o.starts_at <= t && t < o.ends_at)
        .map(|o| o.user_id)
        .collect();
    if out.is_empty() {
        out = rotations.iter().filter_map(|r| r.at(t)).collect();
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|u| seen.insert(*u));
    out
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct Shift {
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub user_ids: Vec<Uuid>,
    /// Somebody stands in through an override.
    pub overridden: bool,
}

/// Most shifts returned for one range, so a one-hour rotation over months cannot blow up a request.
pub const MAX_SHIFTS: usize = 2000;

/// Who is on call over `[from, to)`, as consecutive shifts (adjacent equal ones merged). Gaps
/// with nobody on call are shifts with no users.
pub fn timeline(
    rotations: &[Rotation],
    overrides: &[Override],
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Vec<Shift> {
    let mut out: Vec<Shift> = vec![];
    let mut t = from;
    while t < to && out.len() < MAX_SHIFTS {
        // The next moment anything may change.
        let mut next = to;
        for r in rotations {
            if let Some(b) = r.next_boundary(t) {
                next = next.min(b);
            }
        }
        for o in overrides {
            for b in [o.starts_at, o.ends_at] {
                if b > t {
                    next = next.min(b);
                }
            }
        }
        let users = on_call_at(rotations, overrides, t);
        let overridden = overrides.iter().any(|o| o.starts_at <= t && t < o.ends_at);
        match out.last_mut() {
            Some(last) if last.user_ids == users && last.overridden == overridden => {
                last.ends_at = next;
            }
            _ => out.push(Shift {
                starts_at: t,
                ends_at: next,
                user_ids: users,
                overridden,
            }),
        }
        t = next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(h: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 7, 0, 0, 0).unwrap() + Duration::hours(h)
    }

    #[test]
    fn turns_go_round() {
        let (a, b, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let r = Rotation {
            starts_at: at(0),
            ends_at: None,
            length_minutes: 24 * 60,
            participants: vec![a, b, c],
        };
        assert_eq!(r.at(at(-1)), None);
        assert_eq!(r.at(at(0)), Some(a));
        assert_eq!(r.at(at(23)), Some(a));
        assert_eq!(r.at(at(24)), Some(b));
        assert_eq!(r.at(at(72)), Some(a));
        let ended = Rotation {
            ends_at: Some(at(30)),
            ..r.clone()
        };
        assert_eq!(ended.at(at(29)), Some(b));
        assert_eq!(ended.at(at(30)), None);
    }

    #[test]
    fn overrides_win_and_rotations_stack() {
        let (a, b, x) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let primary = Rotation {
            starts_at: at(0),
            ends_at: None,
            length_minutes: 7 * 24 * 60,
            participants: vec![a],
        };
        let secondary = Rotation {
            participants: vec![b, a],
            ..primary.clone()
        };
        let o = Override {
            user_id: x,
            starts_at: at(10),
            ends_at: at(12),
        };
        assert_eq!(
            on_call_at(&[primary.clone(), secondary.clone()], &[], at(1)),
            vec![a, b]
        );
        assert_eq!(
            on_call_at(
                &[primary.clone(), secondary.clone()],
                std::slice::from_ref(&o),
                at(11)
            ),
            vec![x]
        );
        // Week two of the secondary: `a` twice, once in the answer.
        assert_eq!(
            on_call_at(&[primary, secondary], &[], at(24 * 7 + 1)),
            vec![a]
        );
    }

    #[test]
    fn the_timeline_merges_and_marks_overrides() {
        let (a, b, x) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let r = Rotation {
            starts_at: at(0),
            ends_at: None,
            length_minutes: 12 * 60,
            participants: vec![a, b],
        };
        let o = Override {
            user_id: x,
            starts_at: at(14),
            ends_at: at(16),
        };
        let shifts = timeline(&[r], &[o], at(-2), at(24));
        let got: Vec<(i64, i64, Vec<Uuid>, bool)> = shifts
            .iter()
            .map(|s| {
                (
                    (s.starts_at - at(0)).num_hours(),
                    (s.ends_at - at(0)).num_hours(),
                    s.user_ids.clone(),
                    s.overridden,
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                (-2, 0, vec![], false),
                (0, 12, vec![a], false),
                (12, 14, vec![b], false),
                (14, 16, vec![x], true),
                (16, 24, vec![b], false),
            ]
        );
    }

    #[test]
    fn the_timeline_is_bounded() {
        let r = Rotation {
            starts_at: at(0),
            ends_at: None,
            length_minutes: 60,
            participants: vec![Uuid::new_v4(), Uuid::new_v4()],
        };
        assert_eq!(timeline(&[r], &[], at(0), at(24 * 365)).len(), MAX_SHIFTS);
    }
}
