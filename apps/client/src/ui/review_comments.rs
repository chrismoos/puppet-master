use super::{
    design::{self, Design},
    shell::{txt, BODY_LINE_HEIGHT},
    state::Action,
};
use crate::{App, Message};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Renderer as _, Shell};
use iced::{
    border::Radius,
    widget::{
        button::{Status as ButtonStatus, Style as ButtonStyle},
        column, container, row, space, text,
        text::{LineHeight, Wrapping},
        text_editor,
    },
    Border, Color, Element, Fill, Font, Length, Padding, Rectangle, Size, Task, Theme, Vector,
};
use pm_protocol::domain::{ClientMsg, ReviewSide};
use std::collections::{HashMap, HashSet};
const THREAD_SUMMARY_CHARS: usize = 100;
/// An image comment anchors to the file as a whole, which the controller records as line 1.
const IMAGE_LINE: u32 = 1;
pub const COMPOSER_ID: &str = "review-comment-composer";
/// Only one thread's reply box is open at a time, so they share an id.
pub const REPLY_ID: &str = "review-thread-reply";
pub const COMPOSER_CARD_ID: &str = "review-comment-card";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Anchor {
    review: u64,
    path: String,
    line: u32,
    left: bool,
    snapshot: Option<u64>,
}
pub struct Draft {
    excerpt: String,
    body: text_editor::Content,
    pending: bool,
    error: String,
}
#[derive(Default)]
pub struct Comments {
    drafts: HashMap<Anchor, Draft>,
    expanded_resolved: HashSet<(u64, u64)>,
    active: Option<Anchor>,
    requests: HashMap<u64, Anchor>,
}
#[derive(Debug, Clone)]
pub enum Edit {
    Begin,
    BeginAt {
        path: String,
        row: usize,
    },
    ToggleResolved {
        review: u64,
        thread: u64,
    },
    Preview {
        review: u64,
        generation: u64,
        line: u32,
    },
    PreviewAt {
        path: String,
        line: u32,
    },
    Body(text_editor::Action),
    Cancel,
    Submit(bool),
}
fn command(anchor: &Anchor, draft: &Draft, send: bool) -> ClientMsg {
    ClientMsg::AddReviewComment {
        review_id: anchor.review,
        path: anchor.path.clone(),
        line: anchor.line,
        side: if anchor.left {
            ReviewSide::Left
        } else {
            ReviewSide::Right
        },
        excerpt: draft.excerpt.clone(),
        body: draft.body.text(),
        send,
        anchor_snapshot_id: anchor.snapshot,
        choice: None,
    }
}
impl App {
    /// Shows a resolved thread's messages, as its "show" button does.
    pub fn expand_resolved_thread(&mut self, review: u64, thread: u64) {
        self.ui
            .review_comments
            .expanded_resolved
            .insert((review, thread));
    }

