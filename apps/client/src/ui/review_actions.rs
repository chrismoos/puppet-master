use super::{shell::txt, state::Route};
use crate::{App, Message};
use iced::{widget::text_editor, Element};
use pm_protocol::domain::ClientMsg;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Reply(u64),
    Resolve(u64, bool),
    Delete(u64),
    Send(Option<u64>),
    Finish,
}
#[derive(Debug, Clone)]
pub enum Edit {
    OpenReply(u64),
    Body(u64, text_editor::Action),
    CancelReply,
    Run(Operation),
}
#[derive(Default)]
pub struct Actions {
    requests: HashMap<u64, (u64, Operation)>,
    resolve_origin: Option<(u64, super::review_attention::Position)>,
    replies: HashMap<(u64, u64), text_editor::Content>,
    active_reply: Option<(u64, u64)>,
    pub errors: HashMap<u64, String>,
}
impl App {
    pub fn cancel_review_advance(&mut self) {
        self.ui.review_actions.resolve_origin = None;
        self.ui.review_viewer.advance_after_resolve = None;
    }

    pub fn review_actions_pending(&self) -> bool {
        !self.ui.review_actions.requests.is_empty()
    }
    pub fn review_reply_open(&self, review: u64) -> bool {
        self.ui
            .review_actions
            .active_reply
            .is_some_and(|(id, _)| id == review)
    }
    pub fn leave_review(&mut self) {
        self.ui.route = Route::Sessions;
        self.ui.focus = false;
        #[cfg(target_arch = "wasm32")]
        self.replace_review_url();
        self.ui.terminal_picker.selected = None;
        self.apply_terminal_theme();
        self.ui.overlay = None;
        self.ui.terminal_focus_pending = true;
        self.activate_visible();
    }

