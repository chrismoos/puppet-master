use super::{
    code_highlight, code_surface, design,
    design::Design,
    review_diff::{self, Diff, Kind, Row},
    review_select::{self, Mark, Selection},
    shell::{txt, BODY_LINE_HEIGHT},
    state::{Action, Request, Route},
};
use crate::{App, Message};
use iced::{
    widget::{button, column, container, row, scrollable, space, text},
    Color, Element, Fill, Padding, Task,
};
use pm_protocol::domain::ReviewSide;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const SCROLL_ID: &str = "review-stack-scroll";
/// The find bar's height and its gap from the top, which a revealed match clears.
const SEARCH_BAR_CLEARANCE: f32 = 48.0;
/// The stack's vertical bar is sized like the browser's native bar under the
/// pointer, since `.review-diff` leaves it unstyled.
const RAIL: super::long_scrollbar::Rail = super::long_scrollbar::Rail {
    width: 14.0,
    thumb: 10.0,
    margin: 1.0,
};

const RULE: f32 = 1.0;
const HEAD_PADDING: [f32; 2] = [7.0, 14.0];
const HEAD_GAP: f32 = 9.0;
const PATH_SIZE: f32 = 11.5;
const STAT_SIZE: f32 = 10.5;
/// `.review-file.is-viewed .review-file-head { opacity: 0.6 }`.
const VIEWED_OPACITY: f32 = 0.6;
const TOGGLE_SIZE: f32 = 10.0;
const TOGGLE_GAP: f32 = 5.0;
const CHECK_SIZE: f32 = 13.0;
/// Chromium's default checkbox margin, `3px 3px 3px 4px`.
const CHECK_MARGIN: Padding = Padding {
    top: 3.0,
    right: 3.0,
    bottom: 3.0,
    left: 4.0,
};
const HUNK_SIZE: f32 = 11.0;
const HUNK_PADDING: [f32; 2] = [3.0, 14.0];
const FONT_SIZE: f32 = 12.0;
/// `.review-row { line-height: 1.62 }`, which the gutters inherit as a factor.
const LINE_FACTOR: f32 = 1.62;
const NUMBER_SIZE: f32 = 10.5;
const NUMBER_WIDTH: f32 = 44.0;
const NUMBER_PADDING: f32 = 9.0;
const SIGN_WIDTH: f32 = 20.0;
const CODE_PADDING: f32 = 14.0;
const EMPTY_SIZE: f32 = 13.0;
/// `.review-empty` padding plus the `.muted-line` vertical margin.
const EMPTY_PADDING: [f32; 2] = [20.0, 16.0];
const THREAD_MARGIN: Padding = Padding {
    top: 6.0,
    right: 14.0,
    bottom: 10.0,
    left: 88.0,
};
const STRAY_THREAD_MARGIN: Padding = Padding {
    top: 6.0,
    right: 0.0,
    bottom: 10.0,
    left: 0.0,
};
const STRAYS_PADDING: Padding = Padding {
    top: 8.0,
    right: 16.0,
    bottom: 12.0,
    left: 16.0,
};
const PREVIEW_PADDING: Padding = Padding {
    top: 20.0,
    right: 24.0,
    bottom: 24.0,
    left: 24.0,
};
const PREVIEW_MAX_WIDTH: f32 = 820.0;
const IMAGE_PREVIEW_HEIGHT: f32 = 480.0;

static EMPTY: Diff = Diff {
    rows: Vec::new(),
    added: 0,
    removed: 0,
    binary: false,
    new_file: false,
    deleted_file: false,
    unreadable: None,
};

#[derive(Default)]
pub struct Loaded {
    pub generation: u64,
    pub preview: super::review_preview::Preview,
}

#[derive(Default)]
pub struct Stack {
    pub review: Option<u64>,
    pub generation: u64,
    pub busy: bool,
    pub error: String,
    pub files: HashMap<String, Diff>,
    pub highlights: HashMap<String, Vec<Option<code_highlight::Line>>>,
    pub snapshot: Option<u64>,
    pub previews: HashMap<String, Loaded>,
    folds: HashMap<String, bool>,
    scrolled: Option<String>,
    selection: Option<Selection>,
    /// The diff's scroll offset and visible height, which select the file
    /// sections worth building.
    pub viewport: (f32, f32),
    selected_at_press: bool,
}

impl Stack {
    /// Scrolls to the rail's file again on the next poll, even when it is the
    /// file already selected.
    pub fn rescroll(&mut self) {
        self.scrolled = None;
    }

    pub fn unfold(&mut self, path: &str) {
        self.folds.insert(path.to_owned(), false);
    }
}

#[derive(Debug, Clone)]
pub enum Edit {
    Fold(String),
    /// A press in the stack, on a code row's caret or elsewhere.
    Press(Option<Mark>),
    Extend(Mark),
    Unselect,
    Copy,
    /// A press and release on one row, which comments on it only when no text was selected.
    Click {
        path: String,
        row: usize,
    },
}

/// The path on a `diff --git a/X b/Y` line. When the file kept its name both
/// halves match, which settles paths that themselves contain ` b/`.
fn file_path(line: &str) -> Option<&str> {
    const SEPARATOR: &str = " b/";
    let rest = line.strip_prefix("diff --git a/")?;
    let half = rest.len().checked_sub(SEPARATOR.len())? / 2;
    if rest.len() == 2 * half + SEPARATOR.len()
        && rest.is_char_boundary(half)
        && rest.get(half..half + SEPARATOR.len()) == Some(SEPARATOR)
        && rest[..half] == rest[half + SEPARATOR.len()..]
    {
        return Some(&rest[half + SEPARATOR.len()..]);
    }
    rest.rsplit_once(SEPARATOR).map(|(_, path)| path)
}

