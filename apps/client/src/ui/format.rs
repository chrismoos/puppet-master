use chrono::{Local, TimeZone};
use pm_protocol::domain::{Session, SessionState};

const MS_PER_SECOND: i64 = 1_000;
const SECONDS_PER_MINUTE: i64 = 60;
const MINUTES_PER_HOUR: i64 = 60;
const HOURS_PER_DAY: i64 = 24;
pub const MS_PER_DAY: i64 = MS_PER_SECOND * SECONDS_PER_MINUTE * MINUTES_PER_HOUR * HOURS_PER_DAY;

pub fn ago(ms: i64) -> String {
    let seconds = ms.max(0) / MS_PER_SECOND;
    if seconds < SECONDS_PER_MINUTE {
        return format!("{seconds}s");
    }
    let minutes = seconds / SECONDS_PER_MINUTE;
    if minutes < MINUTES_PER_HOUR {
        return format!("{minutes}m");
    }
    let hours = minutes / MINUTES_PER_HOUR;
    if hours < HOURS_PER_DAY {
        return format!("{hours}h");
    }
    format!("{}d", hours / HOURS_PER_DAY)
}
pub fn relative(ms: i64) -> String {
    let minutes = ms.max(0) / (MS_PER_SECOND * SECONDS_PER_MINUTE);
    if minutes == 0 {
        "just now".into()
    } else if minutes < MINUTES_PER_HOUR {
        format!("{minutes} min ago")
    } else if minutes < MINUTES_PER_HOUR * HOURS_PER_DAY {
        format!("{} h ago", minutes / MINUTES_PER_HOUR)
    } else {
        format!("{} d ago", minutes / (MINUTES_PER_HOUR * HOURS_PER_DAY))
    }
}
pub fn duration(ms: i64) -> String {
    let seconds = ms.max(0) / MS_PER_SECOND;
    let minutes = seconds / SECONDS_PER_MINUTE;
    let hours = minutes / MINUTES_PER_HOUR;
    let days = hours / HOURS_PER_DAY;
    if days > 0 {
        format!("{days}d {}h", hours % HOURS_PER_DAY)
    } else if hours > 0 {
        format!("{hours}h {:02}m", minutes % MINUTES_PER_HOUR)
    } else if minutes > 0 {
        format!("{minutes}m {:02}s", seconds % SECONDS_PER_MINUTE)
    } else {
        format!("{seconds}s")
    }
}
pub fn activity(session: &Session, now: i64) -> String {
    if session.ended_at_unix_ms.is_some() || !session.state.is_live() {
        let verb = if session.state == SessionState::Failed {
            "failed"
        } else {
            "ended"
        };
        let ended = session.ended_at_unix_ms.unwrap_or(now);
        return format!("{verb} · {} ago", ago(now - ended));
    }
    if session.last_activity_at_unix_ms == 0 {
        return "unknown".into();
    }
    let ms = now - session.last_activity_at_unix_ms;
    if ms < 10 * MS_PER_SECOND {
        "now".into()
    } else {
        ago(ms)
    }
}
/// The session's headline when it says more than its displayed name.
pub fn status_line(session: &Session) -> String {
    let headline = session.headline.trim();
    if headline.is_empty() || headline == session.display_name() {
        String::new()
    } else {
        headline.to_owned()
    }
}

pub fn elapsed(session: &Session, now: i64) -> String {
    duration(session.ended_at_unix_ms.unwrap_or(now) - session.created_at_unix_ms)
}
pub fn day(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|at| at.format("%b %-d, %Y").to_string())
        .unwrap_or_else(|| "unknown".into())
}
pub fn timestamp(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|at| at.format("%b %-d, %Y, %-I:%M:%S %p %Z").to_string())
        .unwrap_or_else(|| "unknown".into())
}
const RECENCY_BUCKET_MS: i64 = 60_000;

fn salience_rank(state: SessionState) -> u8 {
    match state {
        SessionState::NeedsInput => 0,
        SessionState::Exited | SessionState::Failed => 2,
        _ => 1,
    }
}

/// The minute of the activity the row shows, so the list never disagrees with its own labels.
fn recency_bucket(session: &Session) -> i64 {
    let shown = if session.ended_at_unix_ms.is_some() || !session.state.is_live() {
        session.ended_at_unix_ms.unwrap_or(0)
    } else {
        session.last_activity_at_unix_ms
    };
    let at = if shown == 0 {
        session.created_at_unix_ms
    } else {
        shown
    };
    at.div_euclid(RECENCY_BUCKET_MS)
}

