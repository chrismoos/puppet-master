use super::state::Route;
use crate::{App, Message};
use iced::{
    advanced::widget::{
        operation::{
            scrollable::{AbsoluteOffset, Scrollable},
            Outcome,
        },
        Id, Operation,
    },
    Rectangle, Task, Vector,
};
use pm_protocol::domain::{ClientMsg, ReviewViewerStateUpdate};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// The dashboard's `applyScrollRestore` counts a position within a pixel as restored.
const LANDED_TOLERANCE: f32 = 1.0;

#[derive(Default)]
pub struct Positions {
    offsets: HashMap<(u64, String), i32>,
    dirty: HashSet<(u64, String)>,
    current: Option<(u64, f32)>,
    restore: Option<Restore>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Restore {
    review: u64,
    target: Option<f32>,
    applied: bool,
    in_flight: bool,
    retry: bool,
}

impl Restore {
    fn new(review: u64, target: Option<f32>) -> Self {
        Self {
            review,
            target,
            applied: false,
            in_flight: false,
            retry: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Probe {
    /// The stack is not laid out, so there is nothing to scroll yet.
    Missing,
    Landed,
    /// Something other than the restore moved the stack since the target was applied.
    Moved,
    /// The target was applied, and the content currently reaches only `max`.
    Applied {
        max: f32,
    },
}

/// The dashboard's `scrollKey(view, layout, context)`, so a position saved by
/// either client restores in the other.
pub fn key(viewer: &Value) -> String {
    let view = viewer["view"].as_str().unwrap_or_default();
    let layout = super::review_viewer::layout(viewer);
    let context = viewer["context"]
        .as_u64()
        .unwrap_or(super::reviews::DEFAULT_CONTEXT);
    format!("{view}:{layout}:{context}")
}

fn probe(target: f32, top: f32, max: f32, applied: bool) -> Probe {
    if (top - target).abs() <= LANDED_TOLERANCE {
        Probe::Landed
    } else if applied && (top - target.min(max)).abs() > LANDED_TOLERANCE {
        Probe::Moved
    } else {
        Probe::Applied { max }
    }
}

struct Seek {
    scroll_id: Id,
    target: f32,
    applied: bool,
    probe: Probe,
}

impl Operation<Probe> for Seek {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Probe>)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        if id != Some(&self.scroll_id) {
            return;
        }
        let max = (content.height - bounds.height).max(0.0);
        self.probe = probe(self.target, translation.y, max, self.applied);
        if matches!(self.probe, Probe::Applied { .. }) {
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(self.target),
            });
        }
    }

    fn finish(&self) -> Outcome<Probe> {
        Outcome::Some(self.probe)
    }
}

impl App {
    fn saved_review_position(&self, id: &(u64, String)) -> Option<i32> {
        let positions = &self.ui.review_scroll;
        let staged = positions.offsets.get(id).copied();
        if positions.dirty.contains(id) {
            return staged;
        }
        let reader = &self.ui.review;
        (reader.id == Some(id.0))
            .then(|| reader.detail["viewer"]["scroll"][&id.1].as_i64())
            .flatten()
            .and_then(|value| i32::try_from(value).ok())
            .or(staged)
    }

    fn stage_review_position(&mut self, id: (u64, String), offset: i32) {
        if self.saved_review_position(&id).unwrap_or_default() != offset {
            self.ui.review_scroll.offsets.insert(id.clone(), offset);
            self.ui.review_scroll.dirty.insert(id);
        }
    }

    pub fn review_scroll_restoring(&self, review: u64) -> bool {
        self.ui
            .review_scroll
            .restore
            .is_some_and(|restore| restore.review == review)
    }

    pub fn cancel_review_scroll_restore(&mut self) {
        self.ui.review_scroll.restore = None;
    }

    /// A reload of the open review returns to the last reported offset, since
    /// the dashboard's refetch keeps its scroller.
    pub fn arm_review_scroll_restore(&mut self, review: u64, explicit: bool) {
        let positions = &mut self.ui.review_scroll;
        if explicit {
            positions.restore = None;
        } else if self.ui.route != Route::Review(review) || self.ui.review.id != Some(review) {
            positions.restore = Some(Restore::new(review, None));
        } else if positions.restore.is_none() {
            positions.restore = positions
                .current
                .filter(|(current, _)| *current == review)
                .map(|(_, top)| Restore::new(review, Some(top)));
        }
    }