pub fn split(text: &str) -> HashMap<String, Diff> {
    let mut files = HashMap::new();
    let mut current: Option<(&str, String)> = None;
    for line in text.lines() {
        if let Some(path) = file_path(line) {
            if let Some((path, body)) = current.take() {
                files.insert(path.to_owned(), review_diff::parse(&body));
            }
            current = Some((path, String::new()));
        }
        if let Some((_, body)) = current.as_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    if let Some((path, body)) = current {
        files.insert(path.to_owned(), review_diff::parse(&body));
    }
    files
}

/// Highlights every file once per loaded diff, so drawing never re-tokenizes.
pub fn highlight(
    files: &HashMap<String, Diff>,
) -> HashMap<String, Vec<Option<code_highlight::Line>>> {
    files
        .iter()
        .filter(|(_, diff)| !diff.binary)
        .map(|(path, diff)| (path.clone(), code_highlight::file_rows(path, &diff.rows)))
        .collect()
}

fn snapshot(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

pub(super) fn paths(detail: &Value) -> impl Iterator<Item = &str> {
    detail["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

pub(super) fn threads<'a>(detail: &'a Value, path: &'a str) -> impl Iterator<Item = &'a Value> {
    detail["threads"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(move |thread| thread["path"].as_str() == Some(path))
}

pub(super) fn thread_anchor(thread: &Value) -> Option<(u32, bool)> {
    let line = u32::try_from(thread["current_line"].as_u64()?).ok()?;
    Some((line, thread["side"].as_str() == Some("left")))
}

pub(super) fn row_anchor(row: &Row) -> Option<(u32, bool)> {
    row.anchor()
        .map(|(line, side)| (line, side == ReviewSide::Left))
}

fn unchanged(diff: &Diff) -> bool {
    !diff.binary
        && diff.unreadable.is_none()
        && !diff.deleted_file
        && diff.added == 0
        && diff.removed == 0
}

/// A deleted or unchanged file starts folded once every thread on it is resolved.
fn folded(stack: &Stack, detail: &Value, path: &str, diff: &Diff) -> bool {
    if let Some(&folded) = stack.folds.get(path) {
        return folded;
    }
    if !(unchanged(diff) || diff.deleted_file) {
        return false;
    }
    let mut threads = threads(detail, path).peekable();
    threads.peek().is_some() && threads.all(|thread| thread["state"].as_str() == Some("resolved"))
}

/// Whether a rendered preview replaces the file's diff rows.
pub(super) fn rows_hidden_by_preview(app: &App, path: &str) -> bool {
    let previewable =
        super::review_image::is_image(path) || super::review_preview::is_markdown(path);
    previewable && super::review_preview::enabled_for(app, path)
}

/// How far below the stack's top a revealed match lands, clear of the pinned
/// file head and the find bar.
pub(super) fn search_inset() -> f32 {
    super::review_sticky::pinned_head_height() + SEARCH_BAR_CLEARANCE
}

/// Whether a file's diff rows are on screen, the only rows a selection can copy.
fn shows_rows(app: &App, path: &str, diff: &Diff) -> bool {
    let reader = &app.ui.review;
    let previewable =
        super::review_image::is_image(path) || super::review_preview::is_markdown(path);
    !diff.binary
        && !super::review_viewer::viewed(&reader.detail, path)
        && !folded(&reader.stack, &reader.detail, path, diff)
        && !(previewable && super::review_preview::enabled_for(app, path))
}

pub(super) fn selected_text(app: &App) -> String {
    let reader = &app.ui.review;
    let Some(selection) = reader.stack.selection else {
        return String::new();
    };
    let files: Vec<Option<&[Row]>> = paths(&reader.detail)
        .map(|path| {
            let diff = reader.stack.files.get(path)?;
            shows_rows(app, path, diff).then_some(diff.rows.as_slice())
        })
        .collect();
    review_select::copied_text(selection, &files)
}

pub fn file_id(path: &str) -> iced::advanced::widget::Id {
    iced::advanced::widget::Id::from(format!("review-stack-file-{path}"))
}

pub fn focus_composer() -> Task<Message> {
    super::scroll_reveal::reveal(SCROLL_ID, super::review_comments::COMPOSER_CARD_ID).chain(
        super::controls::focus(super::review_comments::COMPOSER_ID.into(), false),
    )
}

impl App {
    pub(super) fn load_review_stack(&mut self) {
        let Some(id) = self.ui.review.id else {
            return;
        };
        let viewer = &self.ui.review.detail["viewer"];
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        query.append_pair("view", viewer["view"].as_str().unwrap_or_default());
        query.append_pair(
            "context",
            &viewer["context"]
                .as_u64()
                .unwrap_or(super::reviews::DEFAULT_CONTEXT)
                .to_string(),
        );
        let query = query.finish();
        let stack = &mut self.ui.review.stack;
        if stack.review != Some(id) {
            let generation = stack.generation;
            *stack = Stack {
                review: Some(id),
                generation,
                ..Default::default()
            };
        }
        stack.generation = stack.generation.wrapping_add(1);
        stack.busy = true;
        stack.error.clear();
        let generation = stack.generation;
        self.api(
            Request::ReviewStack(id, generation),
            "GET",
            &format!("api/reviews/{id}/diff?{query}"),
            None,
        );
    }

    pub fn review_stack_result(&mut self, id: u64, generation: u64, render: &Value) {
        let stack = &mut self.ui.review.stack;
        if stack.review != Some(id) || stack.generation != generation {
            return;
        }
        stack.busy = false;
        let Some(text) = render["text"].as_str() else {
            stack.error = "The controller did not return a readable diff.".into();
            return;
        };
        stack.files = split(text);
        stack.highlights = highlight(&stack.files);
        stack.selection = None;
        stack.snapshot = snapshot(&render["snapshot"]);
    }

    pub fn review_stack_failed(&mut self, id: u64, generation: u64, error: String) {
        let stack = &mut self.ui.review.stack;
        if stack.review == Some(id) && stack.generation == generation {
            stack.busy = false;
            stack.error = error;
        }
    }

    pub fn review_stack_preview_result(
        &mut self,
        id: u64,
        generation: u64,
        path: String,
        response: Result<&Value, String>,
    ) {
        let stack = &mut self.ui.review.stack;
        if stack.review != Some(id) {
            return;
        }
        let Some(loaded) = stack
            .previews
            .get_mut(&path)
            .filter(|loaded| loaded.generation == generation)
        else {
            return;
        };
        let preview = &mut loaded.preview;
        preview.busy = false;
        match response.and_then(super::review_preview::decode) {
            Ok((content, snapshot)) => {
                preview.content = Some(content);
                preview.snapshot = snapshot;
                preview.error.clear();
            }
            Err(error) => {
                preview.content = None;
                preview.snapshot = None;
                preview.error = error;
            }
        }
    }

    pub fn review_stack_edit(&mut self, edit: Edit) -> Task<Message> {
        let stack = &mut self.ui.review.stack;
        match edit {
            Edit::Fold(path) => {
                let reader = &self.ui.review;
                let diff = reader.stack.files.get(&path).unwrap_or(&EMPTY);
                let next = !folded(&reader.stack, &reader.detail, &path, diff);
                self.ui.review.stack.folds.insert(path, next);
            }
            Edit::Press(hit) => {
                stack.selected_at_press = stack
                    .selection
                    .is_some_and(|selection| !selection.is_collapsed());
                stack.selection = hit.map(Selection::at);
            }
            Edit::Extend(mark) => {
                if let Some(selection) = stack.selection.as_mut() {
                    selection.focus = mark;
                }
            }
            Edit::Unselect => {
                stack.selection = None;
                stack.selected_at_press = false;
            }
            Edit::Copy => {
                let text = selected_text(self);
                if !text.is_empty() {
                    return self.ui_update(Action::Copy(text));
                }
            }
            Edit::Click { path, row } => {
                let outcome = review_select::click(stack.selected_at_press, stack.selection);
                stack.selected_at_press = false;
                match outcome {
                    review_select::Click::Keep => {}
                    review_select::Click::Clear => stack.selection = None,
                    review_select::Click::Comment => {
                        stack.selection = None;
                        return self.ui_update(Action::ReviewComment(
                            super::review_comments::Edit::BeginAt { path, row },
                        ));
                    }
                }
            }
        }
        Task::none()
    }

    fn load_review_stack_previews(&mut self, id: u64) {
        let reader = &self.ui.review;
        let generation = reader.stack.generation;
        let wanted: Vec<String> = paths(&reader.detail)
            .filter(|path| {
                super::review_preview::is_markdown(path)
                    && super::review_preview::enabled_for(self, path)
                    && !super::review_viewer::viewed(&reader.detail, path)
                    && reader
                        .stack
                        .previews
                        .get(*path)
                        .is_none_or(|loaded| loaded.generation != generation)
            })
            .map(str::to_owned)
            .collect();
        let view = reader.detail["viewer"]["view"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        for path in wanted {
            let loaded = self
                .ui
                .review
                .stack
                .previews
                .entry(path.clone())
                .or_default();
            loaded.generation = generation;
            loaded.preview.busy = true;
            let mut query = url::form_urlencoded::Serializer::new(String::new());
            query.append_pair("file", &path);
            query.append_pair("view", &view);
            self.api(
                Request::ReviewStackPreview(id, generation, path),
                "GET",
                &format!("api/reviews/{id}/file?{}", query.finish()),
                None,
            );
        }
    }

    /// Loads previews the stack is missing and scrolls it to the rail's file
    /// whenever that selection changes.
    pub fn poll_review_stack(&mut self) -> Task<Message> {
        let Some(id) = self
            .ui
            .review
            .id
            .filter(|id| self.ui.route == Route::Review(*id))
        else {
            return Task::none();
        };
        let reader = &self.ui.review;
        if reader.busy || reader.stack.busy || reader.stack.review != Some(id) {
            return Task::none();
        }
        self.load_review_stack_previews(id);
        let file = self.ui.review.file.clone();
        if file.is_empty() || self.ui.review.stack.scrolled.as_deref() == Some(file.as_str()) {
            return Task::none();
        }
        self.ui.review.stack.scrolled = Some(file.clone());
        if self.ui.review_viewer.thread_jump.is_some()
            || self.ui.review_search.jump.is_some()
            || self.review_scroll_restoring(id)
        {
            return Task::none();
        }
        super::scroll_reveal::snap(SCROLL_ID, file_id(&file))
    }
}

#[derive(Clone, Copy)]
struct Paint {
    background: Color,
    foreground: Color,
    gutter: Color,
    hunk: Color,
    line: Color,
    row_hover: Color,
    add_background: Color,
    delete_background: Color,
    add_hover: Color,
    delete_hover: Color,
    add: Color,
    delete: Color,
    selection: Color,
    surface_tokens: [Color; code_surface::Role::ALL.len()],
}
impl Paint {
    fn of(app: &App) -> Self {
        let theme = super::terminal_theme::native(&app.ui.terminal_theme);
        let surface = code_surface::Surface::of(&theme);
        Self {
            background: surface.background,
            foreground: surface.foreground,
            gutter: surface.gutter,
            hunk: surface.hunk,
            line: surface.line,
            row_hover: surface.row_hover,
            add_background: surface.add_background,
            delete_background: surface.delete_background,
            add_hover: surface.add_hover,
            delete_hover: surface.delete_hover,
            add: app.ui.design.color("green"),
            delete: app.ui.design.color("red"),
            selection: app.ui.design.color("blue"),
            surface_tokens: code_surface::Role::ALL.map(|role| surface.token(role)),
        }
    }

    fn token(&self, role: code_surface::Role) -> Color {
        self.surface_tokens[role.index()]
    }
}

fn fill(color: Color) -> container::Style {
    container::Style {
        background: Some(color.into()),
        ..Default::default()
    }
}

fn rule<'a>(color: Color) -> Element<'a, Message> {
    container(space::horizontal())
        .width(Fill)
        .height(RULE)
        .style(move |_| fill(color))
        .into()
}

fn vertical_rule<'a>(color: Color) -> Element<'a, Message> {
    container(space::vertical())
        .width(RULE)
        .height(Fill)
        .style(move |_| fill(color))
        .into()
}

fn empty<'a>(d: Design, message: impl Into<String>) -> Element<'a, Message> {
    container(txt(d, message.into(), EMPTY_SIZE).color(d.color("muted")))
        .padding(EMPTY_PADDING)
        .width(Fill)
        .into()
}

fn plain() -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    |_, _| button::Style::default()
}

pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let reader = &app.ui.review;
    let stack = &reader.stack;
    let selection = stack
        .selection
        .filter(|selection| !selection.is_collapsed());
    let mut heads = Vec::new();
    let content: Element<'_, Message> = if stack.files.is_empty() && stack.busy {
        empty(d, "Loading review…")
    } else if stack.files.is_empty() && !stack.error.is_empty() {
        container(txt(d, &stack.error, EMPTY_SIZE).color(d.color("red")))
            .padding(EMPTY_PADDING)
            .into()
    } else if paths(&reader.detail).next().is_none() {
        empty(d, "nothing to show in this view")
    } else {
        let paint = Paint::of(app);
        heads = paths(&reader.detail)
            .map(|path| file_head(app, path))
            .collect();
        let review = reader.id.unwrap_or_default();
        let mut top = 0.0;
        let mut frame = Vec::new();
        let sections: Vec<Element<'_, Message>> = paths(&reader.detail)
            .enumerate()
            .map(|(file, path)| {
                let key = section_key(app, review, path);
                let height = SECTIONS.with_borrow(|sections| sections.heights.get(&key).copied());
                let build = shown(top, height, stack.viewport);
                top += height.unwrap_or_default();
                frame.push((key, build));
                match height {
                    Some(height) if !build => container(space::vertical().height(height))
                        .id(file_id(path))
                        .width(Fill)
                        .into(),
                    _ => section(app, paint, file, path, selection),
                }
            })
            .collect();
        SECTIONS.with_borrow_mut(|sections| sections.frame = frame);
        column(sections).width(Fill).into()
    };
    let review = reader.id.unwrap_or_default();
    let sticky = super::review_sticky::sticky(
        scrollable(review_select::area(content, selection.is_some()))
            .id(SCROLL_ID)
            .on_scroll(move |viewport| {
                Message::ReviewScroll(
                    review,
                    viewport.absolute_offset().y,
                    viewport.bounds().height,
                )
            })
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::hidden(),
            ))
            .width(Fill)
            .height(Fill),
        heads,
    );
    let stack = container(super::long_scrollbar::beside(
        sticky,
        iced::advanced::widget::Id::from(SCROLL_ID),
        RAIL,
        super::scroll_fade::weighted_style(
            &app.ui.scroll_fade,
            SCROLL_ID,
            design::ScrollbarWeight::Strong,
        ),
    ))
    .width(Fill)
    .height(Fill)
    .style(move |_| fill(d.color("bg")));
    if !app.ui.review_search.open {
        return stack.into();
    }
    let [top, right] = super::review_search::BAR_INSET;
    iced::widget::stack![
        stack,
        container(super::review_search::bar(app))
            .align_right(Fill)
            .padding(Padding {
                top,
                right,
                ..Padding::ZERO
            }),
    ]
    .into()
}

/// File sections this many viewport heights beyond the visible part of the
/// diff are still built, so a scroll reveals built rows.
const BUILD_MARGIN_VIEWPORTS: f32 = 1.0;
/// The visible height assumed before the diff first reports one.
const UNKNOWN_VIEWPORT_HEIGHT: f32 = 2000.0;

/// What a file section's height depends on, so a stale height is never
/// reused for a section that has changed shape.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SectionKey {
    review: u64,
    path: String,
    viewed: bool,
    folded: bool,
    preview: bool,
    rows: usize,
    threads: usize,
}

