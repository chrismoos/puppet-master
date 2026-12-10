use super::{
    forms, reviews,
    shell::txt,
    state::{Request, Route},
};
use crate::{App, Message};
use iced::{widget::row, Element};
use serde_json::Value;
use std::collections::BTreeSet;

const TREE_CHECK_INTERVAL_MS: i64 = 3_000;
const NAMED_CHANGED_FILES: usize = 5;
impl App {
    fn review_writing_paths(&self, review: u64) -> BTreeSet<String> {
        self.review_draft_paths(review)
            .into_iter()
            .filter_map(|key| {
                if let Some(line) = key.strip_prefix("line:") {
                    let (prefix, _side) = line.rsplit_once(':')?;
                    let (path, _line) = prefix.rsplit_once(':')?;
                    Some(path.into())
                } else {
                    let id = key.strip_prefix("reply:")?.parse::<u64>().ok()?;
                    self.ui.review.detail["threads"]
                        .as_array()?
                        .iter()
                        .find(|thread| thread["id"].as_u64() == Some(id))?["path"]
                        .as_str()
                        .map(str::to_owned)
                }
            })
            .collect()
    }
    pub fn review_refresh_safe(&self, changed: &[String]) -> bool {
        let Some(review) = self.ui.review.id else {
            return false;
        };
        if self.ui.review.detail["viewer"]["view"]
            .as_str()
            .is_some_and(|view| !view.is_empty())
            || self.review_composer_open(review)
            || self.review_reply_open(review)
            || self.review_viewer_busy(review)
        {
            return false;
        }
        let writing = self.review_writing_paths(review);
        !changed.iter().any(|path| writing.contains(path))
    }
    fn maybe_refresh_review(&mut self) -> bool {
        if self.ui.review.busy || !matches!(self.ui.route, Route::Review(_)) {
            return false;
        }
        let mut changed = self.ui.review.changed_files.clone();
        let new_round = self.ui.review.detail["latest_rev"]
            .as_u64()
            .unwrap_or_default()
            > self.ui.review.rendered_rev;
        if new_round {
            changed.extend(
                self.ui.review.detail["pending_files"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned),
            );
        }
        if (new_round || !changed.is_empty()) && self.review_refresh_safe(&changed) {
            self.review_edit(reviews::Edit::Refresh);
            return true;
        }
        false
    }
    pub fn refresh_review_metadata(&mut self) {
        let Some(review) = self.ui.review.id else {
            return;
        };
        if self.ui.route != Route::Review(review) {
            return;
        }
        if self.ui.review.busy {
            self.ui.review.dirty = true;
            return;
        }
        let generation = self.ui.review.generation;
        if self.ui.requests.values().any(|request|matches!(request,Request::ReviewMetadata(id,gen) if *id==review&&*gen==generation)) {
            self.ui.review.metadata_dirty=true;
            return;
        }
        self.api(
            Request::ReviewMetadata(review, generation),
            "GET",
            &format!("api/reviews/{review}"),
            None,
        );
    }
    pub fn review_metadata_result(&mut self, review: u64, generation: u64, mut detail: Value) {
        if self.ui.review.id != Some(review) || self.ui.review.generation != generation {
            return;
        }
        let again = std::mem::take(&mut self.ui.review.metadata_dirty);
        let pin = self.ui.review.detail["viewer"]["pinned_rev"]
            .as_u64()
            .unwrap_or_default();
        if detail["viewer"]["pinned_rev"].as_u64().unwrap_or_default() < pin {
            detail["viewer"]["pinned_rev"] = Value::from(pin);
        }
        super::reviews::include_thread_files(&mut detail);
        self.seed_review_drafts(review, &detail);
        self.ui.review.detail = detail;
        self.ui.review.error.clear();
        if !self.maybe_refresh_review() && again {
            self.refresh_review_metadata();
        }
    }
    pub fn review_tree_tick(&mut self) {
        if self.maybe_refresh_review() {
            return;
        }
        let Some(review) = self.ui.review.id else {
            return;
        };
        let Some(snapshot) = self.ui.review.live_snapshot else {
            return;
        };
        if self.ui.route != Route::Review(review)
            || self.ui.review.busy
            || self.ui.now.saturating_sub(self.ui.review.last_tree_check) < TREE_CHECK_INTERVAL_MS
        {
            return;
        }
        let generation = self.ui.review.generation;
        if self.ui.requests.values().any(|request|matches!(request,Request::ReviewTree(id,gen,_) if *id==review&&*gen==generation)) {return;}
        self.ui.review.last_tree_check = self.ui.now;
        self.api(
            Request::ReviewTree(review, generation, snapshot),
            "GET",
            &format!("api/reviews/{review}/tree?since={snapshot}"),
            None,
        );
    }
    pub fn review_tree_result(
        &mut self,
        review: u64,
        generation: u64,
        snapshot: u64,
        value: Value,
    ) {
        if self.ui.review.id != Some(review)
            || self.ui.review.generation != generation
            || self.ui.review.live_snapshot != Some(snapshot)
        {
            return;
        }
        self.ui.review.changed_files = value["changed"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        self.maybe_refresh_review();
    }
}
pub fn notice(app: &App) -> Option<Element<'_, Message>> {
    let files = &app.ui.review.changed_files;
    if files.is_empty() {
        return None;
    }
    let d = app.ui.design;
    let names = files
        .iter()
        .take(NAMED_CHANGED_FILES)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let more = if files.len() > NAMED_CHANGED_FILES {
        format!(" and {} more", files.len() - NAMED_CHANGED_FILES)
    } else {
        String::new()
    };
    let live = app.ui.review.detail["viewer"]["view"]
        .as_str()
        .unwrap_or_default()
        .is_empty();
    let action = if live {
        super::state::Action::Review(reviews::Edit::Refresh)
    } else {
        super::state::Action::ReviewViewer(super::review_viewer::Edit::View(String::new()))
    };
    Some(
        row![
            txt(
                d,
                format!("The worktree has changed since this diff was rendered: {names}{more}"),
                11.0
            )
            .color(d.color("green")),
            forms::action(
                app,
                if live {
                    "Refresh"
                } else {
                    "Refresh to the working tree"
                },
                action,
                app.ui.review.busy
            )
        ]
        .spacing(9)
        .align_y(iced::Center)
        .wrap()
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn app() -> App {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(4);
        app.ui.route = Route::Review(4);
        app.ui.review.file = "a:b.rs".into();
        app.ui.review.generation = 7;
        app.ui.review.live_snapshot = Some(42);
        app.ui.review.rendered_rev = 1;
        app.ui.review.detail =
            json!({"review":{"id":4},"latest_rev":1,"viewer":{"view":""},"files":["a:b.rs"]});
        app
    }
    #[test]
    fn tree_changes_hold_written_or_pinned_files_and_reject_old_snapshots() {
        let mut app = app();
        app.stage_review_draft(4, "line:a:b.rs:7:1".into(), "Unsent".into(), true);
        app.review_tree_result(4, 7, 41, json!({"changed":["wrong"]}));
        assert!(app.ui.review.changed_files.is_empty());
        app.review_tree_result(4, 7, 42, json!({"changed":["a:b.rs"]}));
        assert_eq!(app.ui.review.generation, 7);
        assert_eq!(app.ui.review.changed_files, ["a:b.rs"]);
        app.stage_review_draft(4, "line:a:b.rs:7:1".into(), String::new(), true);
        app.ui.review.stack.files = super::super::review_stack::split(
            "diff --git a/a:b.rs b/a:b.rs\n@@ -7 +7 @@\n+current\n",
        );
        app.review_comment_edit(super::super::review_comments::Edit::BeginAt {
            path: "a:b.rs".into(),
            row: 1,
        });
        assert!(app.review_composer_open(4));
        app.review_tree_result(4, 7, 42, json!({"changed":["another-file"]}));
        assert_eq!(app.ui.review.generation, 7);
        app.review_comment_edit(super::super::review_comments::Edit::Cancel);
        app.ui.review.detail["viewer"]["view"] = json!("sent:1");
        assert!(!app.review_refresh_safe(&["a:b.rs".into()]));
        app.ui.review.detail["viewer"]["view"] = json!("");
        app.review_tree_tick();
        assert!(app.ui.review.busy);
        assert!(app.ui.review.generation > 7);
    }
    #[test]
    fn metadata_refresh_keeps_the_render_and_polling_coalesces() {
        let mut app = app();
        app.ui.review.diff = super::super::review_diff::parse("@@ -1 +1 @@\n+Existing render");
        app.ui.review.detail["viewer"]["pinned_rev"] = json!(1);
        app.refresh_review_metadata();
        let pending = app.ui.next_request - 1;
        app.refresh_review_metadata();
        assert_eq!(app.ui.next_request - 1, pending);
        app.api_result(pending,Ok(std::sync::Arc::new(json!({"review":{"id":4},"latest_rev":1,"viewer":{},"files":["a:b.rs"],"threads":[{"id":9}]}))));
        assert_eq!(
            app.ui.review.diff.rows.last().map(|row| row.text.as_str()),
            Some("Existing render")
        );
        assert_eq!(app.ui.review.detail["threads"][0]["id"], 9);
        assert_eq!(app.ui.review.detail["viewer"]["pinned_rev"], 1);
        app.ui.now = 10_000;
        app.review_tree_tick();
        let first = app.ui.next_request;
        app.ui.now += TREE_CHECK_INTERVAL_MS;
        app.review_tree_tick();
        assert_eq!(app.ui.next_request, first);
    }
}