    pub fn review_comments_pending(&self) -> bool {
        !self.ui.review_comments.requests.is_empty()
    }
    pub fn review_composer_open(&self, review: u64) -> bool {
        self.ui
            .review_comments
            .active
            .as_ref()
            .is_some_and(|anchor| anchor.review == review)
    }
    pub fn review_comment_busy(&self, review: u64) -> bool {
        self.ui
            .review_comments
            .requests
            .values()
            .any(|anchor| anchor.review == review)
    }
    pub fn review_composer_line(&self) -> Option<u32> {
        self.review_composer_line_for(&self.ui.review.file)
    }
    pub fn review_composer_line_for(&self, path: &str) -> Option<u32> {
        self.ui
            .review_comments
            .active
            .as_ref()
            .filter(|anchor| self.ui.review.id == Some(anchor.review) && anchor.path == path)
            .map(|anchor| anchor.line)
    }
    fn begin_review_comment(&mut self, anchor: Anchor, excerpt: String) {
        let restored = self.review_draft_body(
            anchor.review,
            &super::review_drafts::line_key(&anchor.path, anchor.line, anchor.left),
        );
        let comments = &mut self.ui.review_comments;
        comments
            .drafts
            .entry(anchor.clone())
            .or_insert_with(|| Draft {
                excerpt,
                body: text_editor::Content::with_text(&restored),
                pending: false,
                error: String::new(),
            });
        comments.active = Some(anchor);
    }
    pub fn review_comment_edit(&mut self, edit: Edit) {
        match edit {
            Edit::ToggleResolved { review, thread } => {
                if self.ui.review.id != Some(review)
                    || self.ui.route != super::state::Route::Review(review)
                    || !self.ui.review.detail["threads"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|item| {
                            item["id"].as_u64() == Some(thread)
                                && item["state"].as_str() == Some("resolved")
                        })
                {
                    return;
                }
                let expanded = &mut self.ui.review_comments.expanded_resolved;
                if !expanded.remove(&(review, thread)) {
                    expanded.insert((review, thread));
                }
            }
            Edit::Begin => {
                let reader = &self.ui.review;
                if reader.busy
                    || reader.detail["review"]["state"].as_str() == Some("finished")
                    || super::review_viewer::viewed(&reader.detail, &reader.file)
                {
                    return;
                }
                let Some(review) = reader.id else {
                    return;
                };
                if !super::review_image::is_image(&reader.file)
                    || !super::review_preview::enabled(self)
                {
                    return;
                }
                let anchor = Anchor {
                    review,
                    path: reader.file.clone(),
                    line: IMAGE_LINE,
                    left: false,
                    snapshot: reader.snapshot,
                };
                let excerpt = reader.file.clone();
                self.begin_review_comment(anchor, excerpt);
            }
            Edit::BeginAt { path, row } => {
                let reader = &self.ui.review;
                if reader.busy
                    || reader.detail["review"]["state"].as_str() == Some("finished")
                    || super::review_viewer::viewed(&reader.detail, &path)
                {
                    return;
                }
                let Some(review) = reader.id else {
                    return;
                };
                let Some(row) = reader
                    .stack
                    .files
                    .get(&path)
                    .and_then(|diff| diff.rows.get(row))
                else {
                    return;
                };
                let Some((line, side)) = row.anchor() else {
                    return;
                };
                let excerpt = row.text.clone();
                let anchor = Anchor {
                    review,
                    path,
                    line,
                    left: side == ReviewSide::Left,
                    snapshot: reader.stack.snapshot,
                };
                self.begin_review_comment(anchor, excerpt);
            }
            Edit::Preview {
                review,
                generation,
                line,
            } => {
                let reader = &self.ui.review;
                if reader.id != Some(review)
                    || reader.generation != generation
                    || reader.busy
                    || reader.preview.busy
                    || reader.detail["review"]["state"].as_str() == Some("finished")
                    || super::review_viewer::viewed(&reader.detail, &reader.file)
                    || !super::review_preview::enabled(self)
                {
                    return;
                }
                let Some(document) = &reader.preview.content else {
                    return;
                };
                let Some(range) = document.comment_range(line) else {
                    return;
                };
                let Some(snapshot) = reader.preview.snapshot else {
                    return;
                };
                let anchor = Anchor {
                    review,
                    path: reader.file.clone(),
                    line: range.start,
                    left: false,
                    snapshot: Some(snapshot),
                };
                let excerpt = document.excerpt(range);
                self.begin_review_comment(anchor, excerpt);
            }
            Edit::PreviewAt { path, line } => {
                let reader = &self.ui.review;
                if reader.busy
                    || reader.detail["review"]["state"].as_str() == Some("finished")
                    || super::review_viewer::viewed(&reader.detail, &path)
                    || !super::review_preview::enabled_for(self, &path)
                {
                    return;
                }
                let Some(review) = reader.id else {
                    return;
                };
                let Some((document, Some(snapshot))) =
                    super::review_stack::stack_document(self, &path)
                else {
                    return;
                };
                let Some(range) = document.comment_range(line) else {
                    return;
                };
                let excerpt = document.excerpt(range);
                let anchor = Anchor {
                    review,
                    path,
                    line: range.start,
                    left: false,
                    snapshot: Some(snapshot),
                };
                self.begin_review_comment(anchor, excerpt);
            }
            Edit::Body(action) => {
                let editing = action.is_edit();
                let comments = &mut self.ui.review_comments;
                let staged = comments.active.as_ref().and_then(|anchor| {
                    let draft = comments.drafts.get_mut(anchor)?;
                    if draft.pending {
                        return None;
                    }
                    draft.body.perform(action);
                    editing.then(|| (anchor.clone(), draft.body.text()))
                });
                if let Some((anchor, body)) = staged {
                    self.stage_review_draft(
                        anchor.review,
                        super::review_drafts::line_key(&anchor.path, anchor.line, anchor.left),
                        body,
                        false,
                    );
                }
            }
            Edit::Cancel => {
                self.ui.review_comments.active = None;
                self.flush_review_drafts_now();
            }
            Edit::Submit(send) => {
                if self
                    .ui
                    .review
                    .id
                    .is_some_and(|review| self.review_action_busy(review))
                {
                    return;
                }
                let comments = &mut self.ui.review_comments;
                let Some(anchor) = comments.active.clone() else {
                    return;
                };
                if self.ui.review.id != Some(anchor.review) {
                    return;
                }
                let Some(draft) = comments.drafts.get_mut(&anchor) else {
                    return;
                };
                if draft.pending || draft.body.text().trim().is_empty() {
                    return;
                }
                let message = command(&anchor, draft, send);
                draft.pending = true;
                draft.error.clear();
                let seq = self.backend.command(message);
                comments.requests.insert(seq, anchor);
            }
        }
    }
    pub fn review_comment_result(&mut self, seq: u64, result: &Result<Option<u64>, String>) {
        let comments = &mut self.ui.review_comments;
        let Some(anchor) = comments.requests.remove(&seq) else {
            return;
        };
        if let Err(error) = result {
            if let Some(draft) = comments.drafts.get_mut(&anchor) {
                draft.pending = false;
                draft.error = error.clone();
            }
        } else {
            comments.drafts.remove(&anchor);
            if comments.active.as_ref() == Some(&anchor) {
                comments.active = None;
            }
            self.stage_review_draft(
                anchor.review,
                super::review_drafts::line_key(&anchor.path, anchor.line, anchor.left),
                String::new(),
                true,
            );
            self.flush_review_drafts();
            if self.ui.route == super::state::Route::Review(anchor.review) {
                if self.ui.review.busy {
                    self.ui.review.dirty = true;
                } else {
                    self.refresh_review_metadata();
                }
            }
        }
    }
}
/// The face and line heights a card inherits from what it sits in.
#[derive(Clone, Copy)]
struct Type {
    face: Font,
    line: f32,
    btn_line: f32,
}
impl Type {
    fn code(d: Design) -> Self {
        Self {
            face: d.font(),
            line: BODY_LINE_HEIGHT,
            btn_line: BTN_LINE,
        }
    }
}
/// `.review-preview .markdown` sets the document's face and 1.65 line height, which cards inside it inherit.
fn prose() -> Type {
    Type {
        face: design::system_ui(),
        line: PROSE_LINE,
        btn_line: PROSE_LINE,
    }
}
const PROSE_LINE: f32 = 1.65;
const LINE_PLACEHOLDER: &str = "Comment on this line…";
const BLOCK_PLACEHOLDER: &str = "Comment on this block…";
const REPLY_PLACEHOLDER: &str = "Reply…";
/// `.review-thread { border-left: 2px }` beside its 1px top, right and bottom edges.
const CARD_EDGE: f32 = 2.0;
const CARD_LINE: f32 = 1.0;
const RESOLVED_OPACITY: f32 = 0.75;
const COLLAPSED_OPACITY: f32 = 0.6;
const MSG_PADDING: [f32; 2] = [9.0, 12.0];
const MSG_HEAD_GAP: f32 = 7.0;
const MSG_HEAD_MARGIN: f32 = 5.0;
const MSG_AUTHOR_SIZE: f32 = 11.0;
const MSG_BODY_SIZE: f32 = 12.5;
const MSG_BODY_LINE: f32 = 1.6;
const AGENT_TINT: f32 = 3.5;
const CHANGES_SIZE: f32 = 10.0;
const CHANGES_PADDING: [f32; 2] = [1.0, 7.0];
const CHANGES_LINE_TINT: f32 = 40.0;
const BLUE_TINT: f32 = 8.0;
const BLUE_HOVER_TINT: f32 = 16.0;
const NOTE_PADDING: [f32; 2] = [5.0, 12.0];
const NOTE_SIZE: f32 = 10.5;
const EXCERPT_PADDING: [f32; 2] = [6.0, 12.0];
const EXCERPT_SIZE: f32 = 11.0;
const EXCERPT_LINE: f32 = 1.4;
const EXCERPT_LABEL_SIZE: f32 = 9.5;
const EXCERPT_LABEL_GAP: f32 = 2.0;
const REOPEN_PADDING: [f32; 2] = [5.0, 12.0];
const REOPEN_GAP: f32 = 8.0;
const REOPEN_SIZE: f32 = 11.5;
const SHOW_SIZE: f32 = 10.0;
const FIELD_MIN_HEIGHT: f32 = 62.0;
const FIELD_PADDING: [f32; 2] = [8.0, 10.0];
/// The dashboard's 62px textarea minimum includes its padding, while the
/// editor's minimum height excludes it.
const FIELD_CONTENT_MIN_HEIGHT: f32 = FIELD_MIN_HEIGHT - 2.0 * FIELD_PADDING[0];
const FIELD_SIZE: f32 = 12.5;
const ACTIONS_GAP: f32 = 7.0;
const ACTIONS_PADDING: [f32; 2] = [7.0, 10.0];
const ERROR_SIZE: f32 = 12.0;
const BTN_LINE: f32 = 1.5;
const BTN_RED_LINE: f32 = 45.0;
const BTN_RED_HOVER: f32 = 12.0;
const BTN_DISABLED: f32 = 40.0;