/// The last measured height of every file section, and which sections the
/// current frame built. A section far from the viewport is replaced by a
/// spacer of its measured height, since building every row of a large review
/// on each update makes typing, scrolling and resizing lag.
#[derive(Default)]
struct Sections {
    frame: Vec<(SectionKey, bool)>,
    heights: HashMap<SectionKey, f32>,
}

thread_local! {
    static SECTIONS: std::cell::RefCell<Sections> = std::cell::RefCell::new(Sections::default());
}

fn section_key(app: &App, review: u64, path: &str) -> SectionKey {
    let reader = &app.ui.review;
    let diff = reader.stack.files.get(path).unwrap_or(&EMPTY);
    let previewable =
        super::review_image::is_image(path) || super::review_preview::is_markdown(path);
    SectionKey {
        review,
        path: path.to_owned(),
        viewed: super::review_viewer::viewed(&reader.detail, path),
        folded: folded(&reader.stack, &reader.detail, path, diff),
        preview: previewable && super::review_preview::enabled_for(app, path),
        rows: diff.rows.len(),
        threads: reader.detail["threads"].as_array().map_or(0, |threads| {
            threads
                .iter()
                .filter(|thread| thread["path"].as_str() == Some(path))
                .count()
        }),
    }
}

/// Whether a section starting at `top` is near enough the viewport to build.
/// A section with no measured height is always built so it can be measured.
fn shown(top: f32, height: Option<f32>, (offset, visible): (f32, f32)) -> bool {
    let Some(height) = height else {
        return true;
    };
    let visible = if visible > 0.0 {
        visible
    } else {
        UNKNOWN_VIEWPORT_HEIGHT
    };
    let margin = visible * BUILD_MARGIN_VIEWPORTS;
    top + height >= offset - margin && top <= offset + visible + margin
}