    pub fn review_action_busy(&self, review: u64) -> bool {
        self.ui
            .review_actions
            .requests
            .values()
            .any(|(id, _)| *id == review)
            || self.review_comment_busy(review)
    }
    pub fn review_finishing(&self, review: u64) -> bool {
        self.ui
            .review_actions
            .requests
            .values()
            .any(|&(id, operation)| id == review && operation == Operation::Finish)
    }
    pub fn review_action_edit(&mut self, edit: Edit) {
        let Some(review) = self.ui.review.id else {
            return;
        };
        match edit {
            Edit::OpenReply(thread) => {
                if self.review_thread(thread).is_none() {
                    return;
                }
                let body = self.review_draft_body(review, &format!("reply:{thread}"));
                self.ui
                    .review_actions
                    .replies
                    .entry((review, thread))
                    .or_insert_with(|| text_editor::Content::with_text(&body));
                self.ui.review_actions.active_reply = Some((review, thread));
            }
            Edit::Body(thread, action) => {
                if self.review_action_busy(review) {
                    return;
                }
                let editing = action.is_edit();
                if let Some(content) = self.ui.review_actions.replies.get_mut(&(review, thread)) {
                    content.perform(action);
                    if editing {
                        let body = content.text();
                        self.stage_review_draft(review, format!("reply:{thread}"), body, false);
                    }
                }
            }
            Edit::CancelReply => {
                self.ui.review_actions.active_reply = None;
                self.flush_review_drafts_now();
            }
            Edit::Run(operation) => {
                if self.review_action_busy(review)
                    || self.ui.review.detail["review"]["state"].as_str() != Some("open")
                {
                    return;
                }
                let message = match operation {
                    Operation::Reply(thread) => {
                        if self.review_thread(thread).is_none() {
                            return;
                        }
                        let Some(body) = self
                            .ui
                            .review_actions
                            .replies
                            .get(&(review, thread))
                            .map(text_editor::Content::text)
                            .filter(|body| !body.trim().is_empty())
                        else {
                            return;
                        };
                        ClientMsg::ReplyReviewThread {
                            thread_id: thread,
                            body,
                        }
                    }
                    Operation::Resolve(thread, resolved) => {
                        if self.review_thread(thread).is_none() {
                            return;
                        }
                        ClientMsg::ResolveReviewThread {
                            thread_id: thread,
                            resolved,
                        }
                    }
                    Operation::Delete(thread) => {
                        if self.review_thread(thread).is_none() {
                            return;
                        }
                        ClientMsg::DeleteReviewThread { thread_id: thread }
                    }
                    Operation::Send(thread) => {
                        if let Some(thread) = thread {
                            if self
                                .review_thread(thread)
                                .and_then(|thread| thread["state"].as_str())
                                != Some("draft")
                            {
                                return;
                            }
                        } else if self.ui.review.detail["review"]["draft_count"]
                            .as_u64()
                            .unwrap_or_default()
                            == 0
                        {
                            return;
                        }
                        ClientMsg::SendReviewThreads {
                            review_id: review,
                            thread_ids: thread.into_iter().collect(),
                        }
                    }
                    Operation::Finish => ClientMsg::FinishReview { review_id: review },
                };
                self.ui.review_actions.errors.remove(&review);
                let seq = self.backend.command(message);
                if let Operation::Resolve(thread, true) = operation {
                    self.ui.review_actions.resolve_origin = self
                        .review_thread(thread)
                        .and_then(|value| {
                            super::review_attention::position(&self.ui.review.detail, value)
                        })
                        .map(|position| (seq, position));
                }
                self.ui
                    .review_actions
                    .requests
                    .insert(seq, (review, operation));
            }
        }
    }
    fn review_thread(&self, id: u64) -> Option<&serde_json::Value> {
        self.ui.review.detail["threads"]
            .as_array()?
            .iter()
            .find(|thread| thread["id"].as_u64() == Some(id))
    }
    pub fn review_action_result(&mut self, seq: u64, result: &Result<Option<u64>, String>) {
        let Some((review, operation)) = self.ui.review_actions.requests.remove(&seq) else {
            return;
        };
        let resolve_origin = self
            .ui
            .review_actions
            .resolve_origin
            .take_if(|(request, _)| *request == seq);
        if let Err(error) = result {
            self.ui.review_actions.errors.insert(review, error.clone());
            return;
        }
        if let Operation::Reply(thread) = operation {
            self.ui.review_actions.replies.remove(&(review, thread));
            self.stage_review_draft(review, format!("reply:{thread}"), String::new(), true);
            self.flush_review_drafts();
            if self.ui.review_actions.active_reply == Some((review, thread)) {
                self.ui.review_actions.active_reply = None;
            }
        }
        if self.ui.route != Route::Review(review) {
            return;
        }
        if let Some((_, position)) = resolve_origin {
            self.ui.review_viewer.advance_after_resolve = Some((review, position));
        }
        if operation == Operation::Finish {
            self.leave_review();
        } else if self.ui.review.busy {
            self.ui.review.dirty = true;
        } else {
            self.refresh_review_metadata();
        }
    }
}
pub fn replying(app: &App, thread: u64) -> bool {
    app.ui
        .review
        .id
        .is_some_and(|review| app.ui.review_actions.active_reply == Some((review, thread)))
}
pub fn reply_content(app: &App, thread: u64) -> Option<&text_editor::Content> {
    let review = app.ui.review.id?;
    app.ui.review_actions.replies.get(&(review, thread))
}
pub fn error(app: &App) -> Option<Element<'_, Message>> {
    let error = app.ui.review_actions.errors.get(&app.ui.review.id?)?;
    Some(
        txt(app.ui.design, error, 12.0)
            .color(app.ui.design.color("red"))
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn file_navigation_before_resolve_ack_prevents_a_late_advance() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(1);
        app.ui.route = Route::Review(1);
        app.ui.review.file = "first".into();
        app.ui.review.detail = serde_json::json!({
            "review": {"state": "open"},
            "files": ["first", "second"],
            "threads": [{"id": 7, "path": "first", "state": "sent", "current_line": 4}]
        });
        app.review_action_edit(Edit::Run(Operation::Resolve(7, true)));
        let seq = *app.ui.review_actions.requests.keys().next().unwrap();
        assert!(app.ui.review_actions.resolve_origin.is_some());

        app.review_edit(crate::ui::reviews::Edit::File("second".into()));
        app.review_action_result(seq, &Ok(None));

        assert!(app.ui.review_viewer.advance_after_resolve.is_none());
        assert_eq!(app.ui.review.file, "second");
    }

    #[test]
    fn reply_box_belongs_to_the_open_review_and_thread() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(4);
        app.ui.route = Route::Review(4);
        app.ui.review.detail =
            json!({"review":{"state":"open"},"threads":[{"id":9,"state":"sent"}]});
        assert!(!replying(&app, 9));
        app.review_action_edit(Edit::OpenReply(9));
        assert!(replying(&app, 9));
        assert!(!replying(&app, 8));
        assert!(reply_content(&app, 9).is_some());
        app.ui.review.id = Some(5);
        assert!(!replying(&app, 9));
        assert!(reply_content(&app, 9).is_none());
        app.ui.review.id = Some(4);
        app.review_action_edit(Edit::CancelReply);
        assert!(!replying(&app, 9));
    }

    #[test]
    fn review_actions_validate_threads_serialize_requests_and_finish_after_ack() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(4);
        app.ui.route = Route::Review(4);
        app.ui.review.detail =
            json!({"review":{"state":"open","draft_count":1},"threads":[{"id":9,"state":"draft"}]});
        app.review_action_edit(Edit::Run(Operation::Resolve(99, true)));
        assert!(!app.review_action_busy(4));
        app.review_action_edit(Edit::OpenReply(9));
        app.review_action_edit(Edit::Body(
            9,
            text_editor::Action::Edit(text_editor::Edit::Paste(std::sync::Arc::new(
                "Reply text".into(),
            ))),
        ));
        app.review_action_edit(Edit::Run(Operation::Reply(9)));
        let seq = *app.ui.review_actions.requests.keys().next().unwrap();
        app.review_action_edit(Edit::Run(Operation::Finish));
        assert_eq!(app.ui.review_actions.requests.len(), 1);
        app.review_action_result(seq, &Err("Not confirmed".into()));
        assert_eq!(app.ui.review_actions.replies[&(4, 9)].text(), "Reply text");
        app.review_action_edit(Edit::Run(Operation::Finish));
        let seq = *app.ui.review_actions.requests.keys().next().unwrap();
        assert_eq!(app.ui.route, Route::Review(4));
        app.review_action_result(seq, &Ok(None));
        assert_eq!(app.ui.route, Route::Sessions);
        app.ui.route = Route::Settings("appearance".into());
        app.ui
            .review_actions
            .requests
            .insert(999, (4, Operation::Resolve(9, true)));
        app.review_action_result(999, &Ok(None));
        assert_eq!(app.ui.route, Route::Settings("appearance".into()));
    }
}