pub fn block_composer<'a>(app: &'a App, path: &str) -> Option<Element<'a, Message>> {
    let anchor = app.ui.review_comments.active.as_ref()?;
    if app.ui.review.id != Some(anchor.review) || anchor.path != path {
        return None;
    }
    composer_for(app, anchor, BLOCK_PLACEHOLDER, prose())
}
pub fn composer_at<'a>(
    app: &'a App,
    path: &str,
    line: u32,
    left: bool,
) -> Option<Element<'a, Message>> {
    let anchor = app.ui.review_comments.active.as_ref()?;
    if app.ui.review.id != Some(anchor.review)
        || anchor.path != path
        || anchor.line != line
        || anchor.left != left
    {
        return None;
    }
    composer_for(app, anchor, LINE_PLACEHOLDER, Type::code(app.ui.design))
}
fn composer_for<'a>(
    app: &'a App,
    anchor: &'a Anchor,
    placeholder: &'static str,
    ty: Type,
) -> Option<Element<'a, Message>> {
    let draft = app.ui.review_comments.drafts.get(anchor)?;
    let look = Look::new(app.ui.design, 1.0, ty);
    let blocked = draft.pending || app.review_action_busy(anchor.review);
    let submit =
        |send: bool| (!blocked).then(|| Message::Ui(Action::ReviewComment(Edit::Submit(send))));
    let mut body = column![
        iced::widget::stack![
            super::field_ring::field_ring(
                text_editor(&draft.body)
                    .id(COMPOSER_ID)
                    .placeholder(placeholder)
                    .min_height(FIELD_CONTENT_MIN_HEIGHT)
                    .padding(FIELD_PADDING)
                    .font(look.face)
                    .size(FIELD_SIZE)
                    .line_height(LineHeight::Relative(look.line))
                    .style(field_style(look, true))
                    .on_action(|action| Message::Ui(Action::ReviewComment(Edit::Body(action)))),
            )
            .bottom_only(),
            grip(look)
        ],
        rule(look),
    ]
    .width(Fill);
    if !draft.error.is_empty() {
        body = body.push(
            container(look.txt(&draft.error, ERROR_SIZE).color(look.color("red")))
                .padding(NOTE_PADDING)
                .width(Fill),
        );
    }
    if let Some(error) = super::review_drafts::error(
        app,
        anchor.review,
        &super::review_drafts::line_key(&anchor.path, anchor.line, anchor.left),
    ) {
        body = body.push(container(error).padding(NOTE_PADDING).width(Fill));
    }
    body = body.push(actions_bar(
        look,
        row![
            thread_button(
                look,
                "Cancel",
                Some(Message::Ui(Action::ReviewComment(Edit::Cancel))),
                Tone::Normal
            ),
            thread_button(look, "Save as draft", submit(false), Tone::Normal),
            thread_button(look, "Send", submit(true), Tone::Primary),
        ]
        .spacing(ACTIONS_GAP)
        .align_y(iced::Center),
    ));
    Some(
        container(card(look, "amber", false, body))
            .id(COMPOSER_CARD_ID)
            .width(Fill)
            .into(),
    )
}
/// The textarea's resize grip in its bottom-right corner.
fn grip<'a>(look: Look) -> Element<'a, Message> {
    container(super::kit::native_glyph(
        look.d,
        super::kit::NativeGlyph::Grip,
    ))
    .width(Fill)
    .height(Fill)
    .align_x(iced::alignment::Horizontal::Right)
    .align_y(iced::alignment::Vertical::Bottom)
    .padding(super::kit::GRIP_INSET)
    .into()
}

pub const THREAD_SCROLL_ID: &str = "review-thread-scroll";

pub fn thread_card_id(thread: u64) -> iced::advanced::widget::Id {
    iced::advanced::widget::Id::from(format!("review-thread-{thread}"))
}

pub fn focus_composer() -> Task<Message> {
    super::scroll_reveal::reveal(THREAD_SCROLL_ID, COMPOSER_CARD_ID)
        .chain(super::controls::focus(COMPOSER_ID.into(), false))
}

pub fn focus_reply() -> Task<Message> {
    super::controls::focus(REPLY_ID.into(), false)
}

fn anchor_note(thread: &serde_json::Value) -> Option<String> {
    let original = thread["line"].as_u64().unwrap_or_default();
    let current = thread["current_line"].as_u64().unwrap_or_default();
    match thread["anchor_status"].as_str()? {
        "moved" => Some(format!("moved from line {original} to {current}")),
        "changed" => Some(format!(
            "this line changed since the comment was written (was line {original})"
        )),
        "unknown" => Some("this line could not be located in the current file".into()),
        _ => None,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Ahead {
    Advance(u64),
    Current,
}

fn ahead(thread: &serde_json::Value, detail: &serde_json::Value) -> Option<Ahead> {
    let latest = detail["latest_rev"].as_u64().filter(|rev| *rev > 0)?;
    if thread["changed_ahead"].as_bool() != Some(true) {
        return None;
    }
    let pinned = detail["viewer"]["pinned_rev"].as_u64().unwrap_or_default();
    Some(if latest > pinned {
        Ahead::Advance(latest)
    } else {
        Ahead::Current
    })
}

fn thread_summary(thread: &serde_json::Value) -> String {
    let first = thread["messages"]
        .as_array()
        .and_then(|messages| messages.first());
    let Some(body) = first.and_then(|message| message["body"].as_str()) else {
        return "resolved".into();
    };
    let text = body.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = text.chars();
    let mut summary: String = chars.by_ref().take(THREAD_SUMMARY_CHARS).collect();
    if chars.next().is_some() {
        summary.push('…');
    }
    summary
}

fn agent_changes(message: &serde_json::Value) -> Option<(u64, usize)> {
    if message["author"].as_str() != Some("session") {
        return None;
    }
    let revision = message["changes_rev"].as_u64().filter(|rev| *rev > 0)?;
    let files = message["changed_files"].as_array()?.len();
    (files > 0).then_some((revision, files))
}

fn changes_label(rev: u64, files: usize) -> String {
    let noun = if files == 1 { "file" } else { "files" };
    format!("↗ changes in Rev {rev} · {files} {noun}")
}

/// Whose move a thread waits on, which colors its left edge as the rail does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    Yours,
    Theirs,
    Resolved,
}

fn turn(thread: &serde_json::Value) -> Turn {
    match thread["state"].as_str() {
        Some("resolved") => Turn::Resolved,
        Some("draft") => Turn::Yours,
        _ => match thread["messages"]
            .as_array()
            .and_then(|messages| messages.last())
            .and_then(|message| message["author"].as_str())
        {
            Some("session") => Turn::Yours,
            _ => Turn::Theirs,
        },
    }
}

fn edge_token(turn: Turn) -> &'static str {
    match turn {
        Turn::Yours => "amber",
        Turn::Theirs => "blue",
        Turn::Resolved => "green",
    }
}