    pub fn record_review_scroll(&mut self, review: u64, top: f32) {
        if self.ui.route != Route::Review(review)
            || self.ui.review.id != Some(review)
            || !top.is_finite()
        {
            return;
        }
        if let Some(restore) = self
            .ui
            .review_scroll
            .restore
            .as_mut()
            .filter(|restore| restore.review == review)
        {
            restore.retry = true;
            return;
        }
        let top = top.max(0.0).round();
        self.ui.review_scroll.current = Some((review, top));
        let id = (review, key(&self.ui.review.detail["viewer"]));
        self.stage_review_position(id, top as i32);
    }

    pub fn retry_review_scroll_restore(&mut self) {
        if let Some(restore) = self.ui.review_scroll.restore.as_mut() {
            restore.in_flight = false;
            restore.retry = true;
        }
    }

    pub fn flush_review_scroll(&mut self) {
        if !self.online {
            return;
        }
        for id in self.ui.review_scroll.dirty.drain() {
            self.backend
                .command(ClientMsg::SetReviewViewerState(Box::new(
                    ReviewViewerStateUpdate {
                        review_id: id.0,
                        scroll_top: self.ui.review_scroll.offsets.get(&id).copied(),
                        scroll_key: Some(id.1),
                        ..Default::default()
                    },
                )));
        }
    }

    fn review_stack_settled(&self) -> bool {
        let reader = &self.ui.review;
        !reader.stack.busy
            && !reader.preview.busy
            && reader
                .stack
                .previews
                .values()
                .all(|loaded| !loaded.preview.busy)
    }

    pub fn restore_review_scroll(&mut self) -> Task<Message> {
        let Some(restore) = self.ui.review_scroll.restore else {
            return Task::none();
        };
        let reader = &self.ui.review;
        if self.ui.route != Route::Review(restore.review)
            || reader.id != Some(restore.review)
            || self.ui.review_viewer.thread_jump.is_some()
        {
            self.ui.review_scroll.restore = None;
            return Task::none();
        }
        if restore.in_flight
            || !restore.retry
            || reader.detail["review"].is_null()
            || reader.stack.review != Some(restore.review)
            || reader.stack.files.is_empty()
        {
            return Task::none();
        }
        let target = restore.target.or_else(|| {
            let id = (restore.review, key(&reader.detail["viewer"]));
            self.saved_review_position(&id).map(|top| top as f32)
        });
        let Some(target) = target.filter(|top| *top > LANDED_TOLERANCE) else {
            self.ui.review_scroll.restore = None;
            return Task::none();
        };
        self.ui.review_scroll.restore = Some(Restore {
            target: Some(target),
            in_flight: true,
            retry: false,
            ..restore
        });
        let review = restore.review;
        iced::advanced::widget::operate(Seek {
            scroll_id: Id::from(super::review_stack::SCROLL_ID),
            target,
            applied: restore.applied,
            probe: Probe::Missing,
        })
        .map(move |probe| Message::ReviewScrollProbe(review, probe))
    }

