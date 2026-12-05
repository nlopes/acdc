//! Review status of an SDR that is still a merge request.

use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::MergeRequest;

/// Length of the standard review window, in days.
pub const REVIEW_WINDOW_DAYS: i64 = 14;
/// The longest review period the process allows, in days. Reported against, not enforced.
pub const MAX_REVIEW_PERIOD_DAYS: i64 = 28;

const OPENED_PREFIX: &str = "review window opened:";

/// The days a review window runs, from opening to *Merge after* (UTC dates).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub opened: NaiveDate,
    pub closes: NaiveDate,
}

impl Window {
    /// Whole days until the window closes; never negative.
    #[must_use]
    pub fn days_left(self, today: NaiveDate) -> i64 {
        (self.closes - today).num_days().max(0)
    }

    /// Fraction of the window elapsed, clamped to `0.0..=1.0`.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn progress(self, today: NaiveDate) -> f64 {
        let total = (self.closes - self.opened).num_days();
        if total <= 0 {
            return if today >= self.closes { 1.0 } else { 0.0 };
        }
        let elapsed = (today - self.opened).num_days();
        (elapsed as f64 / total as f64).clamp(0.0, 1.0)
    }

    /// Whether the window is longer than the standard 14 days.
    #[must_use]
    pub fn is_extended(self) -> bool {
        (self.closes - self.opened).num_days() > REVIEW_WINDOW_DAYS
    }
}

/// Where an SDR stands in review.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    BeingWritten,
    Submitted,
    InReview(Window),
    Blocked(Window),
    WindowClosed(Window),
    Accepted { merged_on: NaiveDate },
}

/// The date on a whole `Review window opened: YYYY-MM-DD` line, case-insensitive.
#[must_use]
pub fn opened_from_description(description: &str) -> Option<NaiveDate> {
    description.split('\n').find_map(|line| {
        let line = line.trim_start();
        let head = line.get(..OPENED_PREFIX.len())?;
        if !head.eq_ignore_ascii_case(OPENED_PREFIX) {
            return None;
        }
        let date = line[OPENED_PREFIX.len()..].trim();
        let b = date.as_bytes();
        let shaped = b.len() == 10
            && b.iter().enumerate().all(|(i, c)| {
                if i == 4 || i == 7 {
                    *c == b'-'
                } else {
                    c.is_ascii_digit()
                }
            });
        if shaped {
            NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()
        } else {
            None
        }
    })
}

/// Computes the status of an open merge request as of `today` (UTC).
#[must_use]
pub fn review_status(mr: &MergeRequest, today: NaiveDate) -> Status {
    if mr.draft {
        return Status::BeingWritten;
    }
    let Some(merge_after) = mr.merge_after else {
        return Status::Submitted;
    };
    let closes = merge_after.date_naive();
    let opened = mr
        .description
        .as_deref()
        .and_then(opened_from_description)
        .unwrap_or(closes - Duration::days(REVIEW_WINDOW_DAYS));
    let window = Window { opened, closes };
    if !mr.blocking_discussions_resolved {
        Status::Blocked(window)
    } else if today <= closes {
        Status::InReview(window)
    } else {
        Status::WindowClosed(window)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
mod tests {
    use chrono::{DateTime, NaiveDate};

    use super::{Status, Window, opened_from_description, review_status};
    use crate::MergeRequest;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn recorded(iid: u64) -> MergeRequest {
        let all: Vec<MergeRequest> =
            serde_json::from_str(include_str!("../tests/fixtures/gitlab/merge_requests.json"))
                .unwrap();
        all.into_iter().find(|m| m.iid == iid).unwrap()
    }

    #[test]
    fn recorded_statuses_on_3_december() {
        let today = d(2026, 12, 3);
        let Status::InReview(w) = review_status(&recorded(61), today) else {
            panic!("expected InReview");
        };
        assert_eq!(
            w,
            Window {
                opened: d(2026, 11, 24),
                closes: d(2026, 12, 8)
            }
        );
        assert_eq!(w.days_left(today), 5);
        assert_eq!(review_status(&recorded(65), today), Status::Submitted);
        assert_eq!(review_status(&recorded(11), today), Status::BeingWritten);
    }

    #[test]
    fn blocked_and_closed_windows() {
        let mut mr = recorded(61);
        mr.blocking_discussions_resolved = false;
        assert!(matches!(
            review_status(&mr, d(2026, 12, 3)),
            Status::Blocked(_)
        ));

        let late = d(2026, 12, 9);
        let Status::Blocked(w) = review_status(&mr, late) else {
            panic!("expected Blocked");
        };
        assert!((w.progress(late) - 1.0).abs() < f64::EPSILON);

        mr.blocking_discussions_resolved = true;
        let Status::WindowClosed(w) = review_status(&mr, late) else {
            panic!("expected WindowClosed");
        };
        assert_eq!(w.days_left(late), 0);
    }

    #[test]
    fn extended_window() {
        let mut mr = recorded(61);
        mr.description = Some("Intro\nReview window opened: 2026-11-01\n".to_string());
        mr.merge_after = Some(
            DateTime::parse_from_rfc3339("2026-12-08T12:00:00Z")
                .unwrap()
                .to_utc(),
        );
        let Status::InReview(w) = review_status(&mr, d(2026, 12, 3)) else {
            panic!("expected InReview");
        };
        assert!(w.is_extended());
        assert_eq!(w.opened, d(2026, 11, 1));
    }

    #[test]
    fn missing_opened_line_draws_the_last_14_days() {
        let mut mr = recorded(61);
        mr.description = None;
        let Status::InReview(w) = review_status(&mr, d(2026, 12, 3)) else {
            panic!("expected InReview");
        };
        assert_eq!(w.opened, d(2026, 11, 24));
        assert!(!w.is_extended());
    }

    #[test]
    fn opened_line_variants() {
        assert_eq!(
            opened_from_description("a\r\nReview window opened: 2026-11-11\r\nb"),
            Some(d(2026, 11, 11))
        );
        assert_eq!(
            opened_from_description("review window opened:2026-11-11"),
            Some(d(2026, 11, 11))
        );
        assert_eq!(
            opened_from_description("Review window opened: 11/11/2026"),
            None
        );
        assert_eq!(
            opened_from_description("Review window opened: 2026-11-11 (moved)"),
            None
        );
    }

    #[test]
    fn opened_line_whitespace_variants() {
        assert_eq!(
            opened_from_description("  Review window opened: 2026-11-11  "),
            Some(d(2026, 11, 11))
        );
        assert_eq!(
            opened_from_description("\tReview window opened:\t2026-11-11\t\r\n"),
            Some(d(2026, 11, 11))
        );
        assert_eq!(
            opened_from_description("Review window opened: 2026-11-11x"),
            None
        );
    }

    #[test]
    fn progress_is_clamped() {
        let w = Window {
            opened: d(2026, 11, 24),
            closes: d(2026, 12, 8),
        };
        assert!(w.progress(d(2026, 11, 1)).abs() < f64::EPSILON);
        assert!((w.progress(d(2026, 12, 20)) - 1.0).abs() < f64::EPSILON);
        assert!((w.progress(d(2026, 12, 1)) - 0.5).abs() < f64::EPSILON);
    }
}