fn author_label(message: &serde_json::Value) -> &'static str {
    if message["author"].as_str() == Some("session") {
        "agent"
    } else {
        "you"
    }
}

/// Theme colors under the card's CSS `opacity`.
#[derive(Clone, Copy)]
struct Look {
    d: Design,
    opacity: f32,
    face: Font,
    line: f32,
    btn_line: f32,
}

impl Look {
    fn new(d: Design, opacity: f32, ty: Type) -> Self {
        Self {
            d,
            opacity,
            face: ty.face,
            line: ty.line,
            btn_line: ty.btn_line,
        }
    }
    fn color(self, key: &str) -> Color {
        self.fade(self.d.color(key))
    }
    fn txt<'a>(
        self,
        value: impl Into<iced::widget::text::Fragment<'a>>,
        size: f32,
    ) -> iced::widget::Text<'a> {
        txt(self.d, value, size)
            .font(self.face)
            .line_height(LineHeight::Relative(self.line))
    }
    fn weight(self, weight: iced::font::Weight) -> Font {
        Font {
            weight,
            ..self.face
        }
    }
    fn btn_font(self, primary: bool) -> Font {
        let weight = if primary {
            self.d.btn_primary_font().weight
        } else {
            self.d.btn_font().weight
        };
        self.weight(weight)
    }
    fn fade(self, color: Color) -> Color {
        color.scale_alpha(self.opacity)
    }
}

pub fn thread_card<'a>(app: &'a App, thread: &'a serde_json::Value) -> Element<'a, Message> {
    thread_card_with(app, thread, false, Type::code(app.ui.design))
}

/// A thread under a rendered document block, in the document's prose face.
pub fn prose_thread_card<'a>(app: &'a App, thread: &'a serde_json::Value) -> Element<'a, Message> {
    thread_card_with(app, thread, false, prose())
}

/// A thread whose line the view does not show, led by its anchored line and excerpt.
pub fn stray_thread_card<'a>(app: &'a App, thread: &'a serde_json::Value) -> Element<'a, Message> {
    thread_card_with(app, thread, true, Type::code(app.ui.design))
}

fn thread_card_with<'a>(
    app: &'a App,
    thread: &'a serde_json::Value,
    excerpt: bool,
    ty: Type,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let review_id = app.ui.review.id.unwrap_or_default();
    let thread_id = thread["id"].as_u64().unwrap_or_default();
    let turn = turn(thread);
    let resolved = turn == Turn::Resolved;
    let expanded = app
        .ui
        .review_comments
        .expanded_resolved
        .contains(&(review_id, thread_id));
    let toggle = Message::Ui(Action::ReviewComment(Edit::ToggleResolved {
        review: review_id,
        thread: thread_id,
    }));
    if resolved && !expanded {
        let summary = thread_summary(thread);
        let collapsed = |opacity: f32, press: Option<Message>| {
            let look = Look::new(d, opacity, ty);
            card(
                look,
                edge_token(turn),
                false,
                reopen_bar(look, summary.clone(), "show", false, press),
            )
        };
        return container(iced::widget::hover(
            collapsed(COLLAPSED_OPACITY, None),
            collapsed(1.0, Some(toggle)),
        ))
        .id(thread_card_id(thread_id))
        .width(Fill)
        .into();
    }
    let look = Look::new(d, if resolved { RESOLVED_OPACITY } else { 1.0 }, ty);
    let mut body = column![].width(Fill);
    if resolved {
        body = body.push(reopen_bar(
            look,
            "resolved".into(),
            "hide",
            true,
            Some(toggle),
        ));
    }
    if excerpt {
        if let Some(code) = thread["excerpt"]
            .as_str()
            .filter(|excerpt| !excerpt.is_empty())
        {
            body = body.push(excerpt_block(
                look,
                thread["line"].as_u64().unwrap_or_default(),
                code,
                !resolved,
            ));
        }
    }
    for (index, message) in thread["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        body = body.push(message_block(app, look, thread_id, index, message));
    }
    if let Some(note) = anchor_note(thread) {
        body = body
            .push(
                container(look.txt(note, NOTE_SIZE).color(look.color("amber")))
                    .padding(NOTE_PADDING)
                    .width(Fill),
            )
            .push(rule(look));
    }
    match ahead(thread, &app.ui.review.detail) {
        Some(Ahead::Advance(rev)) => {
            let busy = app.ui.review.busy || app.review_viewer_busy(review_id);
            body = body
                .push(ahead_button(
                    look,
                    format!("Updates in Rev {rev} · click to update diff"),
                    (!busy).then_some(Message::Ui(Action::ReviewViewer(
                        super::review_viewer::Edit::Advance,
                    ))),
                ))
                .push(rule(look));
        }
        Some(Ahead::Current) => {
            body = body
                .push(
                    container(
                        look.txt("changed in this round", NOTE_SIZE)
                            .color(look.color("muted")),
                    )
                    .padding(NOTE_PADDING)
                    .width(Fill),
                )
                .push(Element::new(DashedRule {
                    color: look.color("line-soft"),
                }));
        }
        None => {}
    }
    body = body.push(thread_controls(app, look, thread));
    container(card(
        look,
        edge_token(turn),
        thread["state"].as_str() == Some("draft"),
        body,
    ))
    .id(thread_card_id(thread_id))
    .width(Fill)
    .into()
}