/// Where a file's section starts when the last frame of `review` drew it as a
/// spacer, so nothing inside it, such as a thread card, can be scrolled to.
pub(super) fn unbuilt_section_top(review: u64, path: &str) -> Option<f32> {
    SECTIONS.with_borrow(|sections| {
        let mut top = 0.0;
        for (key, built) in &sections.frame {
            if key.review == review && key.path == path {
                return (!built).then_some(top);
            }
            top += sections.heights.get(key).copied().unwrap_or_default();
        }
        None
    })
}

/// Records the laid-out height of each section this frame built, in order.
pub(super) fn record_heights(sections: &[(f32, f32)]) {
    SECTIONS.with_borrow_mut(|state| {
        let Sections { frame, heights } = state;
        for ((key, built), (_, height)) in frame.iter().zip(sections) {
            if *built {
                heights.insert(key.clone(), *height);
            }
        }
    });
}

fn file_head<'a>(app: &'a App, path: &'a str) -> Element<'a, Message> {
    let reader = &app.ui.review;
    let diff = reader.stack.files.get(path).unwrap_or(&EMPTY);
    let viewed = super::review_viewer::viewed(&reader.detail, path);
    let previewable =
        super::review_image::is_image(path) || super::review_preview::is_markdown(path);
    let preview = previewable && super::review_preview::enabled_for(app, path);
    head(app, path, diff, viewed, previewable, preview)
}

fn section<'a>(
    app: &'a App,
    paint: Paint,
    file: usize,
    path: &'a str,
    selection: Option<Selection>,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let reader = &app.ui.review;
    let diff = reader.stack.files.get(path).unwrap_or(&EMPTY);
    let viewed = super::review_viewer::viewed(&reader.detail, path);
    let folded = folded(&reader.stack, &reader.detail, path, diff);
    let image = super::review_image::is_image(path);
    let previewable = image || super::review_preview::is_markdown(path);
    let preview = previewable && super::review_preview::enabled_for(app, path);
    let mut body = column![head(app, path, diff, viewed, previewable, preview)].width(Fill);
    if !viewed && !folded {
        if diff.binary && !image {
            body = body.push(empty(d, "binary file"));
        }
        if diff.binary && image && !preview {
            body = body.push(empty(d, "binary image (preview toggled off)"));
        }
        if let Some(side) = &diff.unreadable {
            body = body.push(empty(
                d,
                format!("the {side} of this file could not be read, so no diff is shown"),
            ));
        }
        if preview && image {
            body = body.push(if reader.file == path {
                container(super::review_image::view(app))
                    .width(Fill)
                    .height(IMAGE_PREVIEW_HEIGHT)
                    .into()
            } else {
                empty(d, "select this file to load the image preview")
            });
        } else if preview {
            body = body.push(markdown_preview(app, path));
        } else if !diff.binary {
            body = body.push(rows(app, paint, file, path, diff, selection));
        }
        if !preview {
            if let Some(strays) = strays(app, path, diff) {
                body = body.push(strays);
            }
        }
    }
    container(body).id(file_id(path)).width(Fill).into()
}

