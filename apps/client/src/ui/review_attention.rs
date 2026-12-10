use crate::{App, Message};
use iced::{
    advanced::widget::{
        operation::{scrollable::Scrollable, Outcome},
        Id, Operation,
    },
    Rectangle, Task, Vector,
};
use pm_protocol::domain::{ClientMsg, Review, ReviewViewerStateUpdate};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy)]
pub enum Group {
    Yours,
    Theirs,
    Resolved,
}

impl Group {
    pub const ALL: [Self; 3] = [Self::Yours, Self::Theirs, Self::Resolved];
}

pub type Counts = [Vec<(u64, u64)>; 3];

pub fn by_file(detail: &Value) -> HashMap<&str, Counts> {
    let mut files = HashMap::<_, Counts>::new();
    for thread in detail["threads"].as_array().into_iter().flatten() {
        let (Some(path), Some(id)) = (thread["path"].as_str(), thread["id"].as_u64()) else {
            continue;
        };
        let last = thread["messages"]
            .as_array()
            .and_then(|messages| messages.last());
        let group = match thread["state"].as_str() {
            Some("resolved") => Group::Resolved,
            Some("draft") => Group::Yours,
            _ if last.and_then(|message| message["author"].as_str()) == Some("session") => {
                Group::Yours
            }
            _ => Group::Theirs,
        };
        let line = thread["current_line"].as_u64().unwrap_or_default();
        files.entry(path).or_default()[group as usize].push((line, id));
    }
    for group in files.values_mut().flatten() {
        group.sort_unstable();
    }
    files
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Position {
    file: usize,
    line: u64,
    pub id: u64,
}

pub fn position(detail: &Value, thread: &Value) -> Option<Position> {
    let path = thread["path"].as_str()?;
    let file = detail["files"]
        .as_array()?
        .iter()
        .position(|file| file.as_str() == Some(path))?;
    Some(Position {
        file,
        line: thread["current_line"].as_u64().unwrap_or_default(),
        id: thread["id"].as_u64()?,
    })
}

pub fn step(detail: &Value, from: Option<Position>, previous: bool) -> Option<Position> {
    let mut order: Vec<_> = detail["threads"]
        .as_array()?
        .iter()
        .filter(|thread| thread["state"].as_str() != Some("resolved"))
        .filter_map(|thread| position(detail, thread))
        .collect();
    order.sort_unstable();
    if previous {
        order.reverse();
    }
    order
        .iter()
        .copied()
        .find(|target| {
            from.is_none_or(|from| {
                if previous {
                    *target < from
                } else {
                    *target > from
                }
            })
        })
        .or_else(|| order.first().copied())
}

pub fn still_open(detail: &Value, id: u64) -> bool {
    detail["threads"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|thread| {
            thread["id"].as_u64() == Some(id) && thread["state"].as_str() != Some("resolved")
        })
}

const TAB_LABEL_LIMIT: usize = 22;

pub fn tab_label(label: &str) -> String {
    let label = label.trim();
    if label.is_empty() {
        return "review".into();
    }
    if label.chars().count() <= TAB_LABEL_LIMIT {
        return label.into();
    }
    label
        .chars()
        .take(TAB_LABEL_LIMIT - 1)
        .chain(['…'])
        .collect()
}

pub fn tab_unseen(review: &Review, seen: Option<&BTreeMap<u64, u64>>) -> bool {
    review.thread_latest_message.iter().any(|(thread, latest)| {
        *latest
            > seen
                .and_then(|marks| marks.get(thread))
                .copied()
                .unwrap_or_default()
    })
}

pub fn tab_title(review: &Review, unseen: bool) -> String {
    let label = review.label.trim();
    let label = if label.is_empty() { "review" } else { label };
    let counts = [
        (review.draft_count, "unsent"),
        (review.answered_count, "your turn"),
        (review.open_count, "with agent"),
        (review.resolved_count, "resolved"),
    ];
    let statuses: Vec<_> = unseen
        .then(|| "unseen replies".to_owned())
        .into_iter()
        .chain(
            counts
                .into_iter()
                .filter(|(count, _)| *count > 0)
                .map(|(count, status)| format!("{count} {status}")),
        )
        .collect();
    if statuses.is_empty() {
        label.to_owned()
    } else {
        format!("{label} — {}", statuses.join(", "))
    }
}

struct VisibleThreads {
    review: u64,
    generation: u64,
    candidates: HashMap<Id, (u64, u64)>,
    viewport: Option<Rectangle>,
    next_viewport: Option<Rectangle>,
    visible: BTreeMap<u64, u64>,
}

/// `ThreadCard`'s `IntersectionObserver` threshold: a card counts as read once
/// this share of it is on screen.
const SEEN_THRESHOLD: f32 = 0.4;

/// The part of a scroller's content on screen, clipped by any scroller it sits in.
fn content_viewport(outer: Option<Rectangle>, bounds: Rectangle, translation: Vector) -> Rectangle {
    let shown = outer
        .map_or(Some(bounds), |outer| outer.intersection(&bounds))
        .unwrap_or(Rectangle::new(bounds.position(), iced::Size::ZERO));
    shown + translation
}

fn seen(viewport: Rectangle, card: Rectangle) -> bool {
    let area = card.width * card.height;
    area > 0.0
        && viewport
            .intersection(&card)
            .is_some_and(|shown| shown.width * shown.height >= SEEN_THRESHOLD * area)
}

impl Operation<Message> for VisibleThreads {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Message>)) {
        let previous = self.viewport;
        if let Some(viewport) = self.next_viewport.take() {
            self.viewport = Some(viewport);
        }
        operate(self);
        self.viewport = previous;
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        _content: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        if id == Some(&Id::from(super::review_comments::THREAD_SCROLL_ID))
            || id == Some(&Id::from(super::review_document_view::SCROLL_ID))
            || id == Some(&Id::from(super::review_stack::SCROLL_ID))
        {
            self.next_viewport = Some(content_viewport(self.viewport, bounds, translation));
        }
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if let Some(&(thread, message)) = id.and_then(|id| self.candidates.get(id)) {
            if self.viewport.is_some_and(|viewport| seen(viewport, bounds)) {
                self.visible.insert(thread, message);
            }
        }
    }

    fn finish(&self) -> Outcome<Message> {
        if self.visible.is_empty() {
            Outcome::None
        } else {
            Outcome::Some(Message::ReviewThreadsVisible(
                self.review,
                self.generation,
                self.visible.clone(),
            ))
        }
    }
}