fn message_block<'a>(
    app: &'a App,
    look: Look,
    thread_id: u64,
    index: usize,
    message: &'a serde_json::Value,
) -> Element<'a, Message> {
    let d = look.d;
    let agent = message["author"].as_str() == Some("session");
    let mut head = row![look
        .txt(author_label(message), MSG_AUTHOR_SIZE)
        .font(look.weight(iced::font::Weight::Bold))
        .color(look.color("bright"))]
    .spacing(MSG_HEAD_GAP)
    .align_y(iced::Center);
    if agent && message["addressed"].as_bool() == Some(false) {
        head = head.push(super::cx::badge(
            d,
            &d.sentence("not addressed"),
            super::cx::Tone::Bad,
        ));
    }
    if let Some((rev, files)) = agent_changes(message) {
        let busy =
            app.ui.review.busy || app.review_viewer_busy(app.ui.review.id.unwrap_or_default());
        let press = (!busy).then_some(Message::Ui(Action::ReviewViewer(
            super::review_viewer::Edit::Changes {
                rev,
                thread: thread_id,
            },
        )));
        head = head.push(space::horizontal()).push(changes_link(
            look,
            changes_label(rev, files),
            press,
        ));
    }
    let tint = agent.then(|| look.fade(design::mix(d.color("blue"), AGENT_TINT)));
    column![
        container(
            column![
                head,
                message_body(
                    look,
                    message["body"].as_str().unwrap_or_default(),
                    &app.ui.review_search.message_marks(thread_id, index),
                )
            ]
            .spacing(MSG_HEAD_MARGIN)
        )
        .padding(MSG_PADDING)
        .width(Fill)
        .style(move |_| container::Style {
            background: tint.map(Into::into),
            ..Default::default()
        }),
        rule(look)
    ]
    .width(Fill)
    .into()
}

/// A message's text, with any find matches in it washed in their colors.
fn message_body<'a>(
    look: Look,
    body: &'a str,
    marks: &[(std::ops::Range<usize>, bool)],
) -> Element<'a, Message> {
    if marks.is_empty() {
        return look
            .txt(body, MSG_BODY_SIZE)
            .line_height(LineHeight::Relative(MSG_BODY_LINE))
            .color(look.color("text"))
            .width(Fill)
            .into();
    }
    let mut spans = Vec::with_capacity(2 * marks.len() + 1);
    let mut at = 0;
    for (range, current) in marks {
        let Some(matched) = body.get(range.clone()).filter(|_| range.start >= at) else {
            continue;
        };
        if range.start > at {
            spans.push(iced::widget::text::Span::new(&body[at..range.start]));
        }
        spans.push(
            iced::widget::text::Span::new(matched)
                .background(super::review_search::mark_color(*current)),
        );
        at = range.end;
    }
    if at < body.len() {
        spans.push(iced::widget::text::Span::new(&body[at..]));
    }
    iced::widget::rich_text::<'a, (), Message, iced::Theme, iced::Renderer>(spans)
        .size(MSG_BODY_SIZE)
        .font(look.face)
        .line_height(LineHeight::Relative(MSG_BODY_LINE))
        .color(look.color("text"))
        .width(Fill)
        .into()
}

fn changes_link<'a>(look: Look, label: String, press: Option<Message>) -> Element<'a, Message> {
    let d = look.d;
    let blue = d.color("blue");
    super::controls::button(look.txt(label, CHANGES_SIZE).color(look.color("blue")))
        .padding(design::inside_border(CHANGES_PADDING, CARD_LINE))
        .style(move |_, _| ButtonStyle {
            background: Some(look.fade(design::mix(blue, BLUE_TINT)).into()),
            text_color: look.color("blue"),
            border: Border {
                color: look.fade(design::mix(blue, CHANGES_LINE_TINT)),
                width: CARD_LINE,
                radius: d.px("radius-btn").into(),
            },
            ..Default::default()
        })
        .on_press_maybe(press)
        .into()
}

fn ahead_button<'a>(look: Look, label: String, press: Option<Message>) -> Element<'a, Message> {
    let d = look.d;
    let blue = d.color("blue");
    super::controls::button(look.txt(label, NOTE_SIZE).color(look.color("blue")))
        .width(Fill)
        .padding(NOTE_PADDING)
        .style(move |_, status| {
            let hovered = matches!(status, ButtonStatus::Hovered | ButtonStatus::Pressed);
            ButtonStyle {
                background: Some(
                    look.fade(design::mix(
                        blue,
                        if hovered { BLUE_HOVER_TINT } else { BLUE_TINT },
                    ))
                    .into(),
                ),
                text_color: look.color("blue"),
                ..Default::default()
            }
        })
        .on_press_maybe(press)
        .into()
}

fn excerpt_block<'a>(look: Look, line: u64, code: &'a str, top: bool) -> Element<'a, Message> {
    let d = look.d;
    let label_font = Font {
        weight: iced::font::Weight::Semibold,
        ..design::MONO
    };
    let radius = if top {
        inner_radius(d, true)
    } else {
        Radius::default()
    };
    column![
        container(
            column![
                text(d.sentence(&d.label(&format!("Line {line}"))))
                    .size(EXCERPT_LABEL_SIZE)
                    .font(label_font)
                    .line_height(LineHeight::Relative(EXCERPT_LINE))
                    .color(look.color("muted")),
                text(code)
                    .size(EXCERPT_SIZE)
                    .font(design::MONO)
                    .line_height(LineHeight::Relative(EXCERPT_LINE))
                    .color(look.color("slate"))
                    .width(Fill),
            ]
            .spacing(EXCERPT_LABEL_GAP)
        )
        .padding(EXCERPT_PADDING)
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(look.color("panel-2").into()),
            border: Border {
                radius,
                ..Default::default()
            },
            ..Default::default()
        }),
        rule(look)
    ]
    .width(Fill)
    .into()
}

/// `.review-thread-reopen`: the one-line resolved summary, or the header that folds it.
fn reopen_bar<'a>(
    look: Look,
    gist: String,
    show: &str,
    divider: bool,
    press: Option<Message>,
) -> Element<'a, Message> {
    let d = look.d;
    let bar = super::controls::button(
        row![
            look.txt("✓", REOPEN_SIZE).color(look.color("green")),
            container(
                look.txt(gist, REOPEN_SIZE)
                    .color(look.color("muted"))
                    .wrapping(Wrapping::None)
            )
            .width(Fill)
            .clip(true),
            text(d.sentence(&d.label(show)))
                .size(SHOW_SIZE)
                .font(look.face)
                .line_height(LineHeight::Relative(look.line))
                .color(look.color("slate")),
        ]
        .spacing(REOPEN_GAP)
        .align_y(iced::Center),
    )
    .width(Fill)
    .padding(REOPEN_PADDING)
    .style(|_, _| ButtonStyle::default())
    .on_press_maybe(press);
    let mut body = column![bar].width(Fill);
    if divider {
        body = body.push(rule(look));
    }
    body.into()
}

