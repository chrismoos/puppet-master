use pm_protocol::domain::{ClientMsg, Session};
use prost::Message;
use std::collections::{HashMap, HashSet};

const DEBOUNCE_MS: u32 = 250;
pub const PAGE_LIMIT: u32 = 50;
pub const SWITCHER_SESSION_LIMIT: usize = 8;

const SHOW_ENDED_FILE: &str = "client-show-ended";
const SHOW_ENDED_KEY: &str = "pm.showEnded";

fn show_ended_preference(value: Option<&str>) -> bool {
    value.is_none_or(|value| value == "1")
}

pub fn load_show_ended() -> bool {
    show_ended_preference(
        super::local_preferences::read(SHOW_ENDED_FILE, SHOW_ENDED_KEY).as_deref(),
    )
}

pub fn save_show_ended(show: bool) {
    super::local_preferences::write(
        SHOW_ENDED_FILE,
        SHOW_ENDED_KEY,
        if show { "1" } else { "0" },
    );
}

#[derive(Default)]
pub struct Search {
    pub pending: Option<u64>,
    pub debounce: Option<u64>,
    pub superseded: HashSet<u64>,
    ranks: HashMap<u64, usize>,
    pub added: HashSet<u64>,
    pub cursor: String,
    pub total: Option<u64>,
    pub error: Option<String>,
}

impl Search {
    pub fn record(&mut self, id: u64) {
        let rank = self.ranks.len();
        self.ranks.entry(id).or_insert(rank);
    }

    pub fn has_results(&self) -> bool {
        !self.ranks.is_empty()
    }

    pub fn exhausted_total(&self) -> Option<u64> {
        self.total.filter(|total| {
            *total > 0 && self.cursor.is_empty() && self.pending.is_none() && self.error.is_none()
        })
    }

    pub fn rank(&self, id: u64) -> Option<usize> {
        self.ranks.get(&id).copied()
    }
}

pub fn show_all_label(total: Option<u64>) -> String {
    match total {
        Some(1) => "Show all 1 result".into(),
        Some(total) if total > 1 => format!("Show all {total} results"),
        _ => "Show all results".into(),
    }
}

pub fn result_summary(query: &str, total: u64) -> String {
    match total {
        0 => format!("no matches for “{query}”"),
        1 => format!("1 result for “{query}”"),
        total => format!("{total} results for “{query}”"),
    }
}

