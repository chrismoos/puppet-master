//! Which sidebar rows a single bucket folds under its "older" toggle,
//! mirroring the web dashboard's `sidebarScope.ts`.

use pm_protocol::domain::{Session, SessionState};

/// How long an idle session goes untouched before a bucket may fold it under Older.
pub const STALE_IDLE_MS: i64 = super::format::MS_PER_DAY;
/// A bucket keeps at least this many rows showing, topping up with its most recent older ones.
pub const RECENT_ROW_MINIMUM: usize = 5;

fn ended(session: &Session) -> bool {
    matches!(session.state, SessionState::Exited | SessionState::Failed)
}

fn last_active_at(session: &Session) -> i64 {
    let last = if ended(session) {
        session.ended_at_unix_ms.unwrap_or(0)
    } else {
        session.last_activity_at_unix_ms
    };
    if last != 0 {
        last
    } else {
        session.created_at_unix_ms
    }
}

/// True when every session in the row is idle or ended and none has been
/// active for a day. A row holding the selected session is never stale, so
/// the sidebar keeps showing what the main pane does.
pub fn is_stale_row(members: &[&Session], now: i64, selected: Option<u64>) -> bool {
    members.iter().all(|session| {
        if Some(session.id) == selected {
            return false;
        }
        if !ended(session) && session.state != SessionState::Idle {
            return false;
        }
        now - last_active_at(session) >= STALE_IDLE_MS
    })
}

/// Indexes of the rows a bucket folds under Older, in listed order: stale
/// rows, less the most recent of them needed to keep `RECENT_ROW_MINIMUM`
/// rows showing.
pub fn older_rows<'s, T: 's>(
    rows: &'s [T],
    members: impl Fn(&'s T) -> Vec<&'s Session>,
    now: i64,
    selected: Option<u64>,
) -> Vec<usize> {
    let stale: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| is_stale_row(&members(row), now, selected))
        .map(|(index, _)| index)
        .collect();
    let top_up = RECENT_ROW_MINIMUM.saturating_sub(rows.len() - stale.len());
    let row_at = |index: usize| {
        members(&rows[index])
            .into_iter()
            .map(last_active_at)
            .max()
            .unwrap_or(i64::MIN)
    };
    let mut recent = stale.clone();
    recent.sort_by_key(|index| std::cmp::Reverse(row_at(*index)));
    let kept: std::collections::HashSet<usize> = recent.into_iter().take(top_up).collect();
    stale
        .into_iter()
        .filter(|index| !kept.contains(index))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::session_status::test_session;

    const NOW: i64 = 100 * STALE_IDLE_MS;
    const MINUTE_MS: i64 = 60_000;

    fn idle_since(id: u64, at: i64) -> Session {
        let mut session = test_session(id, SessionState::Idle);
        session.last_activity_at_unix_ms = at;
        session
    }

    fn single(sessions: &[Session]) -> Vec<usize> {
        older_rows(sessions, |session| vec![session], NOW, None)
    }

    fn padded(mut stale: Vec<Session>) -> Vec<Session> {
        let first = stale.len() as u64;
        stale.extend(
            (0..RECENT_ROW_MINIMUM as u64).map(|offset| idle_since(first + offset + 1, NOW)),
        );
        stale
    }

    #[test]
    fn idle_for_a_day_folds_and_idle_for_less_does_not() {
        let rows = padded(vec![
            idle_since(1, NOW - STALE_IDLE_MS),
            idle_since(2, NOW - STALE_IDLE_MS + MINUTE_MS),
        ]);
        assert_eq!(single(&rows), vec![0]);
    }

    #[test]
    fn working_and_waiting_sessions_never_fold() {
        let mut working = test_session(1, SessionState::Working);
        working.last_activity_at_unix_ms = NOW - 3 * STALE_IDLE_MS;
        let mut needs = test_session(2, SessionState::NeedsInput);
        needs.last_activity_at_unix_ms = NOW - 3 * STALE_IDLE_MS;
        assert!(!is_stale_row(&[&working], NOW, None));
        assert!(!is_stale_row(&[&needs], NOW, None));
        assert!(single(&padded(vec![working, needs])).is_empty());
    }

    #[test]
    fn a_row_folds_only_when_every_member_is_stale() {
        let old = idle_since(1, NOW - 2 * STALE_IDLE_MS);
        let mut busy = test_session(2, SessionState::Working);
        busy.last_activity_at_unix_ms = NOW - 2 * STALE_IDLE_MS;
        assert!(is_stale_row(&[&old], NOW, None));
        assert!(!is_stale_row(&[&old, &busy], NOW, None));
    }

    #[test]
    fn the_selected_row_never_folds() {
        let rows = padded(vec![
            idle_since(1, NOW - 2 * STALE_IDLE_MS),
            idle_since(2, NOW - 2 * STALE_IDLE_MS),
        ]);
        assert_eq!(
            older_rows(&rows, |session| vec![session], NOW, Some(1)),
            vec![1]
        );
    }

    #[test]
    fn ended_sessions_age_from_when_they_ended() {
        let mut recently_ended = test_session(1, SessionState::Exited);
        recently_ended.last_activity_at_unix_ms = NOW - 5 * STALE_IDLE_MS;
        recently_ended.ended_at_unix_ms = Some(NOW - MINUTE_MS);
        let mut long_failed = test_session(2, SessionState::Failed);
        long_failed.last_activity_at_unix_ms = NOW - MINUTE_MS;
        long_failed.ended_at_unix_ms = Some(NOW - 2 * STALE_IDLE_MS);
        assert!(!is_stale_row(&[&recently_ended], NOW, None));
        assert!(is_stale_row(&[&long_failed], NOW, None));
    }

    #[test]
    fn a_session_with_no_activity_clock_ages_from_creation() {
        let mut fresh = test_session(1, SessionState::Idle);
        fresh.created_at_unix_ms = NOW - MINUTE_MS;
        let mut old = test_session(2, SessionState::Idle);
        old.created_at_unix_ms = NOW - 2 * STALE_IDLE_MS;
        assert!(!is_stale_row(&[&fresh], NOW, None));
        assert!(is_stale_row(&[&old], NOW, None));
    }

    #[test]
    fn the_minimum_keeps_the_most_recent_stale_rows_showing() {
        let day = STALE_IDLE_MS;
        let rows = vec![
            idle_since(1, NOW - 9 * day),
            idle_since(2, NOW - 2 * day),
            idle_since(3, NOW - 7 * day),
            idle_since(4, NOW),
            idle_since(5, NOW - 3 * day),
            idle_since(6, NOW - 8 * day),
            idle_since(7, NOW - 4 * day),
        ];
        assert_eq!(single(&rows), vec![0, 5]);
    }

    #[test]
    fn a_short_list_folds_nothing() {
        let rows: Vec<_> = (1..=RECENT_ROW_MINIMUM as u64)
            .map(|id| idle_since(id, NOW - 3 * STALE_IDLE_MS))
            .collect();
        assert!(single(&rows).is_empty());
    }
}
