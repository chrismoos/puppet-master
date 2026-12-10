use super::{
    design,
    shell::txt,
    state::{Action, Request, Route},
};
use crate::{App, Message};
use iced::{
    font::Weight,
    widget::{column, container, row, scrollable, space, stack, Text},
    Element, Fill,
};
use pm_protocol::domain::SessionState;
use serde_json::Value;

pub(super) const DEFAULT_CONTEXT: u64 = 10;

#[derive(Default)]
pub struct Reader {
    pub id: Option<u64>,
    pub generation: u64,
    pub detail: Value,
    pub busy: bool,
    pub dirty: bool,
    pub metadata_dirty: bool,
    restore_thread: bool,
    pub rendered_rev: u64,
    pub last_tree_check: i64,
    pub changed_files: Vec<String>,
    pub error: String,
    pub file: String,
    pub diff: super::review_diff::Diff,
    pub snapshot: Option<u64>,
    pub live_snapshot: Option<u64>,
    pub preview: super::review_preview::Preview,
    pub requested_thread: Option<u64>,
    requested_view: Option<String>,
    pub image: super::review_image::Comparison,
    pub deleted_files: std::collections::BTreeSet<String>,
    pub stack: super::review_stack::Stack,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Target {
    pub file: Option<String>,
    pub view: Option<String>,
    pub thread: Option<u64>,
}

#[derive(Debug, Clone)]
pub enum Edit {
    Open(u64),
    OpenTab(u64),
    OpenAt(u64, Target),
    Refresh,
    File(String),
    JumpThread(u64),
}
fn snapshot(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}
pub fn include_thread_files(detail: &mut Value) {
    let Some(existing) = detail["files"].as_array() else {
        return;
    };
    let mut seen: std::collections::HashSet<_> =
        existing.iter().filter_map(Value::as_str).collect();
    let extra: Vec<_> = detail["threads"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|thread| thread["path"].as_str())
        .filter(|path| !path.is_empty() && seen.insert(path))
        .map(|path| Value::String(path.to_owned()))
        .collect();
    if let Some(files) = detail["files"].as_array_mut() {
        files.extend(extra);
    }
}

#[cfg(any(test, target_arch = "wasm32"))]
fn browser_tab_url(
    base: &str,
    session: u64,
    tab: crate::WebSessionTab,
) -> Result<url::Url, url::ParseError> {
    let mut url = url::Url::parse(base)?;
    let query = match tab {
        crate::WebSessionTab::Agent => "tab=agent".to_owned(),
        crate::WebSessionTab::Shell(id) => format!("tab={id}"),
        crate::WebSessionTab::Review(id) => format!("tab=review%3A{id}&focus=1"),
    };
    url.set_fragment(Some(&format!("/session/{session}?{query}")));
    Ok(url)
}

impl App {
    fn open_review_tab(&mut self, review: u64) {
        #[cfg(not(target_arch = "wasm32"))]
        self.review_edit(Edit::Open(review));

        #[cfg(target_arch = "wasm32")]
        if let Some((window, session)) = web_sys::window().zip(self.session) {
            if let Ok(base) = window.location().href() {
                if let Ok(url) =
                    browser_tab_url(&base, session, crate::WebSessionTab::Review(review))
                {
                    let _ = window.open_with_url_and_target_and_features(
                        url.as_str(),
                        "_blank",
                        "noopener,noreferrer",
                    );
                }
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn replace_review_url(&self) {
        let Some((window, session)) = web_sys::window().zip(self.session) else {
            return;
        };
        let tab = self
            .session_memory
            .terminal_tabs
            .get(&session)
            .and_then(|id| self.terminals.get(id))
            .filter(|terminal| {
                terminal.session_id == session
                    && terminal.kind == pm_protocol::domain::TerminalKind::Shell
            })
            .map_or(crate::WebSessionTab::Agent, |terminal| {
                crate::WebSessionTab::Shell(terminal.id)
            });
        if let (Ok(base), Ok(history)) = (window.location().href(), window.history()) {
            if let Ok(url) = browser_tab_url(&base, session, tab) {
                let _ = history.replace_state_with_url(
                    &wasm_bindgen::JsValue::NULL,
                    "",
                    Some(url.as_str()),
                );
            }
        }
    }
}

impl App {
    pub fn review_edit(&mut self, edit: Edit) {
        match edit {
            Edit::OpenTab(id) => self.open_review_tab(id),
            Edit::Open(id) | Edit::OpenAt(id, _) => {
                let target = match edit {
                    Edit::OpenAt(_, target) => target,
                    _ => Target::default(),
                };
                let explicit =
                    target.file.is_some() || target.thread.is_some() || target.view.is_some();
                self.arm_review_scroll_restore(id, explicit);
                let file = target.file.unwrap_or_else(|| {
                    if self.ui.review.id == Some(id) {
                        self.ui.review.file.clone()
                    } else {
                        String::new()
                    }
                });
                let generation = self.ui.review.generation.wrapping_add(1);
                let reopened = self.ui.review.id == Some(id);
                let (stack, detail) = if reopened {
                    (
                        std::mem::take(&mut self.ui.review.stack),
                        std::mem::take(&mut self.ui.review.detail),
                    )
                } else {
                    Default::default()
                };
                self.ui.review = Reader {
                    file,
                    id: Some(id),
                    generation,
                    busy: true,
                    restore_thread: !explicit && self.ui.route != Route::Review(id),
                    requested_thread: target.thread,
                    requested_view: target.view,
                    stack,
                    detail,
                    ..Default::default()
                };
                self.ui.route = Route::Review(id);
                self.ui.overlay = None;
                self.activate_visible();
                self.api(
                    Request::ReviewDetail(id, generation),
                    "GET",
                    &format!("api/reviews/{id}"),
                    None,
                );
            }
            Edit::Refresh => {
                if let Some(id) = self.ui.review.id {
                    self.review_edit(Edit::Open(id));
                }
            }
            Edit::JumpThread(thread_id) => {
                self.jump_review_thread(thread_id, true);
            }
            Edit::File(path) => {
                self.cancel_review_scroll_restore();
                self.cancel_review_advance();
                self.ui.review_viewer.thread_jump = None;
                self.ui.review_viewer.pending_open = None;
                self.ui.review.stack.rescroll();
                if !self.ui.review.detail["files"]
                    .as_array()
                    .is_some_and(|files| files.iter().any(|file| file.as_str() == Some(&path)))
                {
                    return;
                }
                if super::review_viewer::viewed(&self.ui.review.detail, &path) {
                    self.review_viewer_edit(super::review_viewer::Edit::OpenFile(path));
                } else {
                    self.ui.review.file = path;
                    self.load_review_diff();
                }
            }
        }
    }
    fn jump_review_thread(&mut self, thread_id: u64, persist: bool) -> bool {
        self.cancel_review_advance();
        let Some(review) = self.ui.review.id else {
            return false;
        };
        let detail = &self.ui.review.detail;
        let Some(thread) = detail["threads"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|thread| thread["id"].as_u64() == Some(thread_id))
        else {
            return false;
        };
        let Some(position) = super::review_attention::position(detail, thread) else {
            return false;
        };
        let path = thread["path"].as_str().unwrap().to_owned();
        self.ui.review_viewer.landed_thread = Some((review, position));
        self.ui.review.stack.unfold(&path);
        if self.ui.review.file != path
            || super::review_viewer::viewed(&self.ui.review.detail, &path)
        {
            self.review_edit(Edit::File(path.clone()));
        }
        self.ui.review_viewer.thread_jump = Some((review, path, thread_id));
        if persist {
            self.backend
                .command(pm_protocol::domain::ClientMsg::SetReviewViewerState(
                    Box::new(pm_protocol::domain::ReviewViewerStateUpdate {
                        review_id: review,
                        last_thread_id: Some(thread_id),
                        ..Default::default()
                    }),
                ));
        }
        true
    }

    pub fn walk_review_threads(&mut self, previous: bool) {
        let Some(review) = self.ui.review.id else {
            return;
        };
        if self.ui.review.busy || self.review_viewer_busy(review) {
            return;
        }
        let from = self
            .ui
            .review_viewer
            .landed_thread
            .filter(|(id, _)| *id == review)
            .map(|(_, position)| position);
        if let Some(target) = super::review_attention::step(&self.ui.review.detail, from, previous)
        {
            self.review_edit(Edit::JumpThread(target.id));
        }
    }

    fn advance_resolved_thread(&mut self) {
        let Some((review, from)) = self.ui.review_viewer.advance_after_resolve else {
            return;
        };
        if self.ui.route != Route::Review(review) {
            self.ui.review_viewer.advance_after_resolve = None;
            return;
        }
        let detail = &self.ui.review.detail;
        if self.ui.review.busy
            || detail["review"].is_null()
            || self.review_viewer_busy(review)
            || super::review_attention::still_open(detail, from.id)
        {
            return;
        }
        self.ui.review_viewer.advance_after_resolve = None;
        if let Some(target) = super::review_attention::step(detail, Some(from), false) {
            self.review_edit(Edit::JumpThread(target.id));
        }
    }

    pub fn poll_review_thread_jump(&mut self) -> iced::Task<Message> {
        self.advance_resolved_thread();
        self.retry_pending_review_open();
        let Some((review, _, _)) = &self.ui.review_viewer.thread_jump else {
            return iced::Task::none();
        };
        if self.ui.route != Route::Review(*review) {
            self.ui.review_viewer.thread_jump = None;
            return iced::Task::none();
        }
        if self.ui.review.busy
            || self.ui.review.preview.busy
            || self.ui.review.stack.busy
            || self.ui.review_viewer.pending_open.is_some()
            || self.review_viewer_busy(*review)
        {
            return iced::Task::none();
        }
        let (review, path, thread) = self.ui.review_viewer.thread_jump.clone().unwrap();
        if self.ui.review.file != path {
            self.ui.review_viewer.thread_jump = None;
            return iced::Task::none();
        }
        if let Some(top) = super::review_stack::unbuilt_section_top(review, &path) {
            self.ui.review.stack.viewport.0 = top;
            return super::scroll_reveal::snap(
                super::review_stack::SCROLL_ID,
                super::review_stack::file_id(&path),
            );
        }
        self.ui.review_viewer.thread_jump = None;
        let target = super::review_comments::thread_card_id(thread);
        iced::Task::batch([
            super::scroll_reveal::reveal(super::review_comments::THREAD_SCROLL_ID, target.clone()),
            super::scroll_reveal::reveal_below(
                super::review_stack::SCROLL_ID,
                target.clone(),
                super::review_sticky::pinned_head_height(),
            ),
            super::scroll_reveal::reveal(super::review_document_view::SCROLL_ID, target),
        ])
    }

    pub(super) fn load_review_diff(&mut self) {
        let Some(id) = self.ui.review.id else {
            return;
        };
        self.ui.review.generation = self.ui.review.generation.wrapping_add(1);
        self.ui.review.busy = true;
        self.ui.review.error.clear();
        self.ui.review.rendered_rev = self.ui.review.detail["latest_rev"]
            .as_u64()
            .unwrap_or_default();
        self.ui.review.changed_files.clear();
        self.ui.review.last_tree_check = 0;
        self.ui.review.snapshot = None;
        self.ui.review.live_snapshot = None;
        self.ui.review.diff = super::review_diff::Diff::default();
        self.ui.review.preview = Default::default();
        self.ui.review.image = Default::default();
        self.load_review_images();
        let viewer = &self.ui.review.detail["viewer"];
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        query.append_pair("view", viewer["view"].as_str().unwrap_or_default());
        query.append_pair(
            "context",
            &viewer["context"]
                .as_u64()
                .unwrap_or(DEFAULT_CONTEXT)
                .to_string(),
        );
        query.append_pair("file", &self.ui.review.file);
        self.load_review_preview();
        self.api(
            Request::ReviewDiff(id, self.ui.review.generation),
            "GET",
            &format!("api/reviews/{id}/diff?{}", query.finish()),
            None,
        );
    }
    pub fn review_detail_result(&mut self, id: u64, generation: u64, mut detail: Value) {
        if self.ui.review.id != Some(id) || self.ui.review.generation != generation {
            return;
        }
        self.ui.review.busy = false;
        include_thread_files(&mut detail);
        let files = detail["files"].as_array();
        if !files.is_some_and(|files| {
            files
                .iter()
                .any(|file| file.as_str() == Some(&self.ui.review.file))
        }) {
            self.ui.review.file = files
                .and_then(|files| files.first())
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into();
        }
        let requested_thread = self.ui.review.requested_thread.take();
        let saved_thread = std::mem::take(&mut self.ui.review.restore_thread)
            .then(|| detail["viewer"]["last_thread_id"].as_u64())
            .flatten()
            .filter(|&thread| thread != 0);
        self.ui
            .review_viewer
            .markdown_on
            .entry(id)
            .or_insert_with(|| {
                super::review_preview::load_markdown_on(self.session_memory_scope.as_deref(), id)
            });
        self.seed_review_drafts(id, &detail);
        self.ui.review.detail = detail;
        self.load_review_stack();
        let requested_view = self.ui.review.requested_view.take();
        if self.ui.route == Route::Review(id) {
            if let Some(view) = requested_view.filter(|view| {
                self.ui.review.detail["viewer"]["view"]
                    .as_str()
                    .unwrap_or_default()
                    != view
            }) {
                self.review_viewer_edit(super::review_viewer::Edit::LinkedView(
                    view,
                    requested_thread,
                ));
                if self.review_viewer_busy(id) {
                    return;
                }
            }
            if let Some(thread) = requested_thread.or(saved_thread) {
                let generation_before_jump = self.ui.review.generation;
                if self.jump_review_thread(thread, false)
                    && (self.ui.review.generation != generation_before_jump
                        || self.review_viewer_busy(id))
                {
                    return;
                }
            }
        }
        if !self.ui.review.file.is_empty() {
            self.load_review_diff();
        }
    }
    pub fn review_diff_result(&mut self, id: u64, generation: u64, render: Value) {
        if self.ui.review.id != Some(id) || self.ui.review.generation != generation {
            return;
        }
        self.ui.review.busy = false;
        let Some(text) = render["text"].as_str() else {
            self.ui.review.error = "The controller did not return a readable diff.".into();
            return;
        };
        self.ui.review.diff = super::review_diff::parse(text);
        if self.ui.review.diff.deleted_file {
            let file = self.ui.review.file.clone();
            self.ui.review.deleted_files.insert(file);
        } else {
            let file = &self.ui.review.file;
            self.ui.review.deleted_files.remove(file);
        }
        self.ui.review.snapshot = snapshot(&render["snapshot"]);
        self.ui.review.live_snapshot = snapshot(&render["live"]);
        if self.ui.route == Route::Review(id)
            && self.ui.review.detail["viewer"]["view"]
                .as_str()
                .unwrap_or_default()
                .is_empty()
        {
            if let Some(rev) = self.ui.review.detail["latest_rev"]
                .as_u64()
                .and_then(|rev| u32::try_from(rev).ok())
                .filter(|rev| *rev > 0)
            {
                self.review_viewer_edit(super::review_viewer::Edit::Pin(rev));
            }
        }
    }
}
/// `.review-head { padding: 11px 16px 10px }`; its strips sit 8px apart like the rows.
const HEAD_PADDING: iced::Padding = iced::Padding {
    top: 11.0,
    right: 16.0,
    bottom: 10.0,
    left: 16.0,
};
/// `.shell.is-focus-mode .review-head-top`: room for the exit control pinned top right.
const HEAD_TOP_RESERVE: f32 = 44.0;
const HEAD_GAP: f32 = 10.0;
const ACTIONS_GAP: f32 = 7.0;
const TITLE_SIZE: f32 = 14.0;
const BODY_SIZE: f32 = 13.0;
const RANGE_PADDING: [f32; 2] = [1.0, 8.0];
const HEAD_BOT_MARGIN: f32 = 8.0;
const META_SIZE: f32 = 11.0;
const SESSION_GAP: f32 = 6.0;
const STATE_DOT: f32 = 9.0;
const MESSAGE_PADDING: f32 = 14.0;
/// `.review-rail { padding: 9px 0 }`.
const RAIL_PADDING: f32 = 9.0;
const RAIL_BORDER: f32 = 1.0;
const RAIL_HEAD_PADDING: iced::Padding = iced::Padding {
    top: 2.0,
    right: 12.0,
    bottom: 8.0,
    left: 12.0,
};
const RAIL_HEAD_COLLAPSED_TOP: f32 = 2.0;
const RAIL_HEAD_SIZE: f32 = 10.5;
const RAIL_HEAD_GAP: f32 = 6.0;
const FOLD_SIZE: f32 = 11.0;
const FOLD_PADDING: [f32; 2] = [0.0, 1.0];
/// `.review-rail-file { padding: 5px 12px; border-left: 2px solid transparent }`.
const FILE_PADDING: iced::Padding = iced::Padding {
    top: 5.0,
    right: 12.0,
    bottom: 5.0,
    left: 14.0,
};
const FILE_SIZE: f32 = 11.5;
const FILE_GAP: f32 = 7.0;
const OPEN_GAP: f32 = 5.0;
const VIEWED_OPACITY: f32 = 0.5;
const DELETED_SIZE: f32 = 8.5;
const DELETED_PADDING: [f32; 2] = [0.0, 4.0];
const DELETED_FILL: f32 = 14.0;
const COUNT_SIZE: f32 = 9.5;
const COUNT_HEIGHT: f32 = 16.0;
const COUNT_SIDE: f32 = 4.0;
const PILL_RADIUS: f32 = 999.0;
/// How strongly a match count's pill is filled with amber, at rest and under the pointer.
const MATCH_FILL: f32 = 0.16;
const MATCH_FILL_HOVER: f32 = 0.32;

/// The dashboard's `readingLabel`: where the reader sits, named as the revision picker names it.
pub fn reading_label(pinned: u64) -> String {
    if pinned == 0 {
        "reading Rev 1 as sent".into()
    } else {
        format!("reading Rev {pinned}")
    }
}

fn meta<'a>(d: design::Design, value: impl Into<iced::widget::text::Fragment<'a>>) -> Text<'a> {
    txt(d, value, META_SIZE)
        .color(d.color("muted"))
        .wrapping(iced::widget::text::Wrapping::None)
}

/// `.review-head`: the title row with its counts and actions, then the files,
/// worktree, session and revision being read.
fn head(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let reader = &app.ui.review;
    let detail = &reader.detail;
    let review = &detail["review"];
    let id = reader.id.unwrap_or_default();
    let range = container(
        txt(d, review["label"].as_str().unwrap_or_default(), BODY_SIZE)
            .color(d.color("slate"))
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding(design::inside_border(RANGE_PADDING, 1.0))
    .clip(true)
    .style(move |_| container::Style {
        background: Some(d.color("panel-2").into()),
        border: iced::Border {
            color: d.color("line-soft"),
            width: 1.0,
            radius: d.px("radius-input").into(),
        },
        ..Default::default()
    });
    let mut top = row![
        txt(d, "Review", TITLE_SIZE)
            .font(d.weight(Weight::Bold))
            .color(d.color("bright")),
        range
    ]
    .spacing(HEAD_GAP)
    .align_y(iced::Center);
    let count = |key: &str| review[key].as_u64().unwrap_or_default();
    let range_padding = design::inside_border(RANGE_PADDING, 1.0);
    let mut left_width = super::ellipsis::width("Review", TITLE_SIZE, d.weight(Weight::Bold))
        + HEAD_GAP
        + super::ellipsis::width(
            review["label"].as_str().unwrap_or_default(),
            BODY_SIZE,
            d.font(),
        )
        + range_padding.left
        + range_padding.right;
    let chip_width = |label: &str| {
        let size = d.px("badge-size");
        let padding = design::inside_border(d.padding("badge-pad"), 1.0);
        super::ellipsis::width(&label.to_uppercase(), size, d.font())
            + label.chars().count() as f32 * d.em("badge-tracking") * size
            + padding.left
            + padding.right
    };
    for (key, suffix, state) in [
        ("draft_count", "draft", SessionState::Starting),
        ("answered_count", "your turn", SessionState::NeedsInput),
        ("open_count", "with agent", SessionState::Working),
        ("resolved_count", "resolved", SessionState::Idle),
    ] {
        let n = count(key);
        if n > 0 {
            let label = format!("{n} {suffix}");
            left_width += HEAD_GAP + chip_width(&label);
            top = top.push(super::shell::state_chip(d, state, Some(&label)));
        }
    }
    if detail["detached"].as_bool() == Some(true) {
        top = top.push(super::shell::state_chip(
            d,
            SessionState::Idle,
            Some("worktree gone"),
        ));
    }
    let busy = app.review_action_busy(id);
    let finished = review["state"].as_str() == Some("finished");
    let drafts = count("draft_count");
    let send_label = format!("Send {drafts} draft{}", if drafts == 1 { "" } else { "s" });
    let mut actions = row![super::review_viewer::selects(app)]
        .spacing(ACTIONS_GAP)
        .align_y(iced::Center);
    if drafts > 0 {
        actions = actions.push(super::shell::btn(
            d,
            &send_label,
            (!busy).then(|| {
                Message::Ui(Action::ReviewAction(super::review_actions::Edit::Run(
                    super::review_actions::Operation::Send(None),
                )))
            }),
            true,
        ));
    }
    let finishing = app.review_finishing(id);
    actions = actions
        .push(super::connection_editor::loud_button(
            d,
            if finishing {
                "Finishing…"
            } else {
                "Finish review"
            },
            (!busy && !finished).then(|| {
                Message::Ui(Action::ReviewAction(super::review_actions::Edit::Run(
                    super::review_actions::Operation::Finish,
                )))
            }),
        ))
        .push(super::shell::btn(
            d,
            "Back to session",
            (!finishing).then_some(Message::Ui(Action::Sessions)),
            false,
        ));
    let mut actions_width = super::review_viewer::selects_width(app)
        + 2.0 * ACTIONS_GAP
        + super::shell::btn_width(d, "Finish review")
        + super::shell::btn_width(d, "Back to session");
    if drafts > 0 {
        actions_width += ACTIONS_GAP + super::shell::btn_width(d, &send_label);
    }
    let available =
        app.ui.viewport.width - HEAD_PADDING.left - HEAD_PADDING.right - HEAD_TOP_RESERVE;
    let top: Element<'_, Message> = if left_width + HEAD_GAP + actions_width > available {
        column![top, row![space::horizontal(), actions]]
            .spacing(HEAD_GAP)
            .into()
    } else {
        top.push(space::horizontal()).push(actions).into()
    };
    let top = container(top).padding(iced::Padding {
        right: HEAD_TOP_RESERVE,
        ..Default::default()
    });
    let files = detail["files"].as_array().map(Vec::len).unwrap_or_default();
    let place = if review["mode"].as_str() == Some("file") {
        "single file".to_owned()
    } else {
        review["worktree"].as_str().unwrap_or_default().to_owned()
    };
    let mut bottom = row![
        meta(d, format!("{files} files")),
        meta(d, "·"),
        meta(d, place)
    ]
    .spacing(HEAD_GAP)
    .align_y(iced::Center);
    if let Some(session) = review["session_id"]
        .as_u64()
        .and_then(|id| app.sessions.get(&id))
    {
        bottom = bottom.push(meta(d, "·")).push(
            row![
                super::shell::dot(super::shell::state_color(d, session.state), STATE_DOT),
                meta(d, crate::session_name(session)),
            ]
            .spacing(SESSION_GAP)
            .align_y(iced::Center),
        );
    }
    let pinned = detail["viewer"]["pinned_rev"].as_u64().unwrap_or_default();
    bottom = bottom
        .push(meta(d, "·"))
        .push(meta(d, reading_label(pinned)));
    let head = column![top, bottom].spacing(HEAD_BOT_MARGIN);
    column![
        container(head)
            .padding(HEAD_PADDING)
            .width(Fill)
            .style(move |_| d.surface("panel")),
        super::shell::rule(d),
    ]
    .into()
}

/// `.review-rail-count`: a pill counting one kind of thread on a file.
fn rail_count<'a>(
    d: design::Design,
    group: super::review_attention::Group,
    count: usize,
    thread: u64,
    fade: f32,
) -> Element<'a, Message> {
    use super::review_attention::Group;
    let label = count.to_string();
    let bold = d.weight(Weight::Bold);
    let width =
        (super::ellipsis::width(&label, COUNT_SIZE, bold) + 2.0 * COUNT_SIDE).max(COUNT_HEIGHT);
    let (fill, ink, line) = match group {
        Group::Yours => (Some(d.color("amber")), d.color("accent-ink"), None),
        Group::Theirs => (Some(d.color("blue")), d.color("accent-ink"), None),
        Group::Resolved => (None, d.color("muted"), Some(d.color("line"))),
    };
    super::controls::button(
        container(
            txt(d, label, COUNT_SIZE)
                .font(bold)
                .line_height(iced::widget::text::LineHeight::Absolute(
                    COUNT_HEIGHT.into(),
                ))
                .color(ink.scale_alpha(fade)),
        )
        .center(Fill),
    )
    .width(width)
    .height(COUNT_HEIGHT)
    .padding(0)
    .style(move |_, _| iced::widget::button::Style {
        background: fill.map(|fill| fill.scale_alpha(fade).into()),
        border: iced::Border {
            color: line.map_or(iced::Color::TRANSPARENT, |line| line.scale_alpha(fade)),
            width: if line.is_some() { 1.0 } else { 0.0 },
            radius: PILL_RADIUS.into(),
        },
        ..Default::default()
    })
    .on_press(Message::Ui(Action::Review(Edit::JumpThread(thread))))
    .into()
}