fn thread_controls<'a>(
    app: &'a App,
    look: Look,
    thread: &serde_json::Value,
) -> Element<'a, Message> {
    use super::review_actions::{Edit as Act, Operation};
    let id = thread["id"].as_u64().unwrap_or_default();
    let review = app.ui.review.id.unwrap_or_default();
    let busy = app.review_action_busy(review)
        || app.ui.review.detail["review"]["state"].as_str() == Some("finished");
    let enabled = move |act: Act| (!busy).then_some(Message::Ui(Action::ReviewAction(act)));
    let mut parts = column![].width(Fill);
    let mut start = row![].spacing(ACTIONS_GAP).align_y(iced::Center);
    if thread["state"].as_str() == Some("draft") {
        start = start.push(thread_button(
            look,
            "Send",
            enabled(Act::Run(Operation::Send(Some(id)))),
            Tone::Primary,
        ));
    }
    if super::review_actions::replying(app, id) {
        if let Some(content) = super::review_actions::reply_content(app, id) {
            parts = parts
                .push(
                    text_editor(content)
                        .id(REPLY_ID)
                        .placeholder(REPLY_PLACEHOLDER)
                        .min_height(FIELD_CONTENT_MIN_HEIGHT)
                        .padding(FIELD_PADDING)
                        .font(look.face)
                        .size(FIELD_SIZE)
                        .line_height(LineHeight::Relative(look.line))
                        .style(field_style(look, false))
                        .on_action(move |action| {
                            Message::Ui(Action::ReviewAction(Act::Body(id, action)))
                        }),
                )
                .push(rule(look));
            let empty = content.text().trim().is_empty();
            start = start.push(thread_button(
                look,
                "Send reply",
                if empty {
                    None
                } else {
                    enabled(Act::Run(Operation::Reply(id)))
                },
                Tone::Primary,
            ));
        }
        start = start.push(thread_button(
            look,
            "Cancel",
            Some(Message::Ui(Action::ReviewAction(Act::CancelReply))),
            Tone::Normal,
        ));
    } else {
        start = start.push(thread_button(
            look,
            "Reply",
            enabled(Act::OpenReply(id)),
            Tone::Normal,
        ));
    }
    if let Some(error) = super::review_drafts::error(app, review, &format!("reply:{id}")) {
        parts = parts.push(container(error).padding(NOTE_PADDING).width(Fill));
    }
    let resolved = thread["state"].as_str() == Some("resolved");
    parts
        .push(actions_bar(
            look,
            row![
                start,
                space::horizontal(),
                thread_button(
                    look,
                    if resolved { "Reopen" } else { "Resolve" },
                    enabled(Act::Run(Operation::Resolve(id, !resolved))),
                    Tone::Normal,
                ),
                thread_button(
                    look,
                    "Delete",
                    enabled(Act::Run(Operation::Delete(id))),
                    Tone::Danger,
                ),
            ]
            .spacing(ACTIONS_GAP)
            .align_y(iced::Center),
        ))
        .into()
}

/// `.review-thread-actions` and `.review-compose-actions`, the card's last row.
fn actions_bar<'a>(look: Look, buttons: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let radius = inner_radius(look.d, false);
    container(buttons)
        .padding(ACTIONS_PADDING)
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(look.color("panel-2").into()),
            border: Border {
                radius,
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

fn rule<'a>(look: Look) -> Element<'a, Message> {
    container(space::horizontal())
        .width(Fill)
        .height(CARD_LINE)
        .style(move |_| container::Style {
            background: Some(look.color("line-soft").into()),
            ..Default::default()
        })
        .into()
}

/// `.review-compose textarea` and `.review-reply`: borderless on `--bg` above a soft rule.
fn field_style(
    look: Look,
    top: bool,
) -> impl Fn(&Theme, text_editor::Status) -> text_editor::Style {
    let radius = if top {
        inner_radius(look.d, true)
    } else {
        Radius::default()
    };
    move |_, _| text_editor::Style {
        background: look.color("bg").into(),
        border: Border {
            radius,
            ..Default::default()
        },
        placeholder: look.color("dim"),
        value: look.color("text"),
        selection: look.color("blue"),
    }
}

/// The card's inside corners, so a filled first or last row stays within its rounding.
fn inner_radius(d: Design, top: bool) -> Radius {
    let outer = d.px("radius-card");
    let left = (outer - CARD_EDGE).max(0.0);
    let right = (outer - CARD_LINE).max(0.0);
    if top {
        Radius {
            top_left: left,
            top_right: right,
            bottom_right: 0.0,
            bottom_left: 0.0,
        }
    } else {
        Radius {
            top_left: 0.0,
            top_right: 0.0,
            bottom_right: right,
            bottom_left: left,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Normal,
    Primary,
    Danger,
}

/// `.btn`, `.btn-primary` and `.btn-danger` inside a card, faded with it.
fn thread_button<'a>(
    look: Look,
    label: &str,
    press: Option<Message>,
    tone: Tone,
) -> Element<'a, Message> {
    let d = look.d;
    let size = d.px("btn-size");
    super::controls::button(
        text(d.btn_label(label))
            .size(size)
            .font(look.btn_font(tone == Tone::Primary))
            .line_height(LineHeight::Absolute((size * look.btn_line).into()))
            .wrapping(Wrapping::None),
    )
    .padding(design::inside_border(d.padding("btn-pad"), CARD_LINE))
    .style(move |theme, status| {
        let mut style = match tone {
            Tone::Normal => design::btn(theme, status),
            Tone::Primary => design::btn_primary(theme, status),
            Tone::Danger => btn_danger(theme, status),
        };
        style.text_color = look.fade(style.text_color);
        style.border.color = look.fade(style.border.color);
        if let Some(iced::Background::Color(color)) = style.background.as_mut() {
            *color = look.fade(*color);
        }
        style
    })
    .on_press_maybe(press)
    .into()
}

fn btn_danger(theme: &Theme, status: ButtonStatus) -> ButtonStyle {
    let d = Design::of(theme);
    let hovered = matches!(status, ButtonStatus::Hovered | ButtonStatus::Pressed);
    let disabled = status == ButtonStatus::Disabled;
    let fade = |color: Color| {
        if disabled {
            design::mix(color, BTN_DISABLED)
        } else {
            color
        }
    };
    let red = d.color("red");
    let background = if hovered {
        design::mix(red, BTN_RED_HOVER)
    } else {
        d.color_or("btn-bg", "transparent")
    };
    ButtonStyle {
        background: Some(fade(background).into()),
        text_color: fade(red),
        border: Border {
            color: fade(if hovered {
                red
            } else {
                design::mix(red, BTN_RED_LINE)
            }),
            width: CARD_LINE,
            radius: d.px("radius-btn").into(),
        },
        ..Default::default()
    }
}

fn card<'a>(
    look: Look,
    edge: &str,
    dashed: bool,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Frame {
        content: container(content)
            .padding(Padding {
                top: CARD_LINE,
                right: CARD_LINE,
                bottom: CARD_LINE,
                left: CARD_EDGE,
            })
            .width(Fill)
            .into(),
        background: look.color("panel"),
        line: look.color("line"),
        edge: look.color(edge),
        dashed,
        radius: look.d.px("radius-card"),
    })
}

