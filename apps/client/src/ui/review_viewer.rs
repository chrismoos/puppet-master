use super::{
    design, forms, reviews,
    shell::txt,
    spawn::Choice,
    state::{Action, Route},
};
use crate::{App, Message};
use iced::{
    widget::{column, row},
    Element,
};
use pm_protocol::domain::{ClientMsg, ReviewViewerStateUpdate};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const CONTEXT_CHOICES: [u32; 6] = [3, 5, 10, 20, 50, 100_000];
const ALL_CONTEXT: u32 = 100_000;
const RAIL_STATE_FILE: &str = "client-review-rail-collapsed";
const RAIL_STATE_KEY: &str = "pm.reviewRailCollapsed";

fn rail_collapsed(value: Option<&str>) -> bool {
    value == Some("1")
}

fn rail_state(collapsed: bool) -> &'static str {
    if collapsed {
        "1"
    } else {
        "0"
    }
}

#[derive(Debug, Clone)]
pub enum Edit {
    View(String),
    LinkedView(String, Option<u64>),
    Changes {
        rev: u64,
        thread: u64,
    },
    Context(u32),
    Layout(String),
    Viewed(String, bool),
    OpenFile(String),
    Advance,
    Pin(u32),
    Collapse,
    Preview(String, bool),
    /// Hides one update notice until what it reports changes.
    DismissNotice(String),
}
pub struct Viewer {
    requests: HashMap<u64, Pending>,
    pub errors: HashMap<u64, String>,
    pub collapsed: bool,
    pub rail_width: f32,
    pub advance_after_resolve: Option<(u64, super::review_attention::Position)>,
    pub landed_thread: Option<(u64, super::review_attention::Position)>,
    pub thread_jump: Option<(u64, String, u64)>,
    /// A viewed file whose opening waits for an in-flight viewer request or
    /// detail load to finish.
    pub pending_open: Option<(u64, String)>,
    pub markdown_on: HashMap<u64, BTreeSet<String>>,
    pub dismissed: std::collections::HashSet<String>,
}
impl Default for Viewer {
    fn default() -> Self {
        let stored = super::local_preferences::read(RAIL_STATE_FILE, RAIL_STATE_KEY);
        Self {
            requests: HashMap::new(),
            errors: HashMap::new(),
            collapsed: rail_collapsed(stored.as_deref()),
            rail_width: super::review_rail::load(),
            advance_after_resolve: None,
            landed_thread: None,
            thread_jump: None,
            pending_open: None,
            markdown_on: HashMap::new(),
            dismissed: std::collections::HashSet::new(),
        }
    }
}
struct Pending {
    review: u64,
    next_file: Option<String>,
    linked_view: bool,
    jump_after: Option<(String, u64)>,
    pin: Option<u32>,
    generation: u64,
    preview: Option<(String, bool, Vec<String>)>,
}
pub fn options(detail: &Value) -> Vec<Choice> {
    let mut revisions = BTreeMap::<u64, (bool, bool)>::new();
    for revision in detail["revisions"].as_array().into_iter().flatten() {
        let Some(rev) = revision["rev"].as_u64() else {
            continue;
        };
        let entry = revisions.entry(rev).or_default();
        match revision["kind"].as_str() {
            Some("sent") => entry.0 = true,
            Some("received") => entry.1 = true,
            _ => {}
        }
    }
    let mut choices = vec![Choice {
        id: String::new(),
        label: "working tree (live)".into(),
    }];
    for (rev, (sent, received)) in revisions {
        if sent && received {
            choices.push(Choice {
                id: format!("round:{rev}"),
                label: format!("Rev {rev} — agent changes"),
            });
        }
        if received {
            choices.push(Choice {
                id: format!("delta:{rev}"),
                label: if rev > 1 {
                    format!("Rev {}..Rev {rev} only", rev - 1)
                } else {
                    format!("base..Rev {rev} only")
                },
            });
            choices.push(Choice {
                id: format!("cum:{rev}"),
                label: format!("base..Rev {rev}"),
            });
        }
        if sent {
            choices.push(Choice {
                id: format!("sent:{rev}"),
                label: format!("base..Rev {rev} (sent)"),
            });
        }
    }
    let current = detail["viewer"]["view"].as_str().unwrap_or_default();
    if !current.is_empty() && !choices.iter().any(|choice| choice.id == current) {
        choices.insert(
            1,
            Choice {
                id: current.into(),
                label: format!("{current} (no longer available)"),
            },
        );
    }
    choices
}
pub fn viewed(detail: &Value, path: &str) -> bool {
    detail["viewer"]["viewed_files"]
        .as_array()
        .is_some_and(|files| files.iter().any(|file| file.as_str() == Some(path)))
}
fn next_file(detail: &Value, path: &str) -> Option<String> {
    let files = detail["files"].as_array()?;
    let start = files.iter().position(|file| file.as_str() == Some(path))?;
    files
        .iter()
        .skip(start + 1)
        .filter_map(Value::as_str)
        .find(|path| !viewed(detail, path))
        .map(str::to_owned)
}
pub const SIDE_BY_SIDE: &str = "side-by-side";
const LINE_BY_LINE: &str = "line-by-line";