/// The sidebar order: needs-input first, ended last, then newest activity by the minute.
pub fn by_salience(a: &Session, b: &Session) -> std::cmp::Ordering {
    salience_rank(a.state)
        .cmp(&salience_rank(b.state))
        .then_with(|| recency_bucket(b).cmp(&recency_bucket(a)))
        .then_with(|| b.created_at_unix_ms.cmp(&a.created_at_unix_ms))
}

#[cfg(test)]
mod tests {
    #[test]
    fn coarse_activity_and_elapsed_clocks_keep_distinct_contracts() {
        assert_eq!(super::ago(-1), "0s");
        assert_eq!(super::ago(59_999), "59s");
        assert_eq!(super::ago(60_000), "1m");
        assert_eq!(super::duration(3_723_000), "1h 02m");
        assert_eq!(super::duration(90_000_000), "1d 1h");
        assert_eq!(super::relative(59_999), "just now");
        assert_eq!(super::relative(60_000), "1 min ago");
    }

    #[test]
    fn ended_rows_say_how_long_ago_they_ended() {
        use crate::ui::session_status::test_session;
        use pm_protocol::domain::SessionState;
        let mut failed = test_session(1, SessionState::Failed);
        failed.ended_at_unix_ms = Some(1_000_000);
        assert_eq!(
            super::activity(&failed, 1_000_000 + 7_200_000),
            "failed · 2h ago"
        );
        let mut exited = test_session(2, SessionState::Exited);
        exited.ended_at_unix_ms = Some(1_000_000);
        assert_eq!(
            super::activity(&exited, 1_000_000 + 180_000),
            "ended · 3m ago"
        );
    }

    #[test]
    fn salience_puts_needs_input_first_ended_last_and_ties_newest_created() {
        use crate::ui::session_status::test_session;
        use pm_protocol::domain::SessionState;
        let at = |id, state, activity: i64, created: i64| {
            let mut session = test_session(id, state);
            session.last_activity_at_unix_ms = activity;
            session.created_at_unix_ms = created;
            session
        };
        let mut ended = at(1, SessionState::Exited, 0, 0);
        ended.ended_at_unix_ms = Some(10 * 60_000);
        let mut sessions = vec![
            ended,
            at(2, SessionState::Idle, 5 * 60_000, 1),
            at(3, SessionState::Working, 5 * 60_000 + 30_000, 2),
            at(4, SessionState::NeedsInput, 0, 3),
            at(5, SessionState::Idle, 9 * 60_000, 0),
        ];
        sessions.sort_by(super::by_salience);
        let order: Vec<_> = sessions.iter().map(|s| s.id).collect();
        assert_eq!(order, vec![4, 5, 3, 2, 1]);
    }
}

pub fn report_text(text: &str) -> String {
    let mut parts = text.split('&');
    let mut result = String::with_capacity(text.len());
    result.push_str(parts.next().unwrap_or_default());
    for part in parts {
        if let Some((entity, tail)) = part.split_once(';') {
            let entity = entity.to_ascii_lowercase();
            let decoded = match entity.as_str() {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some(char::from(39)),
                "nbsp" => Some(' '),
                "mdash" => Some('—'),
                "ndash" => Some('–'),
                "hellip" => Some('…'),
                "lsquo" => Some('‘'),
                "rsquo" => Some('’'),
                "ldquo" => Some('“'),
                "rdquo" => Some('”'),
                "copy" => Some('©'),
                "reg" => Some('®'),
                "trade" => Some('™'),
                number => {
                    let number = if let Some(hex) = number.strip_prefix("#x") {
                        (!hex.is_empty() && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
                            .then(|| u32::from_str_radix(hex, 16).ok())
                            .flatten()
                    } else {
                        number
                            .strip_prefix('#')
                            .filter(|decimal| decimal.bytes().all(|byte| byte.is_ascii_digit()))
                            .and_then(|decimal| decimal.parse().ok())
                    };
                    number.filter(|code| *code != 0).and_then(char::from_u32)
                }
            };
            if let Some(decoded) = decoded {
                result.push(decoded);
                result.push_str(tail);
                continue;
            }
        }
        result.push('&');
        result.push_str(part);
    }
    result
}

#[cfg(test)]
mod report_tests {
    #[test]
    fn report_text_decodes_once_and_preserves_unknown_or_invalid_entities() {
        assert_eq!(
            super::report_text("a &amp; b &#x1F680; &LT; &amp;lt;"),
            "a & b 🚀 < &lt;"
        );
        assert_eq!(
            super::report_text("&invalid; &#0; &#xD800; &#x+31; A&B"),
            "&invalid; &#0; &#xD800; &#x+31; A&B"
        );
    }
}