/// The `.review-thread` box: a 1px line border with a wider left edge in the
/// turn color, solid or dashed, painted beneath content inset by those borders.
struct Frame<'a> {
    content: Element<'a, Message>,
    background: Color,
    line: Color,
    edge: Color,
    dashed: bool,
    radius: f32,
}

fn edge_ring(
    renderer: &mut iced::Renderer,
    bounds: Rectangle,
    clip: Rectangle,
    color: Color,
    radius: f32,
) {
    renderer.with_layer(clip, |renderer| {
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: Border {
                    color,
                    width: CARD_EDGE,
                    radius: radius.into(),
                },
                ..Default::default()
            },
            Color::TRANSPARENT,
        );
    });
}

impl Widget<Message, Theme, iced::Renderer> for Frame<'_> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.content]);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let b = layout.bounds();
        let r = self.radius.min(b.width / 2.0).min(b.height / 2.0);
        renderer.fill_quad(
            renderer::Quad {
                bounds: b,
                border: Border {
                    color: self.line,
                    width: CARD_LINE,
                    radius: r.into(),
                },
                ..Default::default()
            },
            self.background,
        );
        if self.dashed {
            let span = Rectangle {
                x: b.x,
                y: b.y + r,
                width: CARD_EDGE,
                height: (b.height - 2.0 * r).max(0.0),
            };
            renderer.fill_quad(
                renderer::Quad {
                    bounds: span,
                    ..Default::default()
                },
                self.background,
            );
            for corner in [b.y, b.y + b.height - r] {
                edge_ring(
                    renderer,
                    b,
                    Rectangle {
                        x: b.x,
                        y: corner,
                        width: CARD_EDGE,
                        height: r,
                    },
                    self.edge,
                    r,
                );
            }
            for (start, length) in super::dashed::dashes(span.height, CARD_EDGE) {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: b.x,
                            y: span.y + start,
                            width: CARD_EDGE,
                            height: length,
                        },
                        snap: true,
                        ..Default::default()
                    },
                    self.edge,
                );
            }
        } else {
            edge_ring(
                renderer,
                b,
                Rectangle {
                    width: CARD_EDGE,
                    ..b
                },
                self.edge,
                r,
            );
        }
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

/// A 1px `border-bottom: dashed` across the card.
struct DashedRule {
    color: Color,
}