impl App {
    pub fn observe_review_threads(&self) -> Task<Message> {
        let reader = &self.ui.review;
        let Some(review) = reader
            .id
            .filter(|id| self.can_mark_review_seen(*id, reader.generation))
        else {
            return Task::none();
        };
        let candidates: HashMap<_, _> = reader.detail["threads"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|thread| {
                let id = thread["id"].as_u64()?;
                let message = thread["messages"].as_array()?.last()?["id"].as_u64()?;
                self.review_message_unseen(review, id, message)
                    .then(|| (super::review_comments::thread_card_id(id), (id, message)))
            })
            .collect();
        if candidates.is_empty() {
            return Task::none();
        }
        iced::advanced::widget::operate(VisibleThreads {
            review,
            generation: reader.generation,
            candidates,
            viewport: None,
            next_viewport: None,
            visible: BTreeMap::new(),
        })
    }

    fn can_mark_review_seen(&self, review: u64, generation: u64) -> bool {
        self.online
            && self.ui.overlay.is_none()
            && self.ui.route == super::state::Route::Review(review)
            && self.ui.review.generation == generation
            && !self.ui.review.busy
    }

    fn review_message_unseen(&self, review: u64, thread: u64, message: u64) -> bool {
        let seen = self
            .data
            .review_seen
            .get(&review)
            .and_then(|marks| marks.get(&thread));
        message > seen.copied().unwrap_or_default()
            && !self
                .data
                .pending_review_seen
                .values()
                .any(|&(r, t, m)| r == review && t == thread && m >= message)
    }

    pub fn mark_visible_review_threads(
        &mut self,
        review: u64,
        generation: u64,
        visible: BTreeMap<u64, u64>,
    ) {
        if !self.can_mark_review_seen(review, generation) {
            return;
        }
        for (thread, message) in visible {
            if !self.review_message_unseen(review, thread, message) {
                continue;
            }
            let seq = self
                .backend
                .command(ClientMsg::SetReviewViewerState(Box::new(
                    ReviewViewerStateUpdate {
                        review_id: review,
                        seen_thread: Some(thread),
                        seen_message: Some(message),
                        ..Default::default()
                    },
                )));
            self.data
                .pending_review_seen
                .insert(seq, (review, thread, message));
        }
    }