pub fn layout(viewer: &Value) -> &str {
    viewer["layout"].as_str().unwrap_or(SIDE_BY_SIDE)
}

impl App {
    pub fn review_viewer_busy(&self, review: u64) -> bool {
        self.ui
            .review_viewer
            .requests
            .values()
            .any(|pending| pending.review == review)
    }
    pub fn review_viewer_edit(&mut self, edit: Edit) {
        if let (Edit::OpenFile(path), Some(review)) = (&edit, self.ui.review.id) {
            if self.review_viewer_busy(review) || self.ui.review.busy {
                self.ui.review_viewer.pending_open = Some((review, path.clone()));
                return;
            }
        }
        let edit = match edit {
            Edit::OpenFile(path) => Edit::Viewed(path, false),
            edit => edit,
        };
        if let Edit::DismissNotice(key) = edit {
            self.ui.review_viewer.dismissed.insert(key);
            return;
        }
        if matches!(edit, Edit::Collapse) {
            self.end_rail_resize();
            let collapsed = !self.ui.review_viewer.collapsed;
            self.ui.review_viewer.collapsed = collapsed;
            super::local_preferences::write(RAIL_STATE_FILE, RAIL_STATE_KEY, rail_state(collapsed));
            return;
        }
        let Some(review) = self.ui.review.id else {
            return;
        };
        if self.review_viewer_busy(review) || self.ui.review.busy {
            return;
        }
        let detail = &self.ui.review.detail;
        if detail["review"].is_null() {
            return;
        }
        let mut update = ReviewViewerStateUpdate {
            review_id: review,
            ..Default::default()
        };
        let mut next = None;
        let mut jump_after = None;
        let mut pin = None;
        let mut preview = None;
        let linked_view = matches!(&edit, Edit::LinkedView(..));
        let command = match edit {
            Edit::Collapse | Edit::OpenFile(_) | Edit::DismissNotice(_) => unreachable!(),
            Edit::Advance => ClientMsg::AdvanceReview {
                review_id: review,
                rev: 0,
            },
            Edit::Pin(rev) => {
                if detail["viewer"]["view"]
                    .as_str()
                    .is_some_and(|view| !view.is_empty())
                    || u64::from(rev) <= detail["viewer"]["pinned_rev"].as_u64().unwrap_or_default()
                {
                    return;
                }
                pin = Some(rev);
                ClientMsg::AdvanceReview {
                    review_id: review,
                    rev,
                }
            }
            Edit::Preview(path, on) => {
                if !detail["files"]
                    .as_array()
                    .is_some_and(|files| files.iter().any(|file| file.as_str() == Some(&path)))
                    || !(super::review_preview::is_markdown(&path)
                        || super::review_image::is_image(&path))
                {
                    return;
                }
                let mut off: Vec<String> = detail["viewer"]["preview_off_files"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter(|file| *file != path)
                    .map(str::to_owned)
                    .collect();
                if !on {
                    off.push(path.clone());
                }
                off.sort();
                off.dedup();
                update.preview_off_files = Some(off.clone());
                preview = Some((path, on, off));
                ClientMsg::SetReviewViewerState(Box::new(update))
            }
            Edit::Changes { rev, thread } => {
                let view = format!("round:{rev}");
                if !options(detail).iter().any(|choice| choice.id == view) {
                    return;
                }
                let Some(path) = detail["threads"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|item| item["id"].as_u64() == Some(thread))
                    .and_then(|item| item["path"].as_str())
                else {
                    return;
                };
                jump_after = Some((path.to_owned(), thread));
                update.view = Some(view);
                ClientMsg::SetReviewViewerState(Box::new(update))
            }
            Edit::View(ref view) | Edit::LinkedView(ref view, _) => {
                if !options(detail).iter().any(|choice| choice.id == *view) {
                    return;
                }
                if let Edit::LinkedView(_, Some(thread)) = &edit {
                    jump_after = detail["threads"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|item| item["id"].as_u64() == Some(*thread))
                        .and_then(|item| item["path"].as_str())
                        .map(|path| (path.to_owned(), *thread));
                }
                update.view = Some(view.clone());
                ClientMsg::SetReviewViewerState(Box::new(update))
            }
            Edit::Layout(choice) => {
                if !matches!(choice.as_str(), LINE_BY_LINE | SIDE_BY_SIDE)
                    || layout(&detail["viewer"]) == choice
                {
                    return;
                }
                update.layout = Some(choice);
                ClientMsg::SetReviewViewerState(Box::new(update))
            }
            Edit::Context(context) => {
                if !CONTEXT_CHOICES.contains(&context) {
                    return;
                }
                update.context = Some(context);
                ClientMsg::SetReviewViewerState(Box::new(update))
            }
            Edit::Viewed(path, value) => {
                if !detail["files"]
                    .as_array()
                    .is_some_and(|files| files.iter().any(|file| file.as_str() == Some(&path)))
                {
                    return;
                }
                let mut files: Vec<String> = detail["viewer"]["viewed_files"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                files.retain(|file| *file != path);
                if value {
                    files.push(path.clone());
                    next = next_file(detail, &path);
                } else {
                    next = Some(path);
                }
                files.sort();
                files.dedup();
                update.viewed_files = Some(files);
                ClientMsg::SetReviewViewerState(Box::new(update))
            }
        };
        self.ui.review_viewer.errors.remove(&review);
        let seq = self.backend.command(command);
        self.ui.review_viewer.requests.insert(
            seq,
            Pending {
                review,
                next_file: next,
                linked_view,
                jump_after,
                pin,
                preview,
                generation: self.ui.review.generation,
            },
        );
    }
    pub fn review_viewer_result(&mut self, seq: u64, result: &Result<Option<u64>, String>) {
        let Some(pending) = self.ui.review_viewer.requests.remove(&seq) else {
            return;
        };
        if let Err(error) = result {
            self.ui
                .review_viewer
                .errors
                .insert(pending.review, error.clone());
            if pending.linked_view
                && self.ui.route == Route::Review(pending.review)
                && self.ui.review.generation == pending.generation
                && !self.ui.review.file.is_empty()
            {
                self.load_review_diff();
            }
            return;
        }
        if let Some((path, on, off)) = pending.preview {
            if super::review_preview::is_markdown(&path) {
                let scope = self.session_memory_scope.as_deref();
                let paths = self
                    .ui
                    .review_viewer
                    .markdown_on
                    .entry(pending.review)
                    .or_insert_with(|| {
                        super::review_preview::load_markdown_on(scope, pending.review)
                    });
                if on {
                    paths.insert(path);
                } else {
                    paths.remove(&path);
                }
                super::review_preview::save_markdown_on(scope, pending.review, paths);
            }
            if self.ui.review.id == Some(pending.review) {
                self.ui.review.detail["viewer"]["preview_off_files"] = serde_json::json!(off);
            }
            return;
        }
        if self.ui.route != Route::Review(pending.review) {
            return;
        }
        if let Some(pin) = pending.pin {
            self.ui.review.detail["viewer"]["pinned_rev"] = Value::from(pin);
            return;
        }
        let mut navigated = false;
        if self.ui.review.generation == pending.generation {
            if let Some((path, thread)) = pending.jump_after {
                self.ui.review.file = path.clone();
                self.ui.review_viewer.thread_jump = Some((pending.review, path, thread));
                navigated = true;
            }
            if let Some(file) = pending.next_file {
                self.ui.review.file = file;
                navigated = true;
            }
        }
        self.review_edit(reviews::Edit::Refresh);
        if navigated {
            self.cancel_review_scroll_restore();
            self.ui.review.stack.rescroll();
        }
    }

    /// Opens a viewed file whose click arrived while the viewer was busy.
    pub fn retry_pending_review_open(&mut self) {
        let Some((review, path)) = self.ui.review_viewer.pending_open.take() else {
            return;
        };
        if self.ui.review.id != Some(review) || self.ui.route != Route::Review(review) {
            return;
        }
        if self.review_viewer_busy(review) || self.ui.review.busy {
            self.ui.review_viewer.pending_open = Some((review, path));
            return;
        }
        if viewed(&self.ui.review.detail, &path) {
            self.review_viewer_edit(Edit::OpenFile(path));
        } else {
            self.ui.review.file = path;
            self.ui.review.stack.rescroll();
        }
    }
}
/// `.review-select`: a muted label beside its `select`, 5px apart.
const SELECT_LABEL_GAP: f32 = 5.0;
const SELECT_SIZE: f32 = 11.0;
const SELECT_LABEL_LINE: f32 = 1.5;
/// Chromium's `line-height: normal` for an 11px menulist, which sets its 22px height.
const SELECT_LINE: f32 = 16.0;
const SELECT_PADDING: [f32; 2] = [2.0, 6.0];
/// Chromium indents a select's text 4px past its padding.
const MENULIST_INSET: f32 = 4.0;
/// What a Chromium menulist adds to its widest option: sides, border, inset and arrow.
const SELECT_CHROME: f32 = 34.0;
/// `.review-actions { gap: 7px }`.
const ACTIONS_GAP: f32 = 7.0;
const NOTICE_GAP: f32 = 7.0;

/// A `.review-select`: the label, then a `select` as wide as Chromium sizes it.
/// The width `selects` lays out to, labels and gaps included.
pub fn selects_width(app: &App) -> f32 {
    let d = app.ui.design;
    let detail = &app.ui.review.detail;
    let widest = |labels: Vec<String>| {
        labels
            .iter()
            .map(|label| super::ellipsis::width(label, SELECT_SIZE, d.font()))
            .fold(0.0_f32, f32::max)
            .ceil()
    };
    let contexts = CONTEXT_CHOICES
        .iter()
        .map(|value| {
            if *value == ALL_CONTEXT {
                "all".to_owned()
            } else {
                value.to_string()
            }
        })
        .collect();
    let groups = [
        (
            "view",
            widest(
                options(detail)
                    .into_iter()
                    .map(|choice| choice.label)
                    .collect(),
            ),
        ),
        (
            "layout",
            widest(vec!["unified".into(), "side by side".into()]),
        ),
        ("context", widest(contexts)),
    ];
    let total: f32 = groups
        .iter()
        .map(|(label, widest)| {
            super::ellipsis::width(label, SELECT_SIZE, d.font())
                + SELECT_LABEL_GAP
                + widest
                + SELECT_CHROME
        })
        .sum();
    total + ACTIONS_GAP * (groups.len() as f32 - 1.0)
}

fn header_select<'a>(
    d: design::Design,
    label: &'a str,
    choices: Vec<Choice>,
    selected: &str,
    on_select: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let widest = choices
        .iter()
        .map(|choice| super::ellipsis::width(&choice.label, SELECT_SIZE, d.font()))
        .fold(0.0_f32, f32::max);
    let current = choices.iter().find(|choice| choice.id == selected).cloned();
    let padding = design::inside_border(SELECT_PADDING, 1.0);
    let select = iced::widget::container(super::kit::native_select(
        super::select::pick_list(choices, current, move |choice| on_select(choice.id))
            .width(iced::Fill)
            .font(d.font())
            .text_size(SELECT_SIZE)
            .text_line_height(iced::widget::text::LineHeight::Absolute(SELECT_LINE.into()))
            .padding(iced::Padding {
                left: padding.left + MENULIST_INSET,
                ..padding
            })
            .style(|theme, status| {
                let d = design::Design::of(theme);
                iced::widget::pick_list::Style {
                    background: d.color("panel-2").into(),
                    border: iced::Border {
                        color: d.color("line"),
                        width: 1.0,
                        radius: d.px("radius-field").into(),
                    },
                    text_color: d.color("text"),
                    ..design::field_select(theme, status)
                }
            })
            .menu_style(design::menu),
        d,
    ))
    .width(widest.ceil() + SELECT_CHROME);
    row![
        txt(d, label, SELECT_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(SELECT_LABEL_LINE))
            .color(d.color("muted")),
        select
    ]
    .spacing(SELECT_LABEL_GAP)
    .align_y(iced::Center)
    .into()
}

/// The view, layout and context selects at the start of `.review-actions`.
pub fn selects(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let detail = &app.ui.review.detail;
    let current = detail["viewer"]["view"].as_str().unwrap_or_default();
    let context = detail["viewer"]["context"]
        .as_u64()
        .unwrap_or(reviews::DEFAULT_CONTEXT)
        .to_string();
    let contexts: Vec<Choice> = CONTEXT_CHOICES
        .iter()
        .map(|value| Choice {
            id: value.to_string(),
            label: if *value == ALL_CONTEXT {
                "all".into()
            } else {
                value.to_string()
            },
        })
        .collect();
    let layouts = vec![
        Choice {
            id: LINE_BY_LINE.into(),
            label: "unified".into(),
        },
        Choice {
            id: SIDE_BY_SIDE.into(),
            label: "side by side".into(),
        },
    ];
    row![
        header_select(d, "view", options(detail), current, |id| {
            Message::Ui(Action::ReviewViewer(Edit::View(id)))
        }),
        header_select(d, "layout", layouts, layout(&detail["viewer"]), |id| {
            Message::Ui(Action::ReviewViewer(Edit::Layout(id)))
        }),
        header_select(d, "context", contexts, &context, |id| {
            Message::Ui(Action::ReviewViewer(Edit::Context(
                id.parse().unwrap_or_default(),
            )))
        }),
    ]
    .spacing(ACTIONS_GAP)
    .align_y(iced::Center)
    .into()
}

/// Rounded update notices floated over the line between the review head and
/// the diff, so one appearing never pushes the diff down: the view being
/// read, a newer revision, a moved worktree, and a failed viewer write.
pub fn notices(app: &App) -> Option<Element<'_, Message>> {
    let d = app.ui.design;
    let detail = &app.ui.review.detail;
    let current = detail["viewer"]["view"].as_str().unwrap_or_default();
    let selected_label = options(detail)
        .into_iter()
        .find(|choice| choice.id == current)
        .map_or_else(|| current.to_owned(), |choice| choice.label);
    let dismissed = &app.ui.review_viewer.dismissed;
    let mut body = column![].spacing(NOTICE_GAP).align_x(iced::Center);
    let mut any = false;
    let view_key = notice_key("view", current);
    if !current.is_empty() && !dismissed.contains(&view_key) {
        any = true;
        body = body.push(pill(
            d,
            "amber",
            row![
                txt(d, format!("You are viewing {selected_label}"), 11.0),
                forms::action(
                    app,
                    "Back to the working tree",
                    Action::ReviewViewer(Edit::View(String::new())),
                    app.review_viewer_busy(app.ui.review.id.unwrap_or_default())
                )
            ]
            .spacing(9)
            .align_y(iced::Center)
            .into(),
            Some(view_key),
        ));
    }
    let latest = detail["latest_rev"].as_u64().unwrap_or_default();
    let pinned = detail["viewer"]["pinned_rev"]
        .as_u64()
        .unwrap_or_default()
        .max(1);
    let rev_key = notice_key("rev", &latest.to_string());
    if latest > pinned && !dismissed.contains(&rev_key) {
        let pending = detail["pending_files"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default();
        any = true;
        body = body.push(pill(
            d,
            "blue",
            row![
                txt(
                    d,
                    format!("New agent changes in Rev {latest} · {pending} files"),
                    11.0
                )
                .color(d.color("bright")),
                forms::action(
                    app,
                    "Advance",
                    Action::ReviewViewer(Edit::Advance),
                    app.review_viewer_busy(app.ui.review.id.unwrap_or_default())
                        || app.ui.review.busy
                )
            ]
            .spacing(9)
            .align_y(iced::Center)
            .into(),
            Some(rev_key),
        ));
    }
    let stale_key = notice_key("stale", &app.ui.review.changed_files.join(","));
    if !dismissed.contains(&stale_key) {
        if let Some(notice) = super::review_live::notice(app) {
            any = true;
            body = body.push(pill(d, "green", notice, Some(stale_key)));
        }
    }
    if let Some(error) = app
        .ui
        .review
        .id
        .and_then(|id| app.ui.review_viewer.errors.get(&id))
    {
        any = true;
        body = body.push(pill(
            d,
            "red",
            txt(d, error, 12.0).color(d.color("red")).into(),
            None,
        ));
    }
    any.then(|| body.into())
}

/// Names a notice by what it reports, so dismissing it lasts until that
/// changes.
fn notice_key(kind: &str, subject: &str) -> String {
    format!("{kind}:{subject}")
}

const PILL_PADDING: iced::Padding = iced::Padding {
    top: 5.0,
    right: 6.0,
    bottom: 5.0,
    left: 12.0,
};
const PILL_GAP: f32 = 8.0;
const PILL_DOT: f32 = 6.0;
const PILL_CLOSE_SIZE: f32 = 13.0;
const PILL_FILL_ALPHA: f32 = 0.96;
const PILL_EDGE_ALPHA: f32 = 0.4;
const PILL_RADIUS: f32 = 999.0;

fn pill<'a>(
    d: design::Design,
    tone: &str,
    content: Element<'a, Message>,
    dismiss: Option<String>,
) -> Element<'a, Message> {
    let accent = d.color(tone);
    let mut line = row![super::shell::dot(accent, PILL_DOT), content]
        .spacing(PILL_GAP)
        .align_y(iced::Center);
    if let Some(key) = dismiss {
        line = line.push(
            iced::widget::button(txt(d, "×", PILL_CLOSE_SIZE).color(d.color("muted")))
                .padding([0, 4])
                .style(design::quiet)
                .on_press(Message::Ui(Action::ReviewViewer(Edit::DismissNotice(key)))),
        );
    }
    let fill = iced::Color {
        a: PILL_FILL_ALPHA,
        ..d.color("panel-2")
    };
    iced::widget::container(line)
        .padding(PILL_PADDING)
        .style(move |_| iced::widget::container::Style {
            background: Some(fill.into()),
            border: iced::Border {
                color: iced::Color {
                    a: PILL_EDGE_ALPHA,
                    ..accent
                },
                width: 1.0,
                radius: PILL_RADIUS.into(),
            },
            shadow: d.shadow("shadow-md"),
            ..Default::default()
        })
        .into()
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn a_dismissed_notice_returns_when_what_it_reports_changes() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(4);
        app.ui.review.detail = json!({"review":{"id":4},"latest_rev":3,"viewer":{"pinned_rev":2}});
        assert!(notices(&app).is_some());
        app.review_viewer_edit(Edit::DismissNotice(notice_key("rev", "3")));
        assert!(notices(&app).is_none());
        app.ui.review.detail["latest_rev"] = json!(4);
        assert!(notices(&app).is_some(), "a newer revision shows again");
    }
    #[test]
    fn a_revision_link_keeps_its_thread_queued_through_the_render_refresh() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(4);
        app.ui.route = Route::Review(4);
        app.ui.review.detail = json!({
            "review": {"id":4}, "files":["notes.md"],
            "revisions":[{"rev":3,"kind":"sent"},{"rev":3,"kind":"received"}],
            "threads":[{"id":7,"path":"notes.md"}]
        });
        app.review_viewer_edit(Edit::Changes { rev: 3, thread: 7 });
        let seq = *app.ui.review_viewer.requests.keys().next().unwrap();
        assert!(app.ui.review_viewer.thread_jump.is_none());
        app.review_viewer_result(seq, &Ok(None));
        assert_eq!(app.ui.review.file, "notes.md");
        assert_eq!(
            app.ui.review_viewer.thread_jump,
            Some((4, "notes.md".into(), 7))
        );
        assert!(app.ui.review.busy);
    }

    #[test]
    fn a_viewed_file_clicked_while_busy_opens_once_the_viewer_is_free() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(4);
        app.ui.route = Route::Review(4);
        app.ui.review.file = "a".into();
        app.ui.review.detail = json!({
            "review": {"id": 4}, "files": ["a", "b"],
            "viewer": {"viewed_files": ["b"]}
        });
        app.review_viewer_edit(Edit::Viewed("a".into(), true));
        let first = *app.ui.review_viewer.requests.keys().next().unwrap();
        app.review_viewer_edit(Edit::OpenFile("b".into()));
        assert_eq!(app.ui.review_viewer.requests.len(), 1);
        assert_eq!(app.ui.review_viewer.pending_open, Some((4, "b".into())));

        app.ui.review_viewer.requests.remove(&first);
        app.retry_pending_review_open();
        assert!(app.ui.review_viewer.pending_open.is_none());
        let pending = app.ui.review_viewer.requests.values().next().unwrap();
        assert_eq!(pending.next_file.as_deref(), Some("b"));
    }

    #[test]
    fn opening_a_file_from_the_rail_is_not_undone_by_the_scroll_restore() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(4);
        app.ui.route = Route::Review(4);
        app.ui.review.file = "a".into();
        app.ui.review.detail = json!({
            "review": {"id": 4}, "files": ["a", "b"],
            "viewer": {"viewed_files": ["b"]}
        });
        app.record_review_scroll(4, 900.0);
        app.review_viewer_edit(Edit::OpenFile("b".into()));
        let seq = *app.ui.review_viewer.requests.keys().next().unwrap();
        app.review_viewer_result(seq, &Ok(None));
        assert_eq!(app.ui.review.file, "b");
        assert!(!app.review_scroll_restoring(4));
    }

    #[test]
    fn review_rail_collapse_preference_matches_dashboard_storage() {
        assert!(!rail_collapsed(None));
        assert!(!rail_collapsed(Some("true")));
        assert_eq!(rail_state(true), "1");
        assert_eq!(rail_state(false), "0");
        for collapsed in [true, false] {
            assert_eq!(rail_collapsed(Some(rail_state(collapsed))), collapsed);
        }
    }

    #[test]
    fn preview_preferences_wait_for_ack_and_do_not_navigate() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(4);
        app.ui.route = Route::Review(4);
        app.ui.review.file = "notes.md".into();
        app.ui.review.detail = json!({"review":{"id":4},"files":["notes.md"],"viewer":{}});
        app.review_viewer_edit(Edit::Preview("notes.md".into(), true));
        let seq = *app.ui.review_viewer.requests.keys().next().unwrap();
        assert!(!super::super::review_preview::enabled(&app));
        app.review_viewer_result(seq, &Err("Refused".into()));
        assert!(!super::super::review_preview::enabled(&app));
        app.review_viewer_edit(Edit::Preview("notes.md".into(), true));
        let seq = *app.ui.review_viewer.requests.keys().next().unwrap();
        let generation = app.ui.review.generation;
        app.review_viewer_result(seq, &Ok(None));
        assert!(super::super::review_preview::enabled(&app));
        assert_eq!(app.ui.review.generation, generation);
        app.review_viewer_edit(Edit::Preview("notes.md".into(), false));
        let seq = *app.ui.review_viewer.requests.keys().next().unwrap();
        app.ui.route = Route::Sessions;
        app.review_viewer_result(seq, &Ok(None));
        assert_eq!(app.ui.route, Route::Sessions);
        assert!(!super::super::review_preview::enabled(&app));
        assert_eq!(
            app.ui.review.detail["viewer"]["preview_off_files"],
            json!(["notes.md"])
        );
    }
    #[test]
    fn revision_choices_require_both_round_snapshots_and_keep_missing_selection() {
        let detail = json!({"viewer":{"view":"round:8"},"revisions":[{"rev":2,"kind":"received"},{"rev":1,"kind":"sent"},{"rev":2,"kind":"sent"}]});
        let keys: Vec<_> = options(&detail)
            .into_iter()
            .map(|choice| choice.id)
            .collect();
        assert_eq!(
            keys,
            ["", "round:8", "sent:1", "round:2", "delta:2", "cum:2", "sent:2"]
        );
    }
    #[test]
    fn layout_change_accepts_dashboard_values_and_keeps_the_saved_value_on_failure() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(4);
        app.ui.route = Route::Review(4);
        app.ui.review.detail = json!({"review":{"id":4},"viewer":{"layout":SIDE_BY_SIDE}});

        app.review_viewer_edit(Edit::Layout("invalid".into()));
        app.review_viewer_edit(Edit::Layout(SIDE_BY_SIDE.into()));
        assert!(!app.review_viewer_busy(4));

        app.review_viewer_edit(Edit::Layout(LINE_BY_LINE.into()));
        let seq = *app.ui.review_viewer.requests.keys().next().unwrap();
        app.review_viewer_result(seq, &Err("Save failed".into()));
        assert_eq!(layout(&app.ui.review.detail["viewer"]), SIDE_BY_SIDE);
        assert!(!app.review_viewer_busy(4));
    }
    #[test]
    fn viewer_save_waits_for_ack_and_does_not_override_later_navigation() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(4);
        app.ui.route = Route::Review(4);
        app.ui.review.file = "a".into();
        app.ui.review.detail = json!({"review":{"id":4},"files":["a","b","c"],"viewer":{"context":10,"viewed_files":["c"]}});
        app.review_viewer_edit(Edit::Context(99));
        assert!(!app.review_viewer_busy(4));
        app.review_viewer_edit(Edit::Context(20));
        let seq = *app.ui.review_viewer.requests.keys().next().unwrap();
        app.review_viewer_edit(Edit::Context(50));
        assert_eq!(app.ui.review_viewer.requests.len(), 1);
        assert_eq!(app.ui.review.detail["viewer"]["context"], 10);
        app.review_viewer_result(seq, &Err("Save failed".into()));
        assert_eq!(app.ui.review.detail["viewer"]["context"], 10);
        app.review_viewer_edit(Edit::Viewed("a".into(), true));
        let seq = *app.ui.review_viewer.requests.keys().next().unwrap();
        assert_eq!(app.ui.review.file, "a");
        app.review_viewer_result(seq, &Ok(None));
        assert_eq!(app.ui.review.file, "b");
        app.ui.review.busy = false;
        app.ui.review.detail =
            json!({"review":{"id":4},"files":["a","b","c"],"viewer":{"viewed_files":[]}});
        app.review_viewer_edit(Edit::Viewed("a".into(), true));
        let seq = *app.ui.review_viewer.requests.keys().next().unwrap();
        app.ui.review.file = "c".into();
        app.ui.review.generation += 1;
        app.review_viewer_result(seq, &Ok(None));
        assert_eq!(app.ui.review.file, "c");
        app.ui.review.busy = false;
        app.ui.review.detail =
            json!({"review":{"id":4},"latest_rev":2,"viewer":{"pinned_rev":1,"view":""}});
        let requests = app.ui.next_request;
        app.review_viewer_edit(Edit::Pin(2));
        let seq = *app.ui.review_viewer.requests.keys().next().unwrap();
        app.review_viewer_result(seq, &Ok(None));
        assert_eq!(app.ui.review.detail["viewer"]["pinned_rev"], 2);
        assert_eq!(app.ui.next_request, requests);
    }
}