fn head<'a>(
    app: &'a App,
    path: &'a str,
    diff: &'a Diff,
    viewed: bool,
    previewable: bool,
    preview: bool,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let reader = &app.ui.review;
    let page = d.color("bg");
    let fade = move |color: Color| {
        if viewed {
            design::over(
                Color {
                    a: color.a * VIEWED_OPACITY,
                    ..color
                },
                page,
            )
        } else {
            color
        }
    };
    let busy = reader.busy || app.review_viewer_busy(reader.id.unwrap_or_default());
    let mut line = row![txt(d, path, PATH_SIZE).color(fade(d.color("bright")))]
        .spacing(HEAD_GAP)
        .align_y(iced::Center);
    if diff.deleted_file || unchanged(diff) {
        let (label, color) = if diff.deleted_file {
            ("deleted file", d.color("red"))
        } else {
            ("no changes at this revision", d.color("muted"))
        };
        line = line.push(
            super::controls::button(
                iced::widget::rich_text([iced::widget::text::Span::<'static, ()>::new(label)
                    .underline(true)
                    .color(fade(color))])
                .size(STAT_SIZE)
                .font(d.font())
                .line_height(text::LineHeight::Relative(BODY_LINE_HEIGHT)),
            )
            .padding(0)
            .style(plain())
            .on_press(Message::Ui(Action::ReviewStack(Edit::Fold(
                path.to_owned(),
            )))),
        );
    } else {
        line = line.push(
            txt(d, format!("+{} −{}", diff.added, diff.removed), STAT_SIZE)
                .color(fade(d.color("muted"))),
        );
    }
    if previewable {
        line = line.push(toggle(
            d,
            preview,
            if super::review_image::is_image(path) {
                "Image preview"
            } else {
                "Render preview"
            },
            (!busy).then(|| {
                Message::Ui(Action::ReviewViewer(super::review_viewer::Edit::Preview(
                    path.to_owned(),
                    !preview,
                )))
            }),
            fade(d.color("slate")),
        ));
    }
    line = line.push(space::horizontal());
    line = line.push(toggle(
        d,
        viewed,
        "Viewed",
        (!busy).then(|| {
            Message::Ui(Action::ReviewViewer(super::review_viewer::Edit::Viewed(
                path.to_owned(),
                !viewed,
            )))
        }),
        fade(d.color("slate")),
    ));
    let background = fade(d.color("panel-2"));
    let border = fade(d.color("line"));
    container(column![
        rule(border),
        container(line).padding(HEAD_PADDING).width(Fill),
        rule(border)
    ])
    .width(Fill)
    .style(move |_| fill(background))
    .into()
}

fn toggle<'a>(
    d: Design,
    checked: bool,
    label: &str,
    press: Option<Message>,
    color: Color,
) -> Element<'a, Message> {
    let mut check = super::controls::checkbox(checked).size(CHECK_SIZE);
    if let Some(message) = press.clone() {
        check = check.on_toggle(move |_| message.clone());
    }
    super::controls::button(
        row![
            container(check).padding(CHECK_MARGIN),
            text(d.label(label))
                .size(TOGGLE_SIZE)
                .font(d.font())
                .line_height(text::LineHeight::Relative(BODY_LINE_HEIGHT))
                .color(color),
        ]
        .spacing(TOGGLE_GAP)
        .align_y(iced::Center),
    )
    .padding(0)
    .style(plain())
    .on_press_maybe(press)
    .into()
}

fn rows<'a>(
    app: &'a App,
    paint: Paint,
    file: usize,
    path: &'a str,
    diff: &'a Diff,
    selection: Option<Selection>,
) -> Element<'a, Message> {
    let reader = &app.ui.review;
    let commentable = !reader.busy && reader.detail["review"]["state"].as_str() != Some("finished");
    let mut anchored: HashMap<(u32, bool), Vec<&'a Value>> = HashMap::new();
    for thread in threads(&reader.detail, path) {
        if let Some(anchor) = thread_anchor(thread) {
            anchored.entry(anchor).or_default().push(thread);
        }
    }
    let highlights = reader.stack.highlights.get(path);
    let search = &app.ui.review_search;
    let mut children: Vec<Element<'a, Message>> = Vec::with_capacity(diff.rows.len());
    for (index, item) in diff.rows.iter().enumerate() {
        if item.kind == Kind::Hunk {
            children.push(hunk(paint, &item.text));
            continue;
        }
        let marks: Vec<_> = search
            .row_marks(path, index)
            .into_iter()
            .map(|(range, current)| (range, super::review_search::mark_color(current)))
            .collect();
        let drawn = line(
            paint,
            item,
            highlights
                .and_then(|lines| lines.get(index))
                .and_then(Option::as_ref),
            (file, index),
            selection.and_then(|selection| selection.row_bounds(file, index)),
            &marks,
            commentable.then(|| {
                Message::Ui(Action::ReviewStack(Edit::Click {
                    path: path.to_owned(),
                    row: index,
                }))
            }),
        );
        children.push(if search.current_on_row(path, index) {
            container(drawn)
                .id(super::review_search::HIT_ID)
                .width(Fill)
                .into()
        } else {
            drawn
        });
        let Some((number, left)) = row_anchor(item) else {
            continue;
        };
        if let Some(composer) = super::review_comments::composer_at(app, path, number, left) {
            children.push(container(composer).padding(THREAD_MARGIN).into());
        }
        for thread in anchored.remove(&(number, left)).into_iter().flatten() {
            children.push(
                container(super::review_comments::thread_card(app, thread))
                    .padding(THREAD_MARGIN)
                    .into(),
            );
        }
    }
    container(column(children).width(Fill))
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(paint.background.into()),
            text_color: Some(paint.foreground),
            ..Default::default()
        })
        .into()
}

fn hunk<'a>(paint: Paint, value: &'a str) -> Element<'a, Message> {
    container(column![
        rule(paint.line),
        container(
            text(value)
                .size(HUNK_SIZE)
                .font(design::MONO)
                .line_height(text::LineHeight::Relative(BODY_LINE_HEIGHT))
                .color(paint.hunk),
        )
        .padding(HUNK_PADDING)
        .width(Fill),
        rule(paint.line)
    ])
    .width(Fill)
    .style(move |_| fill(paint.row_hover))
    .into()
}

/// Styled runs tiling a row's code, filling any stretch the highlighter left
/// unstyled so paragraph offsets stay offsets into the row's text.
fn runs(paint: Paint, text: &str, spans: Option<&code_highlight::Line>) -> Vec<review_select::Run> {
    let plain = |range| review_select::Run {
        range,
        font: design::MONO,
        color: paint.foreground,
    };
    let mut runs = Vec::new();
    let mut at = 0;
    for span in spans.into_iter().flatten() {
        let range = span.range.clone();
        if range.start < at || text.get(range.clone()).is_none() || range.is_empty() {
            continue;
        }
        if range.start > at {
            runs.push(plain(at..range.start));
        }
        let style = span.style;
        runs.push(review_select::Run {
            range: range.clone(),
            font: iced::Font {
                style: if style.italic {
                    iced::font::Style::Italic
                } else {
                    iced::font::Style::Normal
                },
                weight: if style.bold {
                    iced::font::Weight::Semibold
                } else {
                    iced::font::Weight::Normal
                },
                ..design::MONO
            },
            color: style
                .role
                .map_or(paint.foreground, |role| paint.token(role)),
        });
        at = range.end;
    }
    if at < text.len() {
        runs.push(plain(at..text.len()));
    }
    runs
}