    pub fn review_scroll_probed(&mut self, review: u64, probe: Probe) {
        let settled = self.review_stack_settled();
        let positions = &mut self.ui.review_scroll;
        let Some(restore) = positions
            .restore
            .as_mut()
            .filter(|restore| restore.review == review)
        else {
            return;
        };
        restore.in_flight = false;
        match probe {
            Probe::Missing => {}
            Probe::Landed | Probe::Moved => positions.restore = None,
            Probe::Applied { max } => {
                restore.applied = true;
                let short = restore
                    .target
                    .is_some_and(|target| target > max + LANDED_TOLERANCE);
                if short && settled {
                    positions.restore = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn open(app: &mut App, review: u64, scroll: Value) {
        app.ui.route = Route::Review(review);
        app.ui.review.id = Some(review);
        app.ui.review.detail = json!({
            "review": {"id": review},
            "files": ["a.rs"],
            "viewer": {"view": "", "layout": "side-by-side", "context": 10, "scroll": scroll},
        });
        app.ui.review.stack.review = Some(review);
        app.ui.review.stack.files =
            super::super::review_stack::split("diff --git a/a.rs b/a.rs\n@@ -1 +1 @@\n+x\n");
    }

    #[test]
    fn the_key_matches_the_dashboards_scroll_key() {
        assert_eq!(
            key(&json!({"view":"sent:2","layout":"line-by-line","context":25})),
            "sent:2:line-by-line:25"
        );
        assert_eq!(key(&json!({})), ":side-by-side:10");
    }

    #[test]
    fn a_probe_lands_within_a_pixel_and_yields_to_the_reader_once_applied() {
        assert_eq!(probe(500.0, 500.6, 900.0, false), Probe::Landed);
        assert_eq!(
            probe(500.0, 0.0, 900.0, false),
            Probe::Applied { max: 900.0 }
        );
        assert_eq!(
            probe(500.0, 200.0, 200.0, true),
            Probe::Applied { max: 200.0 }
        );
        assert_eq!(probe(500.0, 120.0, 900.0, true), Probe::Moved);
    }

    #[test]
    fn entering_a_review_restores_its_saved_offset_and_blocks_staging_until_it_lands() {
        let (mut app, _) = App::boot();
        open(&mut app, 3, json!({":side-by-side:10": 640}));
        app.ui.route = Route::Sessions;
        app.arm_review_scroll_restore(3, false);
        app.ui.route = Route::Review(3);
        assert!(app.review_scroll_restoring(3));
        let _ = app.restore_review_scroll();
        let restore = app.ui.review_scroll.restore.unwrap();
        assert_eq!(restore.target, Some(640.0));
        assert!(restore.in_flight);
        app.review_scroll_probed(3, Probe::Missing);
        app.record_review_scroll(3, 0.0);
        assert!(app.ui.review_scroll.dirty.is_empty());
        assert!(app.ui.review_scroll.restore.unwrap().retry);
        app.review_scroll_probed(3, Probe::Landed);
        assert!(!app.review_scroll_restoring(3));
        app.record_review_scroll(3, 700.4);
        let id = (3, ":side-by-side:10".to_owned());
        assert!(app.ui.review_scroll.dirty.contains(&id));
        assert_eq!(app.ui.review_scroll.offsets[&id], 700);
    }

    #[test]
    fn a_short_document_keeps_retrying_until_the_stack_has_settled() {
        let (mut app, _) = App::boot();
        open(&mut app, 3, json!({":side-by-side:10": 2000}));
        app.ui.route = Route::Sessions;
        app.arm_review_scroll_restore(3, false);
        app.ui.route = Route::Review(3);
        let _ = app.restore_review_scroll();
        app.ui.review.stack.busy = true;
        app.review_scroll_probed(3, Probe::Applied { max: 300.0 });
        assert!(app.review_scroll_restoring(3));
        app.record_review_scroll(3, 300.0);
        let _ = app.restore_review_scroll();
        assert!(app.ui.review_scroll.restore.unwrap().applied);
        app.ui.review.stack.busy = false;
        app.review_scroll_probed(3, Probe::Applied { max: 900.0 });
        assert!(!app.review_scroll_restoring(3));
    }

    #[test]
    fn a_missing_position_a_thread_jump_or_an_explicit_target_ends_the_restore() {
        let (mut app, _) = App::boot();
        open(&mut app, 3, json!({}));
        app.ui.route = Route::Sessions;
        app.arm_review_scroll_restore(3, false);
        app.ui.route = Route::Review(3);
        let _ = app.restore_review_scroll();
        assert!(!app.review_scroll_restoring(3));

        open(&mut app, 3, json!({":side-by-side:10": 640}));
        app.ui.route = Route::Sessions;
        app.arm_review_scroll_restore(3, false);
        app.ui.route = Route::Review(3);
        app.ui.review_viewer.thread_jump = Some((3, "a.rs".into(), 9));
        let _ = app.restore_review_scroll();
        assert!(!app.review_scroll_restoring(3));

        app.ui.review_viewer.thread_jump = None;
        app.arm_review_scroll_restore(3, true);
        assert!(!app.review_scroll_restoring(3));
    }

    #[test]
    fn reloading_the_open_review_returns_to_the_last_reported_offset() {
        let (mut app, _) = App::boot();
        open(&mut app, 3, json!({}));
        app.record_review_scroll(3, 420.0);
        app.arm_review_scroll_restore(3, false);
        assert_eq!(
            app.ui
                .review_scroll
                .restore
                .and_then(|restore| restore.target),
            Some(420.0)
        );
    }

    #[test]
    fn staged_offsets_flush_under_the_dashboard_key() {
        let (mut app, _) = App::boot();
        open(&mut app, 3, json!({":side-by-side:10": 120}));
        app.record_review_scroll(3, 120.0);
        assert!(app.ui.review_scroll.dirty.is_empty());
        app.record_review_scroll(3, 360.0);
        app.online = true;
        app.flush_review_scroll();
        assert!(app.ui.review_scroll.dirty.is_empty());
        assert_eq!(
            app.ui.review_scroll.offsets[&(3, ":side-by-side:10".to_owned())],
            360
        );
    }
}
