use super::{
    forms,
    shell::txt,
    state::{self, Action},
};
use crate::{App, Message};
use iced::{widget::row, Element, Task};
use pm_protocol::domain::{ClientMsg, ReviewViewerStateUpdate};
use std::collections::HashMap;

const SAVE_DELAY_MS: u64 = 400;
const RIGHT_SIDE_KEY: &str = "1";
const LEFT_SIDE_KEY: &str = "2";
#[derive(Default)]
pub struct Drafts {
    slots: HashMap<(u64, String), Slot>,
    requests: HashMap<u64, ((u64, String), String)>,
}
struct Slot {
    body: String,
    saved: Option<String>,
    changed: i64,
    pending: bool,
    error: String,
}
pub fn line_key(path: &str, line: u32, left: bool) -> String {
    format!(
        "line:{path}:{line}:{}",
        if left { LEFT_SIDE_KEY } else { RIGHT_SIDE_KEY }
    )
}
impl App {
    pub fn review_drafts_unsaved(&self) -> bool {
        !self.ui.review_drafts.requests.is_empty()
            || self
                .ui
                .review_drafts
                .slots
                .values()
                .any(|slot| slot.saved.as_deref() != Some(slot.body.as_str()))
    }
    pub fn review_draft_failure(&self) -> Option<&str> {
        self.ui
            .review_drafts
            .slots
            .values()
            .find(|slot| {
                slot.saved.as_deref() != Some(slot.body.as_str()) && !slot.error.is_empty()
            })
            .map(|slot| slot.error.as_str())
    }
    pub fn flush_review_drafts_now(&mut self) {
        for slot in self.ui.review_drafts.slots.values_mut() {
            slot.changed = 0;
        }
        self.flush_review_drafts();
    }
    pub fn review_draft_paths(&self, review: u64) -> Vec<String> {
        self.ui
            .review_drafts
            .slots
            .iter()
            .filter(|((id, _), slot)| *id == review && !slot.body.trim().is_empty())
            .map(|((_, key), _)| key.clone())
            .collect()
    }
    pub fn review_draft_body(&self, review: u64, key: &str) -> String {
        self.ui
            .review_drafts
            .slots
            .get(&(review, key.into()))
            .map(|slot| slot.body.clone())
            .unwrap_or_else(|| {
                self.ui.review.detail["viewer"]["drafts"][key]
                    .as_str()
                    .unwrap_or_default()
                    .into()
            })
    }
    pub fn stage_review_draft(&mut self, review: u64, key: String, body: String, immediate: bool) {
        let slot = self
            .ui
            .review_drafts
            .slots
            .entry((review, key))
            .or_insert_with(|| Slot {
                body: String::new(),
                saved: Some(String::new()),
                changed: 0,
                pending: false,
                error: String::new(),
            });
        if slot.body == body && !immediate {
            return;
        }
        slot.body = body;
        slot.changed = if immediate { 0 } else { state::now() };
        slot.error.clear();
    }
    pub fn seed_review_drafts(&mut self, review: u64, detail: &serde_json::Value) {
        for (key, body) in detail["viewer"]["drafts"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(key, body)| Some((key, body.as_str()?)))
        {
            self.ui
                .review_drafts
                .slots
                .entry((review, key.clone()))
                .or_insert_with(|| Slot {
                    body: body.into(),
                    saved: Some(body.into()),
                    changed: 0,
                    pending: false,
                    error: String::new(),
                });
        }
    }
    pub fn flush_review_drafts(&mut self) {
        let now = state::now();
        for (key, slot) in &mut self.ui.review_drafts.slots {
            if slot.pending
                || !slot.error.is_empty()
                || slot.saved.as_deref() == Some(slot.body.as_str())
                || now.saturating_sub(slot.changed) < SAVE_DELAY_MS as i64
            {
                continue;
            }
            let seq = self
                .backend
                .command(ClientMsg::SetReviewViewerState(Box::new(
                    ReviewViewerStateUpdate {
                        review_id: key.0,
                        draft_key: Some(key.1.clone()),
                        draft_body: Some(slot.body.clone()),
                        ..Default::default()
                    },
                )));
            slot.pending = true;
            self.ui
                .review_drafts
                .requests
                .insert(seq, (key.clone(), slot.body.clone()));
        }
    }
    pub fn retry_review_drafts(&mut self) {
        for slot in self.ui.review_drafts.slots.values_mut() {
            slot.error.clear();
            slot.changed = 0;
        }
        self.flush_review_drafts();
    }
    pub fn review_draft_result(&mut self, seq: u64, result: &Result<Option<u64>, String>) {
        let Some((key, body)) = self.ui.review_drafts.requests.remove(&seq) else {
            return;
        };
        let Some(slot) = self.ui.review_drafts.slots.get_mut(&key) else {
            return;
        };
        slot.pending = false;
        match result {
            Ok(_) => slot.saved = Some(body),
            Err(error) => {
                slot.saved = None;
                slot.error = error.clone();
            }
        }
        self.flush_review_drafts();
    }
    pub fn review_draft_debounce(&self) -> Task<Message> {
        Task::perform(
            async {
                #[cfg(not(target_arch = "wasm32"))]
                tokio::time::sleep(std::time::Duration::from_millis(SAVE_DELAY_MS)).await;
                #[cfg(target_arch = "wasm32")]
                gloo_timers::future::TimeoutFuture::new(SAVE_DELAY_MS as u32).await;
            },
            |_| Message::Ui(Action::FlushReviewDrafts),
        )
    }
}
pub fn error<'a>(app: &'a App, review: u64, key: &str) -> Option<Element<'a, Message>> {
    let slot = app.ui.review_drafts.slots.get(&(review, key.into()))?;
    if slot.error.is_empty() {
        return None;
    }
    Some(
        row![
            txt(
                app.ui.design,
                format!("Draft was not saved: {}", slot.error),
                12.0
            )
            .color(app.ui.design.color("red")),
            forms::action(app, "Retry saving", Action::RetryReviewDrafts, slot.pending)
        ]
        .spacing(7)
        .into(),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn draft_save_serializes_clear_after_an_inflight_write_and_preserves_local_edits() {
        let (mut app, _) = App::boot();
        let key = line_key("a:b.rs", 7, false);
        assert_eq!(key, "line:a:b.rs:7:1");
        app.stage_review_draft(4, key.clone(), "text".into(), true);
        app.flush_review_drafts();
        let first = *app.ui.review_drafts.requests.keys().next().unwrap();
        app.stage_review_draft(4, key.clone(), String::new(), true);
        app.flush_review_drafts();
        assert_eq!(app.ui.review_drafts.requests.len(), 1);
        app.review_draft_result(first, &Ok(None));
        let clear = *app.ui.review_drafts.requests.keys().next().unwrap();
        assert_eq!(app.ui.review_drafts.requests[&clear].1, "");
        app.review_draft_result(clear, &Err("Offline".into()));
        assert!(!app.ui.review_drafts.slots[&(4, key.clone())]
            .error
            .is_empty());
        app.seed_review_drafts(
            4,
            &serde_json::json!({"viewer":{"drafts":{key.clone():"stale server text"}}}),
        );
        assert_eq!(app.review_draft_body(4, &key), "");
        app.retry_review_drafts();
        assert_eq!(app.ui.review_drafts.requests.len(), 1);
    }
    use super::super::{departure::Destination, state::Request};
    fn complete_departure_draft(app: &mut App, result: Result<Option<u64>, String>) {
        let seq = *app
            .ui
            .review_drafts
            .requests
            .keys()
            .next()
            .expect("pending draft save");
        app.review_draft_result(seq, &result);
    }
    #[test]
    fn departure_drains_latest_text_after_inflight_write_and_stops_on_failure() {
        let (mut app, _) = App::boot();
        app.online = true;
        let key = "line:notes.md:3:1".to_owned();
        app.stage_review_draft(4, key.clone(), "first".into(), true);
        app.flush_review_drafts();
        app.stage_review_draft(4, key.clone(), "last keystroke".into(), false);
        app.request_departure(Destination::Logout);
        let _ = app.poll_departure();
        assert_eq!(app.ui.departure, Some(Destination::Logout));
        assert!(!app
            .ui
            .requests
            .values()
            .any(|request| matches!(request, Request::Logout)));
        complete_departure_draft(&mut app, Ok(None));
        let _ = app.poll_departure();
        assert!(app.review_drafts_unsaved());
        complete_departure_draft(&mut app, Err("Save refused".into()));
        let _ = app.poll_departure();
        assert!(app.ui.departure.is_none());
        assert!(app.status.contains("Save refused"));
        assert_eq!(app.review_draft_body(4, &key), "last keystroke");
        assert!(!app
            .ui
            .requests
            .values()
            .any(|request| matches!(request, Request::Logout)));
        app.request_departure(Destination::Logout);
        complete_departure_draft(&mut app, Ok(None));
        let _ = app.poll_departure();
        assert!(!app.review_drafts_unsaved());
        assert!(app
            .ui
            .requests
            .values()
            .any(|request| matches!(request, Request::Logout)));
    }
    #[test]
    fn disconnected_close_preserves_text_and_composer_close_flushes_without_debounce() {
        let (mut app, _) = App::boot();
        let key = "reply:7".to_owned();
        app.stage_review_draft(4, key.clone(), "unsent".into(), false);
        app.review_comment_edit(super::super::review_comments::Edit::Cancel);
        assert!(!app.ui.review_drafts.requests.is_empty());
        app.request_departure(Destination::Close);
        let _ = app.poll_departure();
        assert!(app.ui.departure.is_none());
        assert_eq!(app.review_draft_body(4, &key), "unsent");
        assert!(app.status.contains("disconnected"));
        app.online = true;
        complete_departure_draft(&mut app, Ok(None));
        let _ = app.poll_departure();
        assert!(app.status.is_empty());
    }
    #[test]
    fn uncertain_write_does_not_mark_a_restored_value_as_saved() {
        let (mut app, _) = App::boot();
        let key = "reply:7".to_owned();
        app.stage_review_draft(4, key.clone(), "in flight".into(), true);
        app.flush_review_drafts();
        app.stage_review_draft(4, key.clone(), String::new(), true);
        complete_departure_draft(
            &mut app,
            Err("Connection lost before acknowledgment".into()),
        );
        assert!(app.review_drafts_unsaved());
        app.retry_review_drafts();
        assert_eq!(app.ui.review_drafts.requests.values().next().unwrap().1, "");
        complete_departure_draft(&mut app, Ok(None));
        assert!(!app.review_drafts_unsaved());
    }
    #[test]
    fn acknowledged_disconnect_clears_controller_scoped_drafts_and_metadata() {
        let (mut app, _) = App::boot();
        app.online = true;
        app.stage_review_draft(
            4,
            "reply:7".into(),
            "private to the first controller".into(),
            true,
        );
        app.flush_review_drafts();
        complete_departure_draft(&mut app, Ok(None));
        app.ui.review.id = Some(4);
        app.ui.review.detail =
            serde_json::json!({"viewer":{"drafts":{"reply:7":"private to the first controller"}}});
        app.data
            .preferences
            .insert("test".into(), "old controller".into());
        app.request_departure(Destination::Disconnect);
        let _ = app.poll_departure();
        assert!(app.login && !app.online);
        assert_eq!(app.review_draft_body(4, "reply:7"), "");
        assert!(app.ui.review.detail.is_null());
        assert!(app.data.preferences.is_empty());
    }
}