fn code_text<'a>(
    paint: Paint,
    item: &'a Row,
    spans: Option<&'a code_highlight::Line>,
    (file, row): (usize, usize),
    selected: Option<(usize, usize)>,
    marks: &[(std::ops::Range<usize>, Color)],
) -> Element<'a, Message> {
    let text = if item.text.is_empty() {
        " "
    } else {
        item.text.as_str()
    };
    review_select::code_line(
        text,
        &runs(paint, text, spans.filter(|_| !item.text.is_empty())),
        selected,
        marks,
        review_select::Look {
            size: FONT_SIZE,
            line_factor: LINE_FACTOR,
            font: design::MONO,
            color: paint.foreground,
            selection: paint.selection,
        },
        file,
        row,
    )
}

fn line<'a>(
    paint: Paint,
    item: &'a Row,
    spans: Option<&'a code_highlight::Line>,
    key: (usize, usize),
    selected: Option<(usize, usize)>,
    marks: &[(std::ops::Range<usize>, Color)],
    press: Option<Message>,
) -> Element<'a, Message> {
    let number = |value: Option<u32>| -> Element<'a, Message> {
        container(
            text(value.map(|number| number.to_string()).unwrap_or_default())
                .size(NUMBER_SIZE)
                .font(design::MONO)
                .line_height(text::LineHeight::Relative(LINE_FACTOR))
                .color(paint.gutter),
        )
        .width(NUMBER_WIDTH - RULE)
        .padding(Padding {
            right: NUMBER_PADDING,
            ..Padding::ZERO
        })
        .align_x(iced::alignment::Horizontal::Right)
        .into()
    };
    let (sign, sign_color, rest, hover) = match item.kind {
        Kind::Add => ("+", paint.add, paint.add_background, paint.add_hover),
        Kind::Delete => (
            "−",
            paint.delete,
            paint.delete_background,
            paint.delete_hover,
        ),
        _ => (" ", paint.gutter, paint.background, paint.row_hover),
    };
    let content = row![
        number(item.old),
        vertical_rule(paint.line),
        number(item.new),
        vertical_rule(paint.line),
        container(
            text(sign)
                .size(FONT_SIZE)
                .font(design::MONO)
                .line_height(text::LineHeight::Relative(LINE_FACTOR))
                .color(sign_color),
        )
        .width(SIGN_WIDTH)
        .align_x(iced::alignment::Horizontal::Center),
        container(code_text(paint, item, spans, key, selected, marks))
            .padding(Padding {
                right: CODE_PADDING,
                ..Padding::ZERO
            })
            .width(Fill),
    ];
    super::controls::button(content)
        .width(Fill)
        .padding(0)
        .style(move |_, status| button::Style {
            background: Some(
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    hover
                } else {
                    rest
                }
                .into(),
            ),
            ..Default::default()
        })
        .on_press_maybe(press)
        .into()
}

/// The rendered document a stacked file shows and the snapshot it was read
/// at, preferring the reader's own copy for the selected file.
pub(super) fn stack_document<'a>(
    app: &'a App,
    path: &str,
) -> Option<(&'a super::review_document::Document, Option<u64>)> {
    let reader = &app.ui.review;
    if reader.file == path && !reader.preview.busy {
        if let Some(document) = reader.preview.content.as_ref() {
            return Some((document, reader.preview.snapshot));
        }
    }
    let preview = &reader.stack.previews.get(path)?.preview;
    preview
        .content
        .as_ref()
        .map(|document| (document, preview.snapshot))
}

fn markdown_preview<'a>(app: &'a App, path: &'a str) -> Element<'a, Message> {
    let d = app.ui.design;
    let reader = &app.ui.review;
    let settings = super::review_preview::document_settings(d);
    let loaded = reader
        .stack
        .previews
        .get(path)
        .map(|loaded| &loaded.preview);
    let body: Element<'a, Message> = if let Some((document, snapshot)) = stack_document(app, path) {
        super::review_document_view::view_for(
            app,
            document,
            settings,
            super::review_document_view::Owner {
                path,
                snapshot,
                stacked: true,
            },
        )
    } else if let Some(error) = loaded
        .map(|preview| preview.error.as_str())
        .filter(|error| !error.is_empty())
    {
        txt(d, error, EMPTY_SIZE).color(d.color("red")).into()
    } else {
        txt(d, "Loading document…", EMPTY_SIZE)
            .color(d.color("muted"))
            .into()
    };
    container(body)
        .padding(PREVIEW_PADDING)
        .width(Fill)
        .max_width(PREVIEW_MAX_WIDTH)
        .style(move |_| container::Style {
            text_color: Some(d.color("text")),
            ..Default::default()
        })
        .into()
}