fn reader_search_active(app: &App) -> bool {
    app.ui.review_search.active()
}

/// A file's find matches, which jumps to its next match when pressed.
fn match_count<'a>(d: design::Design, path: &str, count: usize, fade: f32) -> Element<'a, Message> {
    let label = count.to_string();
    let bold = d.weight(Weight::Bold);
    let width =
        (super::ellipsis::width(&label, COUNT_SIZE, bold) + 2.0 * COUNT_SIDE).max(COUNT_HEIGHT);
    let amber = d.color("amber");
    let pill = super::controls::button(
        container(
            txt(d, label, COUNT_SIZE)
                .font(bold)
                .line_height(iced::widget::text::LineHeight::Absolute(
                    COUNT_HEIGHT.into(),
                ))
                .color(amber.scale_alpha(fade)),
        )
        .center(Fill),
    )
    .width(width)
    .height(COUNT_HEIGHT)
    .padding(0)
    .style(move |_, status| {
        use iced::widget::button::Status;
        let hovered = matches!(status, Status::Hovered | Status::Pressed);
        iced::widget::button::Style {
            background: Some(
                amber
                    .scale_alpha(if hovered {
                        MATCH_FILL_HOVER
                    } else {
                        MATCH_FILL
                    })
                    .scale_alpha(fade)
                    .into(),
            ),
            border: iced::Border {
                color: amber.scale_alpha(fade),
                width: 1.0,
                radius: PILL_RADIUS.into(),
            },
            ..Default::default()
        }
    })
    .on_press(super::review_search::action(
        super::review_search::Edit::NextIn(path.to_owned()),
    ));
    iced::widget::tooltip(
        pill,
        container(txt(d, format!("Next match in {path}"), COUNT_SIZE).color(d.color("text")))
            .padding([3.0, 7.0])
            .style(move |_| container::Style {
                background: Some(d.color("panel").into()),
                border: iced::Border {
                    color: d.color("line"),
                    width: 1.0,
                    radius: PILL_RADIUS.into(),
                },
                ..Default::default()
            }),
        iced::widget::tooltip::Position::Right,
    )
    .into()
}