    pub fn review_seen_result(&mut self, seq: u64, succeeded: bool) {
        if let Some((review, thread, message)) = self.data.pending_review_seen.remove(&seq) {
            if succeeded {
                let seen = self
                    .data
                    .review_seen
                    .entry(review)
                    .or_default()
                    .entry(thread)
                    .or_default();
                *seen = (*seen).max(message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unread_uses_each_threads_acknowledged_message() {
        let review = Review {
            thread_latest_message: BTreeMap::from([(2, 10), (3, 12)]),
            ..Default::default()
        };
        assert!(tab_unseen(&review, None));
        assert!(tab_unseen(
            &review,
            Some(&BTreeMap::from([(2, 11), (3, 11)]))
        ));
        assert!(!tab_unseen(
            &review,
            Some(&BTreeMap::from([(2, 10), (3, 12)]))
        ));
        assert_eq!(tab_title(&review, true), "review — unseen replies");
    }

    #[test]
    fn translated_viewport_excludes_unreached_thread_cards() {
        let bounds = Rectangle::new(iced::Point::new(50.0, 100.0), iced::Size::new(400.0, 200.0));
        let viewport = content_viewport(None, bounds, Vector::new(0.0, 300.0));
        assert!(viewport.intersection(&bounds).is_none());
        assert!(viewport
            .intersection(&(bounds + Vector::new(0.0, 150.0)))
            .is_some());
        assert!(viewport
            .intersection(&(bounds + Vector::new(0.0, 500.0)))
            .is_none());
    }

    #[test]
    fn a_card_counts_as_seen_once_two_fifths_of_it_is_on_screen() {
        let viewport = Rectangle::new(iced::Point::new(0.0, 0.0), iced::Size::new(400.0, 100.0));
        let card =
            |top: f32| Rectangle::new(iced::Point::new(20.0, top), iced::Size::new(300.0, 100.0));
        assert!(seen(viewport, card(0.0)));
        assert!(seen(viewport, card(60.0)));
        assert!(!seen(viewport, card(61.0)));
        assert!(!seen(viewport, card(-61.0)));
        assert!(!seen(viewport, card(150.0)));
    }

    #[test]
    fn a_nested_scroller_only_shows_what_its_outer_scroller_shows() {
        let outer = Rectangle::new(iced::Point::new(0.0, 0.0), iced::Size::new(400.0, 300.0));
        let inner = Rectangle::new(iced::Point::new(0.0, 200.0), iced::Size::new(400.0, 300.0));
        let viewport = content_viewport(Some(outer), inner, Vector::new(0.0, 50.0));
        assert_eq!(viewport.y, 250.0);
        assert_eq!(viewport.height, 100.0);
    }

    #[test]
    fn tab_labels_trim_and_shorten_without_splitting_unicode() {
        assert_eq!(tab_label("  "), "review");
        assert_eq!(tab_label("  Review changes "), "Review changes");
        let boundary = "é".repeat(TAB_LABEL_LIMIT);
        assert_eq!(tab_label(&boundary), boundary);
        assert_eq!(
            tab_label(&"é".repeat(TAB_LABEL_LIMIT + 1)),
            format!("{}…", "é".repeat(TAB_LABEL_LIMIT - 1))
        );
    }

    #[test]
    fn tab_title_preserves_the_full_name_and_nonzero_counts() {
        let mut review = pm_protocol::domain::Review {
            label: "Review a long set of edits".into(),
            ..Default::default()
        };
        assert_eq!(tab_title(&review, false), "Review a long set of edits");
        review.draft_count = 1;
        review.answered_count = 2;
        review.resolved_count = 3;
        assert_eq!(
            tab_title(&review, false),
            "Review a long set of edits — 1 unsent, 2 your turn, 3 resolved"
        );
    }

    #[test]
    fn walking_wraps_and_continues_from_resolved_or_removed_threads() {
        let mut detail = json!({"files":["b","a"], "threads":[
            {"path":"a","id":1,"current_line":1,"state":"draft"},
            {"path":"b","id":2,"current_line":9,"state":"sent"},
            {"path":"b","id":3,"current_line":3,"state":"sent"},
            {"path":"missing","id":4,"state":"sent"}
        ]});
        let first = step(&detail, None, false).unwrap();
        assert_eq!(first.id, 3);
        assert_eq!(step(&detail, Some(first), true).unwrap().id, 1);
        detail["threads"][2]["state"] = json!("resolved");
        let second = step(&detail, Some(first), false).unwrap();
        assert_eq!(second.id, 2);
        let last = step(&detail, Some(second), false).unwrap();
        assert_eq!(last.id, 1);
        assert_eq!(step(&detail, Some(last), false).unwrap().id, 2);
    }

    #[test]
    fn groups_follow_the_last_author_and_order_by_line_then_id() {
        let detail = json!({"threads":[
            {"path":"a","id":5,"current_line":9,"state":"draft"},
            {"path":"a","id":4,"current_line":2,"state":"answered","messages":[{"author":"session"}]},
            {"path":"a","id":3,"current_line":2,"state":"draft"},
            {"path":"a","id":2,"current_line":1,"state":"answered","messages":[{"author":"session"},{"author":"user"}]},
            {"path":"a","id":1,"current_line":4,"state":"resolved","messages":[{"author":"session"}]},
            {"path":"b","id":6,"state":"sent"}
        ]});
        let files = by_file(&detail);
        assert_eq!(
            files["a"],
            [vec![(2, 3), (2, 4), (9, 5)], vec![(1, 2)], vec![(4, 1)]]
        );
        assert_eq!(files["b"][Group::Theirs as usize], vec![(0, 6)]);
    }
}