fn strays<'a>(app: &'a App, path: &'a str, diff: &'a Diff) -> Option<Element<'a, Message>> {
    let d = app.ui.design;
    let reader = &app.ui.review;
    let rendered: HashSet<(u32, bool)> = diff.rows.iter().filter_map(row_anchor).collect();
    let strays: Vec<&'a Value> = threads(&reader.detail, path)
        .filter(|thread| thread_anchor(thread).is_none_or(|anchor| !rendered.contains(&anchor)))
        .collect();
    if strays.is_empty() {
        return None;
    }
    let note = match (diff.deleted_file, strays.len()) {
        (true, 1) => "thread on deleted file".to_owned(),
        (true, count) => format!("{count} threads on deleted file"),
        (false, 1) => "a comment on code this view does not show".to_owned(),
        (false, count) => format!("{count} comments on code this view does not show"),
    };
    let mut body = column![txt(d, note, EMPTY_SIZE).color(d.color("muted"))].width(Fill);
    for thread in strays {
        body = body.push(
            container(super::review_comments::stray_thread_card(app, thread))
                .padding(STRAY_THREAD_MARGIN),
        );
    }
    Some(
        column![
            rule(d.color("line")),
            container(body).padding(STRAYS_PADDING).width(Fill)
        ]
        .width(Fill)
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sections_near_the_viewport_are_built() {
        let viewport = (5_000.0, 800.0);
        assert!(
            shown(4_000.0, None, viewport),
            "an unmeasured section is built"
        );
        assert!(
            shown(5_200.0, Some(300.0), viewport),
            "a visible section is built"
        );
        assert!(
            shown(4_000.0, Some(300.0), viewport),
            "one viewport above is built"
        );
        assert!(
            !shown(1_000.0, Some(300.0), viewport),
            "far above is a spacer"
        );
        assert!(
            !shown(8_000.0, Some(300.0), viewport),
            "far below is a spacer"
        );
        assert!(
            shown(1_000.0, Some(300.0), (0.0, 0.0)),
            "an unknown viewport assumes a tall one"
        );
    }
    use serde_json::json;

    #[test]
    fn a_thread_jump_into_a_spacer_scrolls_its_file_into_view_before_revealing() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(3);
        app.ui.route = Route::Review(3);
        app.ui.review.file = "far.rs".into();
        app.ui.review.detail = json!({"review": {"id": 3}, "files": ["near.rs", "far.rs"]});
        let key = |app: &App, path: &str| section_key(app, 3, path);
        let (near, far) = (key(&app, "near.rs"), key(&app, "far.rs"));
        SECTIONS.with_borrow_mut(|sections| {
            sections.heights.insert(near.clone(), 4_000.0);
            sections.heights.insert(far.clone(), 300.0);
            sections.frame = vec![(near.clone(), true), (far.clone(), false)];
        });
        app.ui.review_viewer.thread_jump = Some((3, "far.rs".into(), 9));
        let _ = app.poll_review_thread_jump();
        assert_eq!(
            app.ui.review_viewer.thread_jump,
            Some((3, "far.rs".into(), 9)),
            "the jump waits for the section to be built"
        );
        assert_eq!(app.ui.review.stack.viewport.0, 4_000.0);

        SECTIONS.with_borrow_mut(|sections| sections.frame = vec![(near, true), (far, true)]);
        let _ = app.poll_review_thread_jump();
        assert!(app.ui.review_viewer.thread_jump.is_none());
    }

    #[test]
    fn jumping_to_a_thread_unfolds_its_file_and_reclicking_a_file_scrolls_again() {
        use crate::ui::reviews::Edit as Review;
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(3);
        app.ui.route = Route::Review(3);
        app.ui.review.file = "a".into();
        app.ui.review.detail = json!({"review": {"id": 3}, "files": ["a", "gone"], "threads": [
            {"id": 5, "path": "gone", "current_line": 4, "state": "resolved"}
        ]});
        app.ui.review.stack.review = Some(3);
        app.ui.review.stack.folds.insert("gone".into(), true);
        app.review_edit(Review::JumpThread(5));
        assert_eq!(app.ui.review.stack.folds.get("gone"), Some(&false));

        app.ui.review.stack.scrolled = Some("a".into());
        app.review_edit(Review::File("a".into()));
        assert!(app.ui.review.stack.scrolled.is_none());
    }

    #[test]
    fn a_whole_review_diff_splits_into_one_parsed_diff_per_file() {
        let files = split(concat!(
            "diff --git a/README.md b/README.md\n",
            "--- a/README.md\n",
            "+++ b/README.md\n",
            "@@ -1,2 +1,2 @@\n",
            " # Config\n",
            "-old\n",
            "+new\n",
            "diff --git a/a b/c.rs b/a b/c.rs\n",
            "deleted file mode 100644\n",
            "--- a/a b/c.rs\n",
            "+++ /dev/null\n",
            "@@ -1,2 +0,0 @@\n",
            "-one\n",
            "-two\n",
        ));
        assert_eq!(files.len(), 2);
        let readme = &files["README.md"];
        assert_eq!((readme.added, readme.removed), (1, 1));
        assert!(!readme.deleted_file);
        assert_eq!(readme.rows.len(), 4);
        let deleted = &files["a b/c.rs"];
        assert!(deleted.deleted_file);
        assert_eq!((deleted.added, deleted.removed), (0, 2));
        assert_eq!(deleted.rows[1].old, Some(1));
    }

    #[test]
    fn a_stale_stack_response_is_ignored_and_the_current_one_is_kept() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(3);
        app.ui.review.detail = json!({"review": {"id": 3}, "files": ["a"], "viewer": {}});
        app.load_review_stack();
        let stale = app.ui.review.stack.generation;
        app.load_review_stack();
        let current = app.ui.review.stack.generation;
        app.review_stack_result(
            3,
            stale,
            &json!({"text": "diff --git a/a b/a\n@@ -1 +1 @@\n-x\n+stale\n"}),
        );
        assert!(app.ui.review.stack.files.is_empty());
        assert!(app.ui.review.stack.busy);
        app.review_stack_result(
            3,
            current,
            &json!({"text": "diff --git a/a b/a\n@@ -1 +1 @@\n-x\n+y\n", "snapshot": "9"}),
        );
        assert!(!app.ui.review.stack.busy);
        assert_eq!(app.ui.review.stack.files["a"].rows[2].text, "y");
        assert_eq!(app.ui.review.stack.snapshot, Some(9));
    }

    #[test]
    fn a_deleted_file_starts_folded_only_when_its_threads_are_settled_and_toggles() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(3);
        app.ui.review.detail = json!({
            "files": ["gone.rs", "kept.rs"],
            "threads": [
                {"id": 1, "path": "gone.rs", "state": "resolved"},
                {"id": 2, "path": "kept.rs", "state": "sent"}
            ]
        });
        app.ui.review.stack.files = split(concat!(
            "diff --git a/gone.rs b/gone.rs\ndeleted file mode 100644\n@@ -1 +0,0 @@\n-x\n",
            "diff --git a/kept.rs b/kept.rs\ndeleted file mode 100644\n@@ -1 +0,0 @@\n-y\n",
        ));
        let is_folded = |app: &App, path: &str| {
            let reader = &app.ui.review;
            folded(
                &reader.stack,
                &reader.detail,
                path,
                &reader.stack.files[path],
            )
        };
        assert!(is_folded(&app, "gone.rs"));
        assert!(!is_folded(&app, "kept.rs"));
        let _ = app.review_stack_edit(Edit::Fold("gone.rs".into()));
        assert!(!is_folded(&app, "gone.rs"));
        let _ = app.review_stack_edit(Edit::Fold("kept.rs".into()));
        assert!(is_folded(&app, "kept.rs"));
    }

    #[test]
    fn clicking_a_stacked_line_anchors_a_comment_to_that_file_and_side() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(3);
        app.ui.review.file = "a".into();
        app.ui.review.detail = json!({"review": {"id": 3, "state": "open"}, "files": ["a", "b"]});
        app.ui.review.stack.files = split(concat!(
            "diff --git a/a b/a\n@@ -1 +1 @@\n-x\n+y\n",
            "diff --git a/b b/b\n@@ -4 +4 @@\n-old\n+new\n",
        ));
        app.ui.review.stack.snapshot = Some(7);
        app.review_comment_edit(super::super::review_comments::Edit::BeginAt {
            path: "b".into(),
            row: 1,
        });
        assert!(app.review_composer_open(3));
        assert!(super::super::review_comments::composer_at(&app, "b", 4, true).is_some());
        assert!(super::super::review_comments::composer_at(&app, "b", 4, false).is_none());
        assert!(super::super::review_comments::composer_at(&app, "a", 1, true).is_none());
    }

    fn mark(file: usize, row: usize, offset: usize) -> Mark {
        Mark { file, row, offset }
    }

    #[test]
    fn a_click_comments_but_a_drag_or_a_click_that_clears_a_selection_does_not() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(3);
        app.ui.review.file = "a".into();
        app.ui.review.detail = json!({"review": {"id": 3, "state": "open"}, "files": ["a", "b"]});
        app.ui.review.stack.files = split(concat!(
            "diff --git a/a b/a\n@@ -1 +1 @@\n-x\n+y\n",
            "diff --git a/b b/b\n@@ -4 +4 @@\n-old\n+new\n",
        ));
        app.ui.review.stack.snapshot = Some(7);
        let _ = app.review_stack_edit(Edit::Press(Some(mark(1, 1, 0))));
        let _ = app.review_stack_edit(Edit::Extend(mark(1, 2, 1)));
        let _ = app.review_stack_edit(Edit::Click {
            path: "b".into(),
            row: 1,
        });
        assert!(!app.review_composer_open(3));
        assert!(app.ui.review.stack.selection.is_some());
        let _ = app.review_stack_edit(Edit::Press(Some(mark(1, 1, 2))));
        let _ = app.review_stack_edit(Edit::Click {
            path: "b".into(),
            row: 1,
        });
        assert!(!app.review_composer_open(3));
        assert!(app.ui.review.stack.selection.is_none());
        let _ = app.review_stack_edit(Edit::Press(Some(mark(1, 1, 2))));
        let _ = app.review_stack_edit(Edit::Click {
            path: "b".into(),
            row: 1,
        });
        assert!(app.review_composer_open(3));
        assert!(app.ui.review.stack.selection.is_none());
    }

    #[test]
    fn a_press_beside_the_code_while_text_is_selected_still_only_clears_it() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(3);
        app.ui.review.file = "a".into();
        app.ui.review.detail = json!({"review": {"id": 3, "state": "open"}, "files": ["a"]});
        app.ui.review.stack.files = split("diff --git a/a b/a\n@@ -1 +1 @@\n-x\n+y\n");
        app.ui.review.stack.snapshot = Some(7);
        let _ = app.review_stack_edit(Edit::Press(Some(mark(0, 1, 0))));
        let _ = app.review_stack_edit(Edit::Extend(mark(0, 2, 1)));
        let _ = app.review_stack_edit(Edit::Press(None));
        assert!(app.ui.review.stack.selection.is_none());
        let _ = app.review_stack_edit(Edit::Click {
            path: "a".into(),
            row: 1,
        });
        assert!(!app.review_composer_open(3));
        let _ = app.review_stack_edit(Edit::Press(None));
        let _ = app.review_stack_edit(Edit::Click {
            path: "a".into(),
            row: 1,
        });
        assert!(app.review_composer_open(3));
    }

    #[test]
    fn copying_a_selection_reads_only_the_rows_the_stack_shows() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(3);
        app.ui.review.detail = json!({
            "review": {"id": 3, "state": "open"},
            "files": ["a", "b", "c"],
            "viewer": {"viewed_files": ["b"]},
        });
        app.ui.review.stack.files = split(concat!(
            "diff --git a/a b/a\n@@ -1 +1 @@\n-x\n+y\n",
            "diff --git a/b b/b\n@@ -1 +1 @@\n-hidden\n+hidden\n",
            "diff --git a/c b/c\n@@ -4 +4 @@\n-old\n+new\n",
        ));
        let _ = app.review_stack_edit(Edit::Press(Some(mark(2, 2, 2))));
        let _ = app.review_stack_edit(Edit::Extend(mark(0, 1, 0)));
        assert_eq!(selected_text(&app), "x\ny\nold\nne");
        let _ = app.review_stack_edit(Edit::Unselect);
        assert_eq!(selected_text(&app), "");
    }

    fn stacked_preview(source: &str, snapshot: Option<u64>) -> Loaded {
        Loaded {
            generation: 0,
            preview: super::super::review_preview::Preview {
                content: Some(super::super::review_document::Document::parse(source)),
                snapshot,
                ..Default::default()
            },
        }
    }

    #[test]
    fn clicking_a_block_in_an_unselected_stacked_preview_anchors_to_that_file() {
        use super::super::review_comments::{block_composer, Edit as Comment};
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(3);
        app.ui.review.file = "a.md".into();
        app.ui.review.detail = json!({
            "review": {"id": 3, "state": "open", "mode": "file"},
            "files": ["a.md", "b.md"],
        });
        app.ui.review.stack.previews.insert(
            "b.md".into(),
            stacked_preview("# Title\n\nBody text.\n", Some(9)),
        );
        app.review_comment_edit(Comment::PreviewAt {
            path: "b.md".into(),
            line: 3,
        });
        assert!(app.review_composer_open(3));
        assert_eq!(app.review_composer_line_for("b.md"), Some(3));
        assert_eq!(app.review_composer_line(), None);
        assert!(block_composer(&app, "b.md").is_some());
        assert!(block_composer(&app, "a.md").is_none());
    }

    #[test]
    fn a_stacked_preview_without_a_snapshot_or_on_a_viewed_file_takes_no_comment() {
        use super::super::review_comments::Edit as Comment;
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(3);
        app.ui.review.detail = json!({
            "review": {"id": 3, "state": "open", "mode": "file"},
            "files": ["b.md", "c.md"],
            "viewer": {"viewed_files": ["c.md"]},
        });
        app.ui
            .review
            .stack
            .previews
            .insert("b.md".into(), stacked_preview("Body.\n", None));
        app.ui
            .review
            .stack
            .previews
            .insert("c.md".into(), stacked_preview("Body.\n", Some(9)));
        app.review_comment_edit(Comment::PreviewAt {
            path: "b.md".into(),
            line: 1,
        });
        app.review_comment_edit(Comment::PreviewAt {
            path: "c.md".into(),
            line: 1,
        });
        assert!(!app.review_composer_open(3));
    }

    #[test]
    fn the_selected_file_prefers_the_readers_own_preview_document() {
        let (mut app, _) = App::boot();
        app.ui.review.file = "a.md".into();
        app.ui.review.preview.content =
            Some(super::super::review_document::Document::parse("Own.\n"));
        app.ui.review.preview.snapshot = Some(5);
        app.ui
            .review
            .stack
            .previews
            .insert("a.md".into(), stacked_preview("Stacked.\n", Some(6)));
        assert_eq!(
            stack_document(&app, "a.md").map(|(_, at)| at),
            Some(Some(5))
        );
        app.ui.review.preview.busy = true;
        assert_eq!(
            stack_document(&app, "a.md").map(|(_, at)| at),
            Some(Some(6))
        );
        assert!(stack_document(&app, "missing.md").is_none());
    }
}