/// `.badge.review-rail-deleted`.
fn deleted_badge<'a>(d: design::Design, fade: f32) -> Element<'a, Message> {
    let red = d.color("red");
    container(
        txt(d, d.sentence(&d.label("deleted")), DELETED_SIZE)
            .font(d.weight(Weight::Semibold))
            .color(red.scale_alpha(fade))
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding(design::inside_border(DELETED_PADDING, 1.0))
    .style(move |_| container::Style {
        background: Some(design::mix(red, DELETED_FILL).scale_alpha(fade).into()),
        border: iced::Border {
            color: red.scale_alpha(fade),
            width: 1.0,
            radius: d.px("radius-badge").into(),
        },
        ..Default::default()
    })
    .into()
}

/// `.review-rail`: the file list with its count, fold control and thread pills.
fn rail(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let reader = &app.ui.review;
    let collapsed = app.ui.review_viewer.collapsed;
    let fold = super::controls::button(
        txt(d, if collapsed { "»" } else { "«" }, FOLD_SIZE)
            .line_height(iced::widget::text::LineHeight::Absolute(FOLD_SIZE.into())),
    )
    .padding(FOLD_PADDING)
    .style(move |_, status| {
        use iced::widget::button::Status;
        iced::widget::button::Style {
            text_color: d.color(if matches!(status, Status::Hovered | Status::Pressed) {
                "text"
            } else {
                "slate"
            }),
            ..Default::default()
        }
    })
    .on_press(Message::Ui(Action::ReviewViewer(
        super::review_viewer::Edit::Collapse,
    )));
    let paths: Vec<&str> = reader.detail["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut files = column![].padding([RAIL_PADDING, 0.0]).width(Fill);
    if collapsed {
        files = files.push(container(fold).center_x(Fill).padding(iced::Padding {
            top: RAIL_HEAD_COLLAPSED_TOP,
            ..Default::default()
        }));
    } else {
        let head_font = d.font();
        let head_text = |value: String| {
            txt(d, value, RAIL_HEAD_SIZE)
                .font(head_font)
                .color(d.color("slate"))
        };
        let mut head = row![
            head_text(d.sentence(&d.label("Files"))),
            head_text(paths.len().to_string()),
        ];
        if reader_search_active(app) && app.ui.review_search.matched_files() > 0 {
            head = head.push(head_text("·".into())).push(
                txt(
                    d,
                    d.sentence(&d.label(&format!(
                        "matches in {}",
                        app.ui.review_search.matched_files()
                    ))),
                    RAIL_HEAD_SIZE,
                )
                .font(head_font)
                .color(d.color("amber")),
            );
        }
        files = files.push(
            container(
                head.push(space::horizontal())
                    .push(fold)
                    .spacing(RAIL_HEAD_GAP)
                    .align_y(iced::Center),
            )
            .padding(RAIL_HEAD_PADDING),
        );
        let attention = super::review_attention::by_file(&reader.detail);
        for path in paths {
            let fade = if super::review_viewer::viewed(&reader.detail, path) {
                VIEWED_OPACITY
            } else {
                1.0
            };
            let mut open = row![container(
                txt(d, path, FILE_SIZE)
                    .color(d.color("text").scale_alpha(fade))
                    .wrapping(iced::widget::text::Wrapping::None)
            )
            .clip(true)]
            .spacing(OPEN_GAP)
            .align_y(iced::Center);
            if reader.deleted_files.contains(path)
                || reader
                    .stack
                    .files
                    .get(path)
                    .is_some_and(|diff| diff.deleted_file)
            {
                open = open.push(deleted_badge(d, fade));
            }
            let mut line = row![container(open).width(Fill).clip(true)]
                .spacing(FILE_GAP)
                .align_y(iced::Center);
            let matches = app.ui.review_search.file_count(path);
            if matches > 0 {
                line = line.push(match_count(d, path, matches, fade));
            }
            if let Some(groups) = attention.get(path) {
                for group in super::review_attention::Group::ALL {
                    let threads = &groups[group as usize];
                    if let Some(&(_, thread)) = threads.first() {
                        line = line.push(rail_count(d, group, threads.len(), thread, fade));
                    }
                }
            }
            files = files.push(
                super::controls::button(line)
                    .width(Fill)
                    .padding(FILE_PADDING)
                    .style(move |_, status| {
                        use iced::widget::button::Status;
                        iced::widget::button::Style {
                            background: matches!(status, Status::Hovered | Status::Pressed)
                                .then(|| d.color("panel-2").into()),
                            text_color: d.color("text"),
                            ..Default::default()
                        }
                    })
                    .on_press(Message::Ui(Action::Review(Edit::File(path.into())))),
            );
        }
    }
    let width = if collapsed {
        super::review_rail::COLLAPSED
    } else {
        app.ui.review_viewer.rail_width
    };
    container(
        row![
            super::scroll_fade::fade(&app.ui.scroll_fade, "review-rail", scrollable(files))
                .width(Fill)
                .height(Fill),
            container(space::vertical())
                .width(RAIL_BORDER)
                .height(Fill)
                .style(move |_| d.surface("line")),
        ]
        .height(Fill),
    )
    .width(width)
    .height(Fill)
    .style(move |_| d.surface("panel"))
    .into()
}

/// How far the update notices rise over the review head, half a notice, so
/// they straddle the line above the diff rather than cover code.
const NOTICE_LIFT: f32 = 14.0;

pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let reader = &app.ui.review;
    if reader.detail["review"].is_null() {
        let message = if reader.error.is_empty() {
            txt(d, "loading review…", BODY_SIZE).color(d.color("muted"))
        } else {
            txt(d, &reader.error, BODY_SIZE).color(d.color("muted"))
        };
        return container(message)
            .center(Fill)
            .style(design::background)
            .into();
    }
    let mut page = column![].width(Fill).height(Fill);
    if let Some(error) = super::review_actions::error(app) {
        page = page.push(container(error).padding(MESSAGE_PADDING));
    }
    if !reader.error.is_empty() {
        page = page.push(
            container(txt(d, &reader.error, 12.0).color(d.color("red"))).padding(MESSAGE_PADDING),
        );
    }
    let document = container(super::review_stack::view(app))
        .width(Fill)
        .height(Fill);
    let body: Element<'_, Message> = if app.ui.review_viewer.collapsed {
        row![rail(app), document].height(Fill).into()
    } else {
        stack![
            row![rail(app), document].height(Fill),
            row![
                space::horizontal()
                    .width(app.ui.review_viewer.rail_width - super::review_rail::HANDLE / 2.0),
                super::review_rail::handle()
            ]
            .height(Fill),
        ]
        .into()
    };
    let notices: Element<'_, Message> = match super::review_viewer::notices(app) {
        Some(notices) => {
            let rail = if app.ui.review_viewer.collapsed {
                0.0
            } else {
                app.ui.review_viewer.rail_width
            };
            row![
                space::horizontal().width(rail),
                container(
                    iced::widget::float(notices)
                        .translate(|_, _| iced::Vector::new(0.0, -NOTICE_LIFT)),
                )
                .center_x(Fill),
            ]
            .into()
        }
        None => space::horizontal().width(0).into(),
    };
    let body: Element<'_, Message> = stack![body, notices].into();
    container(page.push(head(app)).push(body))
        .width(Fill)
        .height(Fill)
        .style(design::background)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn a_new_review_tab_preserves_the_browser_mount_and_controller() {
        let url = browser_tab_url(
            "https://example.test/forwards/4/?controller=https%3A%2F%2Fexample.test%2Fforwards%2F4%2F#/session/17?tab=agent",
            17,
            crate::WebSessionTab::Review(29),
        )
        .unwrap();
        assert_eq!(url.path(), "/forwards/4/");
        assert_eq!(
            url.query_pairs().next().unwrap().1,
            "https://example.test/forwards/4/"
        );
        let view = crate::web_session_view(&format!("#{}", url.fragment().unwrap())).unwrap();
        assert_eq!(view.session, 17);
        assert_eq!(view.tab, Some(crate::WebSessionTab::Review(29)));
        assert!(view.focus);
        for tab in [crate::WebSessionTab::Agent, crate::WebSessionTab::Shell(86)] {
            let url = browser_tab_url(url.as_str(), 17, tab.clone()).unwrap();
            let view = crate::web_session_view(&format!("#{}", url.fragment().unwrap())).unwrap();
            assert_eq!(view.session, 17);
            assert_eq!(view.tab, Some(tab));
            assert!(!view.focus);
            assert_eq!(url.path(), "/forwards/4/");
        }
    }

    #[test]
    fn linked_revision_saves_before_opening_the_requested_thread() {
        let mut app = App::boot().0;
        app.review_edit(Edit::OpenAt(
            3,
            Target {
                view: Some("delta:2".into()),
                thread: Some(8),
                ..Default::default()
            },
        ));
        app.review_detail_result(
            3,
            app.ui.review.generation,
            json!({
                "review": {"id": 3},
                "files": ["a", "b"],
                "revisions": [{"rev": 2, "kind": "received"}],
                "viewer": {"view": ""},
                "threads": [{"id": 8, "path": "b", "current_line": 2}]
            }),
        );
        assert!(app.review_viewer_busy(3));
        assert!(app.ui.review_viewer.thread_jump.is_none());
    }

    #[test]
    fn files_with_discussions_stay_in_the_rail_and_can_restore_a_saved_thread() {
        let (mut app, _) = App::boot();
        app.review_edit(Edit::Open(3));
        app.review_detail_result(
            3,
            app.ui.review.generation,
            json!({
                "review": {"id": 3},
                "files": ["live.rs"],
                "viewer": {"last_thread_id": 8},
                "threads": [
                    {"id": 7, "path": "live.rs"},
                    {"id": 8, "path": "removed.rs", "current_line": 2},
                    {"id": 9, "path": "removed.rs", "current_line": 4}
                ],
            }),
        );
        assert_eq!(
            app.ui.review.detail["files"],
            json!(["live.rs", "removed.rs"])
        );
        assert_eq!(app.ui.review.file, "removed.rs");
        assert_eq!(
            app.ui.review_viewer.thread_jump,
            Some((3, "removed.rs".into(), 8))
        );
    }

    #[test]
    fn opening_a_review_restores_a_saved_discussion_from_another_file() {
        let (mut app, _) = App::boot();
        app.review_edit(Edit::Open(3));
        app.review_detail_result(
            3,
            app.ui.review.generation,
            json!({
                "review": {"id": 3}, "files": ["a", "b"],
                "viewer": {"last_thread_id": 8},
                "threads": [{"id": 8, "path": "b", "current_line": 2}]
            }),
        );
        assert_eq!(app.ui.review.file, "b");
        assert_eq!(app.ui.review_viewer.thread_jump, Some((3, "b".into(), 8)));

        app.review_edit(Edit::File("a".into()));
        app.review_edit(Edit::Refresh);
        assert!(
            !app.ui.review.detail["review"].is_null(),
            "a refresh keeps the review on screen until the new detail arrives"
        );
        app.review_detail_result(
            3,
            app.ui.review.generation,
            json!({
                "review": {"id": 3}, "files": ["a", "b"],
                "viewer": {"last_thread_id": 8},
                "threads": [{"id": 8, "path": "b", "current_line": 2}]
            }),
        );
        assert_eq!(app.ui.review.file, "a");
        assert!(app.ui.review_viewer.thread_jump.is_none());
    }

    #[test]
    fn resolve_advances_only_after_the_thread_leaves_the_open_list() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(3);
        app.ui.route = Route::Review(3);
        app.ui.review.file = "a".into();
        app.ui.review.detail = json!({"review": {"id": 3}, "files": ["a"], "threads": [
            {"id": 5, "path": "a", "current_line": 4, "state": "sent"},
            {"id": 6, "path": "a", "current_line": 8, "state": "sent"}
        ]});
        let from = super::super::review_attention::position(
            &app.ui.review.detail,
            &app.ui.review.detail["threads"][0],
        )
        .unwrap();
        app.ui.review_viewer.advance_after_resolve = Some((3, from));
        app.advance_resolved_thread();
        assert!(app.ui.review_viewer.thread_jump.is_none());
        assert_eq!(app.ui.review_viewer.advance_after_resolve, Some((3, from)));
        app.ui.review.detail["threads"][0]["state"] = json!("resolved");
        app.advance_resolved_thread();
        assert_eq!(app.ui.review_viewer.thread_jump, Some((3, "a".into(), 6)));
        assert!(app.ui.review_viewer.advance_after_resolve.is_none());
    }

    #[test]
    fn review_switch_discards_late_details_and_diff_keeps_snapshot_identity() {
        let (mut app, _) = App::boot();
        app.review_edit(Edit::Open(4));
        let old = app.ui.next_request - 1;
        app.review_edit(Edit::Open(5));
        let current = app.ui.next_request - 1;
        app.api_result(old, Ok(std::sync::Arc::new(json!({"files":["wrong"]}))));
        assert!(app.ui.review.file.is_empty());
        app.api_result(
            current,
            Ok(std::sync::Arc::new(
                json!({"review":{"id":5},"viewer":{},"files":["a b.rs","other"]}),
            )),
        );
        let old_diff = app.ui.next_request - 1;
        app.review_edit(Edit::File("other".into()));
        let current_diff = app.ui.next_request - 1;
        app.api_result(
            old_diff,
            Ok(std::sync::Arc::new(json!({"text":"stale","snapshot":12}))),
        );
        assert!(app.ui.review.diff.rows.is_empty());
        app.api_result(
            current_diff,
            Ok(std::sync::Arc::new(
                json!({"text":"@@ -1 +1 @@\n+current","snapshot":"42","live":43}),
            )),
        );
        assert_eq!(
            app.ui.review.diff.rows.last().map(|row| row.text.as_str()),
            Some("current")
        );
        assert_eq!(app.ui.review.snapshot, Some(42));
        assert_eq!(app.ui.review.live_snapshot, Some(43));
        app.review_edit(Edit::Refresh);
        let refresh = app.ui.next_request - 1;
        app.api_result(
            refresh,
            Ok(std::sync::Arc::new(
                json!({"review":{"id":5},"viewer":{},"files":["a b.rs","other"]}),
            )),
        );
        assert_eq!(app.ui.review.file, "other");
    }
}