impl Widget<Message, Theme, iced::Renderer> for DashedRule {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(CARD_LINE))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fixed(CARD_LINE))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let b = layout.bounds();
        for (start, length) in super::dashed::dashes(b.width, CARD_LINE) {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: b.x + start,
                        y: b.y,
                        width: length,
                        height: CARD_LINE,
                    },
                    snap: true,
                    ..Default::default()
                },
                self.color,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thread_edges_follow_whose_turn_it_is() {
        use serde_json::json;
        assert_eq!(
            turn(&json!({"state":"draft","messages":[{"author":"session"}]})),
            Turn::Yours
        );
        assert_eq!(
            turn(&json!({"state":"sent","messages":[{"author":"user"}]})),
            Turn::Theirs
        );
        assert_eq!(
            turn(&json!({"state":"answered","messages":[{"author":"user"},{"author":"session"}]})),
            Turn::Yours
        );
        assert_eq!(turn(&json!({"state":"sent","messages":[]})), Turn::Theirs);
        assert_eq!(
            turn(&json!({"state":"resolved","messages":[{"author":"session"}]})),
            Turn::Resolved
        );
        assert_eq!(
            [Turn::Yours, Turn::Theirs, Turn::Resolved].map(edge_token),
            ["amber", "blue", "green"]
        );
    }

    #[test]
    fn thread_labels_match_the_dashboard_wording() {
        use serde_json::json;
        assert_eq!(author_label(&json!({"author":"session"})), "agent");
        assert_eq!(author_label(&json!({"author":"user"})), "you");
        assert_eq!(changes_label(4, 1), "↗ changes in Rev 4 · 1 file");
        assert_eq!(changes_label(4, 3), "↗ changes in Rev 4 · 3 files");
        assert_eq!(thread_summary(&json!({"messages":[]})), "resolved");
        assert_eq!(thread_summary(&json!({"messages":[{"body":"  "}]})), "");
        let long = "x".repeat(THREAD_SUMMARY_CHARS + 1);
        assert_eq!(
            thread_summary(&json!({"messages":[{"body":long}]}))
                .chars()
                .count(),
            THREAD_SUMMARY_CHARS + 1
        );
        assert_eq!(
            anchor_note(&json!({"anchor_status":"changed","line":2})).as_deref(),
            Some("this line changed since the comment was written (was line 2)")
        );
    }

    #[test]
    fn inner_corners_stay_inside_the_card_border() {
        let d = Design::default();
        let outer = d.px("radius-card");
        let top = inner_radius(d, true);
        assert_eq!(
            (top.top_left, top.top_right),
            ((outer - CARD_EDGE).max(0.0), (outer - CARD_LINE).max(0.0))
        );
        assert_eq!((top.bottom_left, top.bottom_right), (0.0, 0.0));
        let bottom = inner_radius(d, false);
        assert_eq!((bottom.top_left, bottom.top_right), (0.0, 0.0));
        assert_eq!(bottom.bottom_left, top.top_left);
    }

    #[test]
    fn revision_links_only_describe_agent_changes_with_files() {
        use serde_json::json;
        let mut reply = json!({"author":"session","changes_rev":3,"changed_files":["a","b"]});
        assert_eq!(agent_changes(&reply), Some((3, 2)));
        reply["author"] = json!("user");
        assert_eq!(agent_changes(&reply), None);
        reply["author"] = json!("session");
        reply["changed_files"] = json!([]);
        assert_eq!(agent_changes(&reply), None);
    }

    #[test]
    fn resolved_thread_expansion_is_scoped_to_the_open_review() {
        use serde_json::json;
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(2);
        app.ui.route = super::super::state::Route::Review(2);
        app.ui.review.detail =
            json!({"threads":[{"id":7,"state":"resolved"},{"id":8,"state":"draft"}]});
        app.review_comment_edit(Edit::ToggleResolved {
            review: 2,
            thread: 8,
        });
        app.review_comment_edit(Edit::ToggleResolved {
            review: 3,
            thread: 7,
        });
        assert!(app.ui.review_comments.expanded_resolved.is_empty());
        let toggle = Edit::ToggleResolved {
            review: 2,
            thread: 7,
        };
        app.review_comment_edit(toggle.clone());
        assert!(app.ui.review_comments.expanded_resolved.contains(&(2, 7)));
        app.review_comment_edit(toggle);
        assert!(app.ui.review_comments.expanded_resolved.is_empty());
        assert_eq!(
            thread_summary(&json!({"messages":[{"body":"one\n二"}]})),
            "one 二"
        );
    }

    #[test]
    fn anchors_distinguish_moved_lines_from_missing_lines_and_pending_revisions() {
        use serde_json::json;
        let moved = json!({"anchor_status":"moved", "line":5,"current_line":11});
        assert_eq!(
            anchor_note(&moved).as_deref(),
            Some("moved from line 5 to 11")
        );
        assert!(anchor_note(&json!({"anchor_status":"unknown"}))
            .unwrap()
            .contains("could not"));
        assert!(anchor_note(&json!({"anchor_status":"same"})).is_none());

        let touched = json!({"changed_ahead":true});
        assert_eq!(
            ahead(&touched, &json!({"latest_rev":3,"viewer":{"pinned_rev":2}})),
            Some(Ahead::Advance(3))
        );
        assert_eq!(
            ahead(&touched, &json!({"latest_rev":3,"viewer":{"pinned_rev":3}})),
            Some(Ahead::Current)
        );
        assert_eq!(ahead(&touched, &json!({"latest_rev":0})), None);
    }

    #[test]
    fn rendered_block_comments_capture_file_snapshot_and_reject_old_file_events() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(4);
        app.ui.review.generation = 8;
        app.ui.review.file = "notes.md".into();
        app.ui.review.detail = serde_json::json!({"review":{"mode":"file"}});
        app.ui.review.snapshot = Some(10);
        app.ui.review.preview.snapshot = Some(42);
        app.ui.review.preview.content = Some(super::super::review_document::Document::parse(
            "# Title\n\n- first\n- 日本語\n\n```rust\nfn main() {}\n```",
        ));
        app.review_comment_edit(Edit::Preview {
            review: 4,
            generation: 7,
            line: 4,
        });
        assert!(app.ui.review_comments.active.is_none());
        app.review_comment_edit(Edit::Preview {
            review: 4,
            generation: 8,
            line: 4,
        });
        let comments = &app.ui.review_comments;
        let anchor = comments.active.as_ref().unwrap();
        let ClientMsg::AddReviewComment {
            line,
            side,
            excerpt,
            anchor_snapshot_id,
            ..
        } = command(anchor, &comments.drafts[anchor], false)
        else {
            panic!()
        };
        assert_eq!(
            (line, side, excerpt.as_str(), anchor_snapshot_id),
            (4, ReviewSide::Right, "- 日本語", Some(42))
        );
        app.review_comment_edit(Edit::Preview {
            review: 4,
            generation: 8,
            line: 6,
        });
        let comments = &app.ui.review_comments;
        let anchor = comments.active.as_ref().unwrap();
        assert_eq!(
            comments.drafts[anchor].excerpt,
            "```rust\nfn main() {}\n```"
        );
        assert_eq!(anchor.snapshot, Some(42));
        assert!(block_composer(&app, "other.md").is_none());
        assert!(block_composer(&app, "notes.md").is_some());
        app.ui.review.generation = 9;
        app.review_comment_edit(Edit::Preview {
            review: 4,
            generation: 8,
            line: 4,
        });
        assert_eq!(
            app.ui.review_comments.active.as_ref().unwrap().path,
            "notes.md"
        );
    }
    #[test]
    fn image_comment_uses_the_diff_snapshot_and_file_anchor() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(4);
        app.ui.review.file = "diagram.png".into();
        app.ui.review.snapshot = Some(42);
        app.review_comment_edit(Edit::Begin);
        let comments = &app.ui.review_comments;
        let anchor = comments.active.as_ref().unwrap();
        let ClientMsg::AddReviewComment {
            path,
            line,
            side,
            excerpt,
            anchor_snapshot_id,
            ..
        } = command(anchor, &comments.drafts[anchor], false)
        else {
            panic!()
        };
        assert_eq!(
            (
                path.as_str(),
                line,
                side,
                excerpt.as_str(),
                anchor_snapshot_id
            ),
            ("diagram.png", 1, ReviewSide::Right, "diagram.png", Some(42))
        );
    }
    #[test]
    fn comment_keeps_the_captured_side_snapshot_and_body_on_failure() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(4);
        app.ui.review.file = "src/main.rs".into();
        app.ui.review.stack.files = super::super::review_stack::split(
            "diff --git a/src/main.rs b/src/main.rs\n@@ -7 +7 @@\n-previous\n+current\n",
        );
        app.ui.review.stack.snapshot = Some(42);
        app.review_comment_edit(Edit::BeginAt {
            path: "src/main.rs".into(),
            row: 1,
        });
        app.review_comment_edit(Edit::Body(text_editor::Action::Edit(
            text_editor::Edit::Paste(std::sync::Arc::new("Please explain this removal.".into())),
        )));
        app.ui.review.stack.snapshot = Some(99);
        let comments = &app.ui.review_comments;
        let anchor = comments.active.as_ref().unwrap();
        let ClientMsg::AddReviewComment {
            line,
            side,
            anchor_snapshot_id,
            body,
            ..
        } = command(anchor, &comments.drafts[anchor], false)
        else {
            panic!()
        };
        assert_eq!(
            (line, side, anchor_snapshot_id),
            (7, ReviewSide::Left, Some(42))
        );
        assert_eq!(body, "Please explain this removal.");
        app.review_comment_edit(Edit::Submit(false));
        let seq = *app.ui.review_comments.requests.keys().next().unwrap();
        app.review_comment_edit(Edit::Submit(false));
        assert_eq!(app.ui.review_comments.requests.len(), 1);
        app.review_comment_result(seq, &Err("Disconnected. Check before retrying.".into()));
        let anchor = app.ui.review_comments.active.as_ref().unwrap();
        let draft = &app.ui.review_comments.drafts[anchor];
        assert!(!draft.pending);
        assert_eq!(draft.body.text(), body);
        assert!(!draft.error.is_empty());
        app.review_comment_edit(Edit::Submit(true));
        let seq = *app.ui.review_comments.requests.keys().next().unwrap();
        app.ui.route = super::super::state::Route::Sessions;
        app.review_comment_result(seq, &Ok(Some(1)));
        assert_eq!(app.ui.route, super::super::state::Route::Sessions);
        assert!(app.ui.review_comments.active.is_none());
    }
}