pub fn page_command(query: &str, show_ended: bool, cursor: String) -> Option<ClientMsg> {
    if !query.is_empty() {
        Some(ClientMsg::SearchSessions {
            query: query.into(),
            cursor,
            limit: PAGE_LIMIT,
        })
    } else if show_ended {
        Some(ClientMsg::ListEndedSessions {
            cursor,
            limit: PAGE_LIMIT,
        })
    } else {
        None
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    AllBuckets,
    NeedsYou,
    Bucket(u64),
    Session(u64),
    AllResults,
}

impl Choice {
    pub fn id(self) -> iced::advanced::widget::Id {
        match self {
            Self::NeedsYou => "session-search-needs".into(),
            Self::AllBuckets => "session-search-buckets".into(),
            Self::Bucket(id) => format!("session-search-bucket-{id}").into(),
            Self::Session(id) => result_id(id),
            Self::AllResults => ALL_RESULTS_ID.into(),
        }
    }
}

pub fn choice_counts(
    choice: Choice,
    buckets: &HashMap<u64, super::session_status::Tally>,
) -> Option<(usize, Option<usize>)> {
    match choice {
        Choice::AllBuckets => Some((0, Some(buckets.values().map(|tally| tally.live).sum()))),
        Choice::NeedsYou => Some((buckets.values().map(|tally| tally.needs).sum(), None)),
        Choice::Bucket(id) => {
            let tally = buckets.get(&id).copied().unwrap_or_default();
            Some((tally.needs, Some(tally.live)))
        }
        Choice::Session(_) | Choice::AllResults => None,
    }
}

pub const SCROLL_ID: &str = "session-search-scroll";
pub const ALL_RESULTS_ID: &str = "session-search-all";

pub fn result_id(session: u64) -> iced::advanced::widget::Id {
    iced::advanced::widget::Id::from(format!("session-search-result-{session}"))
}

pub fn reveal_choice(choice: Choice) -> iced::Task<crate::Message> {
    super::scroll_reveal::reveal(SCROLL_ID, choice.id())
}

pub fn navigate(current: usize, count: usize, backwards: bool) -> usize {
    if count == 0 {
        0
    } else if backwards {
        (current.min(count - 1) + count - 1) % count
    } else {
        (current.min(count - 1) + 1) % count
    }
}

pub async fn debounce() {
    #[cfg(not(target_arch = "wasm32"))]
    tokio::time::sleep(std::time::Duration::from_millis(DEBOUNCE_MS.into())).await;
    #[cfg(target_arch = "wasm32")]
    gloo_timers::future::TimeoutFuture::new(DEBOUNCE_MS).await;
}

pub fn decode(bytes: &[u8]) -> Result<(Vec<Session>, String, u64), String> {
    let page = pm_protocol::wire::SessionPage::decode(bytes).map_err(|error| error.to_string())?;
    let sessions = page
        .sessions
        .into_iter()
        .map(Session::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    Ok((sessions, page.next_cursor, page.total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switcher_counts_use_bucket_totals_for_scope_choices_only() {
        use super::super::session_status::Tally;
        let buckets = HashMap::from([
            (
                1,
                Tally {
                    live: 4,
                    needs: 2,
                    ..Default::default()
                },
            ),
            (
                2,
                Tally {
                    live: 3,
                    needs: 1,
                    ..Default::default()
                },
            ),
        ]);
        assert_eq!(
            choice_counts(Choice::AllBuckets, &buckets),
            Some((0, Some(7)))
        );
        assert_eq!(choice_counts(Choice::NeedsYou, &buckets), Some((3, None)));
        assert_eq!(
            choice_counts(Choice::Bucket(2), &buckets),
            Some((1, Some(3)))
        );
        assert_eq!(
            choice_counts(Choice::Bucket(3), &buckets),
            Some((0, Some(0)))
        );
        assert_eq!(choice_counts(Choice::Session(2), &buckets), None);
    }
    #[test]
    fn show_all_names_the_total_instead_of_the_preview_size() {
        assert_eq!(show_all_label(Some(1)), "Show all 1 result");
        assert_eq!(show_all_label(Some(82)), "Show all 82 results");
        assert_eq!(show_all_label(None), "Show all results");
    }
    #[test]
    fn show_ended_uses_the_dashboard_default_and_storage_values() {
        assert!(show_ended_preference(None));
        assert!(show_ended_preference(Some("1")));
        assert!(!show_ended_preference(Some("0")));
    }

    #[test]
    fn end_label_requires_a_nonempty_result_set_and_a_successful_last_page() {
        let mut search = Search {
            total: Some(62),
            cursor: "next".into(),
            ..Search::default()
        };
        assert_eq!(search.exhausted_total(), None);
        search.cursor.clear();
        search.pending = Some(1);
        assert_eq!(search.exhausted_total(), None);
        search.pending = None;
        assert_eq!(search.exhausted_total(), Some(62));
        search.error = Some("Offline".into());
        assert_eq!(search.exhausted_total(), None);
        search.error = None;
        search.total = Some(0);
        assert_eq!(search.exhausted_total(), None);
    }

    #[test]
    fn search_summary_uses_the_controllers_total() {
        assert_eq!(result_summary("logs", 0), "no matches for “logs”");
        assert_eq!(result_summary("logs", 1), "1 result for “logs”");
        assert_eq!(result_summary("logs", 62), "62 results for “logs”");
    }

    #[test]
    fn keyboard_selection_wraps_in_both_directions() {
        assert_eq!(navigate(0, 3, true), 2);
        assert_eq!(navigate(2, 3, false), 0);
        assert_eq!(navigate(4, 1, false), 0);
        assert_eq!(navigate(1, 0, true), 0);
    }

    #[test]
    fn ranking_keeps_first_occurrence_across_pages() {
        let mut search = Search::default();
        for id in [90, 12, 90, 54] {
            search.record(id);
        }
        assert_eq!(search.rank(90), Some(0));
        assert_eq!(search.rank(12), Some(1));
        assert_eq!(search.rank(54), Some(2));
        assert_eq!(search.rank(17), None);
    }

    #[test]
    fn history_and_search_use_separate_commands_with_the_current_cursor() {
        assert!(page_command("", false, String::new()).is_none());
        assert!(matches!(
            page_command("", true, "older".into()),
            Some(ClientMsg::ListEndedSessions { cursor, .. }) if cursor == "older"
        ));
        assert!(matches!(
            page_command("report", true, "more".into()),
            Some(ClientMsg::SearchSessions { query, cursor, .. }) if query == "report" && cursor == "more"
        ));
    }

    #[test]
    fn search_pages_decode_the_same_session_metadata_as_the_live_stream() {
        let session = super::super::session_status::test_session(
            8,
            pm_protocol::domain::SessionState::Exited,
        );
        let page = pm_protocol::wire::SessionPage {
            sessions: vec![session.clone().into()],
            next_cursor: "older".into(),
            total: 2,
        };
        assert_eq!(
            decode(&page.encode_to_vec()),
            Ok((vec![session], "older".into(), 2))
        );
        assert!(decode(&[0xff]).is_err());
    }
}
