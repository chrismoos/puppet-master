//! Find in a review: every file's code rows and comment threads, in the order
//! the stack draws them.

use super::code_highlight::regex::Regex;
use super::review_diff::{Diff, Kind};
use super::state::Action;
use crate::{App, Message};
use iced::{
    widget::{button, container, row, space, text},
    Border, Color, Element, Fill, Task,
};
use serde_json::Value;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;

pub const INPUT_ID: &str = "review-search-input";
/// The id of whatever holds the current match, which a jump scrolls into view.
pub const HIT_ID: &str = "review-search-hit";
/// Matches past this many are not collected, so a one-letter query in a huge
/// review stays responsive.
pub const MATCH_LIMIT: usize = 10_000;
/// Selected text longer than this is not taken as the query when search opens.
const PREFILL_LIMIT: usize = 200;
/// Characters a literal query escapes before it becomes a pattern.
const PATTERN_SPECIALS: &str = "\\^$.|?*+()[]{}/-";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    Row(usize),
    Message { thread: u64, message: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub path: String,
    pub place: Place,
    pub range: Range<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    Case,
    Word,
    Regex,
}

#[derive(Debug, Clone)]
pub enum Edit {
    Open,
    Close,
    Query(String),
    Toggle(Toggle),
    /// Return in the field, which goes back when Shift is held.
    Submit,
    Step {
        backward: bool,
    },
    /// A rail count: the file's next match after the current one.
    NextIn(String),
}

#[derive(Default)]
pub struct Search {
    pub open: bool,
    pub query: String,
    pub case: bool,
    pub word: bool,
    pub regex: bool,
    pub hits: Vec<Hit>,
    pub current: Option<usize>,
    /// Why the query is not a usable pattern.
    pub error: Option<String>,
    pub capped: bool,
    pub shift: bool,
    key: Option<u64>,
    rows: HashMap<(String, usize), Vec<usize>>,
    messages: HashMap<(u64, usize), Vec<usize>>,
    files: HashMap<String, usize>,
    pub(super) jump: Option<(u64, String, Place)>,
}

impl Search {
    pub fn active(&self) -> bool {
        self.open && !self.query.is_empty()
    }

    /// Byte ranges matched in one row, each flagged when it is the current match.
    pub fn row_marks(&self, path: &str, row: usize) -> Vec<(Range<usize>, bool)> {
        if !self.active() {
            return Vec::new();
        }
        self.marks(self.rows.get(&(path.to_owned(), row)))
    }

    pub fn message_marks(&self, thread: u64, message: usize) -> Vec<(Range<usize>, bool)> {
        if !self.active() {
            return Vec::new();
        }
        self.marks(self.messages.get(&(thread, message)))
    }

    fn marks(&self, indexes: Option<&Vec<usize>>) -> Vec<(Range<usize>, bool)> {
        indexes
            .into_iter()
            .flatten()
            .map(|&index| (self.hits[index].range.clone(), self.current == Some(index)))
            .collect()
    }

    pub fn file_count(&self, path: &str) -> usize {
        if !self.active() {
            return 0;
        }
        self.files.get(path).copied().unwrap_or_default()
    }

    pub fn matched_files(&self) -> usize {
        if !self.active() {
            return 0;
        }
        self.files.len()
    }

    pub fn current_hit(&self) -> Option<&Hit> {
        self.current.and_then(|index| self.hits.get(index))
    }

    /// Whether the current match is on this row, which then carries [`HIT_ID`].
    pub fn current_on_row(&self, path: &str, row: usize) -> bool {
        self.active()
            && self
                .current_hit()
                .is_some_and(|hit| hit.path == path && hit.place == Place::Row(row))
    }

    fn set_hits(&mut self, hits: Vec<Hit>, capped: bool) {
        self.rows.clear();
        self.messages.clear();
        self.files.clear();
        for (index, hit) in hits.iter().enumerate() {
            match hit.place {
                Place::Row(row) => self
                    .rows
                    .entry((hit.path.clone(), row))
                    .or_default()
                    .push(index),
                Place::Message { thread, message } => {
                    self.messages
                        .entry((thread, message))
                        .or_default()
                        .push(index);
                }
            }
            *self.files.entry(hit.path.clone()).or_default() += 1;
        }
        self.hits = hits;
        self.capped = capped;
    }

    fn step(&mut self, backward: bool) -> Option<usize> {
        let count = self.hits.len();
        if count == 0 {
            return None;
        }
        let next = match (self.current, backward) {
            (None, false) => 0,
            (None, true) => count - 1,
            (Some(current), false) => (current + 1) % count,
            (Some(current), true) => (current + count - 1) % count,
        };
        self.current = Some(next);
        Some(next)
    }

    /// The file's first match after the current one, or its first match.
    fn next_in(&self, path: &str) -> Option<usize> {
        let mut in_file = self
            .hits
            .iter()
            .enumerate()
            .filter(|(_, hit)| hit.path == path)
            .map(|(index, _)| index);
        let first = in_file.clone().next()?;
        match self.current {
            Some(current) if self.hits[current].path == path => {
                Some(in_file.find(|&index| index > current).unwrap_or(first))
            }
            _ => Some(first),
        }
    }
}

/// The pattern a query and its toggles stand for.
pub fn pattern(query: &str, case: bool, word: bool, regex: bool) -> Result<Regex, String> {
    let mut source = if regex {
        query.to_owned()
    } else {
        query
            .chars()
            .flat_map(|c| {
                let escape = PATTERN_SPECIALS.contains(c).then_some('\\');
                escape.into_iter().chain(std::iter::once(c))
            })
            .collect()
    };
    if word {
        source = format!("\\b(?:{source})\\b");
    }
    Regex::new(&source, !case, true)
}

/// Appends every non-empty match of `pattern` in `text`, stopping at the limit.
fn find_all(pattern: &Regex, text: &str, mut push: impl FnMut(Range<usize>) -> bool) {
    let mut from = 0;
    while from <= text.len() {
        let Ok(Some(captures)) = pattern.find(text, from) else {
            return;
        };
        let Some((start, end)) = captures.first().copied().flatten() else {
            return;
        };
        if end == start {
            from = text[start..]
                .chars()
                .next()
                .map_or(text.len() + 1, |c| start + c.len_utf8());
            continue;
        }
        if !push(start..end) {
            return;
        }
        from = end;
    }
}

/// Collects the matches in one piece of text at a place in a file.
type AddText<'a> = dyn FnMut(&mut Vec<Hit>, &str, Place, &str) + 'a;

/// Every match in the order the stack draws it: a file's rows, each followed
/// by the threads anchored there, then its threads on lines the diff does not
/// show. Files whose rows are hidden contribute only their threads.
pub fn collect(
    detail: &Value,
    files: &HashMap<String, Diff>,
    pattern: &Regex,
    searched: impl Fn(&str) -> bool,
    rows_shown: impl Fn(&str) -> bool,
) -> (Vec<Hit>, bool) {
    let mut hits = Vec::new();
    let mut capped = false;
    let mut add = |hits: &mut Vec<Hit>, path: &str, place: Place, text: &str| {
        find_all(pattern, text, |range| {
            if hits.len() >= MATCH_LIMIT {
                capped = true;
                return false;
            }
            hits.push(Hit {
                path: path.to_owned(),
                place,
                range,
            });
            true
        });
    };
    let thread_hits = |hits: &mut Vec<Hit>, add: &mut AddText, path: &str, thread: &Value| {
        let id = thread["id"].as_u64().unwrap_or_default();
        for (message, value) in thread["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            add(
                hits,
                path,
                Place::Message {
                    thread: id,
                    message,
                },
                value["body"].as_str().unwrap_or_default(),
            );
        }
    };
    for path in super::review_stack::paths(detail) {
        if !searched(path) {
            continue;
        }
        let threads: Vec<&Value> = super::review_stack::threads(detail, path).collect();
        let diff = files
            .get(path)
            .filter(|diff| !diff.binary && rows_shown(path));
        let Some(diff) = diff else {
            for thread in threads {
                thread_hits(&mut hits, &mut add, path, thread);
            }
            continue;
        };
        let mut anchored: HashMap<(u32, bool), Vec<&Value>> = HashMap::new();
        for &thread in &threads {
            if let Some(anchor) = super::review_stack::thread_anchor(thread) {
                anchored.entry(anchor).or_default().push(thread);
            }
        }
        let rendered: std::collections::HashSet<(u32, bool)> = diff
            .rows
            .iter()
            .filter_map(super::review_stack::row_anchor)
            .collect();
        for (index, row) in diff.rows.iter().enumerate() {
            if row.kind == Kind::Hunk {
                continue;
            }
            add(&mut hits, path, Place::Row(index), &row.text);
            if let Some(anchor) = super::review_stack::row_anchor(row) {
                for thread in anchored.remove(&anchor).into_iter().flatten() {
                    thread_hits(&mut hits, &mut add, path, thread);
                }
            }
        }
        for thread in threads.into_iter().filter(|thread| {
            super::review_stack::thread_anchor(thread)
                .is_none_or(|anchor| !rendered.contains(&anchor))
        }) {
            thread_hits(&mut hits, &mut add, path, thread);
        }
    }
    (hits, capped)
}

impl App {
    /// What the current matches were computed from, so they are recomputed
    /// only when the query, the diff or the threads change.
    fn review_search_key(&self) -> u64 {
        let reader = &self.ui.review;
        let search = &self.ui.review_search;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (
            reader.id,
            reader.stack.review,
            reader.stack.generation,
            reader.stack.files.len(),
            &search.query,
            search.case,
            search.word,
            search.regex,
        )
            .hash(&mut hasher);
        for thread in reader.detail["threads"].as_array().into_iter().flatten() {
            thread["id"].as_u64().hash(&mut hasher);
            thread["current_line"].as_u64().hash(&mut hasher);
            for message in thread["messages"].as_array().into_iter().flatten() {
                message["body"].as_str().hash(&mut hasher);
            }
        }
        for path in super::review_stack::paths(&reader.detail) {
            (
                path,
                super::review_viewer::viewed(&reader.detail, path),
                super::review_stack::rows_hidden_by_preview(self, path),
            )
                .hash(&mut hasher);
        }
        hasher.finish()
    }

    /// Recomputes the matches when what they depend on changed, and keeps the
    /// current match on the same text when it survives.
    pub fn refresh_review_search(&mut self) -> bool {
        if !self.ui.review_search.open || self.ui.review.id.is_none() {
            return false;
        }
        let key = self.review_search_key();
        if self.ui.review_search.key == Some(key) {
            return false;
        }
        self.ui.review_search.key = Some(key);
        let previous = self.ui.review_search.current_hit().cloned();
        let search = &self.ui.review_search;
        let (hits, capped, error) = if search.query.is_empty() {
            (Vec::new(), false, None)
        } else {
            match pattern(&search.query, search.case, search.word, search.regex) {
                Ok(pattern) => {
                    let reader = &self.ui.review;
                    let (hits, capped) = collect(
                        &reader.detail,
                        &reader.stack.files,
                        &pattern,
                        |path| !super::review_viewer::viewed(&reader.detail, path),
                        |path| !super::review_stack::rows_hidden_by_preview(self, path),
                    );
                    (hits, capped, None)
                }
                Err(error) => (Vec::new(), false, Some(error)),
            }
        };
        let search = &mut self.ui.review_search;
        search.error = error;
        search.set_hits(hits, capped);
        search.current = previous.and_then(|previous| {
            search
                .hits
                .iter()
                .position(|hit| *hit == previous)
                .or_else(|| {
                    search
                        .hits
                        .iter()
                        .position(|hit| hit.path == previous.path && hit.place == previous.place)
                })
        });
        true
    }

    pub fn review_search_edit(&mut self, edit: Edit) -> Task<Message> {
        let Some(review) = self.ui.review.id else {
            return Task::none();
        };
        match edit {
            Edit::Open => {
                let selected = super::review_stack::selected_text(self);
                let search = &mut self.ui.review_search;
                if !selected.is_empty()
                    && !selected.contains('\n')
                    && selected.len() <= PREFILL_LIMIT
                {
                    search.query = selected;
                }
                search.open = true;
                search.key = None;
                let task = self.search_from_start(review);
                Task::batch([
                    task,
                    super::controls::focus(INPUT_ID.into(), false)
                        .chain(iced::widget::operation::select_all(INPUT_ID)),
                ])
            }
            Edit::Close => {
                self.ui.review_search = Search {
                    query: std::mem::take(&mut self.ui.review_search.query),
                    case: self.ui.review_search.case,
                    word: self.ui.review_search.word,
                    regex: self.ui.review_search.regex,
                    ..Default::default()
                };
                super::controls::release_focus()
            }
            Edit::Query(query) => {
                self.ui.review_search.query = query;
                self.search_from_start(review)
            }
            Edit::Toggle(toggle) => {
                let search = &mut self.ui.review_search;
                let flag = match toggle {
                    Toggle::Case => &mut search.case,
                    Toggle::Word => &mut search.word,
                    Toggle::Regex => &mut search.regex,
                };
                *flag = !*flag;
                self.search_from_start(review)
            }
            Edit::Submit => {
                let backward = self.ui.review_search.shift;
                self.step_review_search(review, backward)
            }
            Edit::Step { backward } => self.step_review_search(review, backward),
            Edit::NextIn(path) => {
                if !self.ui.review_search.open {
                    return Task::none();
                }
                self.refresh_review_search();
                let Some(index) = self.ui.review_search.next_in(&path) else {
                    return Task::none();
                };
                self.ui.review_search.current = Some(index);
                self.jump_to_review_hit(review);
                Task::none()
            }
        }
    }

    /// Recomputes for a changed query and lands on the first match at or after
    /// the selected file, as typing in a find bar does.
    fn search_from_start(&mut self, review: u64) -> Task<Message> {
        self.ui.review_search.current = None;
        self.ui.review_search.key = None;
        self.refresh_review_search();
        let file = self.ui.review.file.clone();
        let order: Vec<&str> = super::review_stack::paths(&self.ui.review.detail).collect();
        let at = order
            .iter()
            .position(|path| *path == file)
            .unwrap_or_default();
        let search = &mut self.ui.review_search;
        search.current = search
            .hits
            .iter()
            .position(|hit| {
                order
                    .iter()
                    .position(|path| *path == hit.path)
                    .unwrap_or_default()
                    >= at
            })
            .or(if search.hits.is_empty() {
                None
            } else {
                Some(0)
            });
        if search.current.is_some() {
            self.jump_to_review_hit(review);
        }
        Task::none()
    }

    fn step_review_search(&mut self, review: u64, backward: bool) -> Task<Message> {
        if !self.ui.review_search.open {
            return Task::none();
        }
        self.refresh_review_search();
        if self.ui.review_search.step(backward).is_some() {
            self.jump_to_review_hit(review);
        }
        Task::none()
    }

    /// Opens what hides the current match, selects its file and arms a scroll
    /// to it for the next poll.
    fn jump_to_review_hit(&mut self, review: u64) {
        let Some(hit) = self.ui.review_search.current_hit().cloned() else {
            return;
        };
        self.ui.review.stack.unfold(&hit.path);
        if let Place::Message { thread, .. } = hit.place {
            self.expand_resolved_thread(review, thread);
        }
        if self.ui.review.file != hit.path {
            self.review_edit(super::reviews::Edit::File(hit.path.clone()));
        }
        self.ui.review_search.jump = Some((review, hit.path, hit.place));
    }

    pub fn poll_review_search_jump(&mut self) -> Task<Message> {
        let Some((review, path, place)) = self.ui.review_search.jump.clone() else {
            return Task::none();
        };
        if self.ui.route != super::state::Route::Review(review) {
            self.ui.review_search.jump = None;
            return Task::none();
        }
        if self.ui.review.busy
            || self.ui.review.stack.busy
            || self.ui.review_viewer.pending_open.is_some()
            || self.review_viewer_busy(review)
        {
            return Task::none();
        }
        if let Some(top) = super::review_stack::unbuilt_section_top(review, &path) {
            self.ui.review.stack.viewport.0 = top;
            return super::scroll_reveal::snap(
                super::review_stack::SCROLL_ID,
                super::review_stack::file_id(&path),
            );
        }
        self.ui.review_search.jump = None;
        let target = match place {
            Place::Row(_) => iced::advanced::widget::Id::from(HIT_ID),
            Place::Message { thread, .. } => super::review_comments::thread_card_id(thread),
        };
        Task::batch([
            super::scroll_reveal::center_below(
                super::review_stack::SCROLL_ID,
                target.clone(),
                super::review_stack::search_inset(),
            ),
            super::scroll_reveal::reveal(super::review_document_view::SCROLL_ID, target),
        ])
    }
}

/// ⌘F opens the bar, and while it is open Esc closes it and ⌘G or ⇧⌘G step
/// through the matches.
pub fn shortcut(event: &iced::keyboard::Event, open: bool) -> Option<Edit> {
    use iced::keyboard::{key::Named, Event, Key};
    let Event::KeyPressed { key, modifiers, .. } = event else {
        return None;
    };
    let command = modifiers.logo() || modifiers.control();
    match key {
        Key::Character(value) if command && value.eq_ignore_ascii_case("f") => Some(Edit::Open),
        Key::Character(value) if command && open && value.eq_ignore_ascii_case("g") => {
            Some(Edit::Step {
                backward: modifiers.shift(),
            })
        }
        Key::Named(Named::Escape) if open => Some(Edit::Close),
        Key::Named(Named::F3) if open => Some(Edit::Step {
            backward: modifiers.shift(),
        }),
        _ => None,
    }
}

pub fn action(edit: Edit) -> Message {
    Message::Ui(Action::ReviewSearch(edit))
}

/// Every match is washed in yellow and the current one in orange, over both
/// the code surface and a comment card.
const MATCH_COLOR: Color = Color {
    r: 1.0,
    g: 0.84,
    b: 0.0,
    a: 0.32,
};
const CURRENT_COLOR: Color = Color {
    r: 1.0,
    g: 0.59,
    b: 0.0,
    a: 0.62,
};

pub fn mark_color(current: bool) -> Color {
    if current {
        CURRENT_COLOR
    } else {
        MATCH_COLOR
    }
}

const BAR_WIDTH: f32 = 420.0;
const BAR_PADDING: [f32; 2] = [5.0, 6.0];
const BAR_GAP: f32 = 6.0;
const BAR_RADIUS: f32 = 6.0;
const FIELD_SIZE: f32 = 12.5;
const FIELD_PADDING: [f32; 2] = [3.0, 6.0];
const TOGGLE_SIZE: f32 = 11.0;
const TOGGLE_PADDING: [f32; 2] = [1.0, 5.0];
const TOGGLE_RADIUS: f32 = 3.0;
const STATUS_SIZE: f32 = 11.5;
const ICON_SIZE: f32 = 13.0;
const ICON_BUTTON: f32 = 24.0;
const SEPARATOR_HEIGHT: f32 = 18.0;
/// How far the bar sits from the stack's top and right edges.
pub const BAR_INSET: [f32; 2] = [40.0, 18.0];

/// `n` with a comma between each group of three digits.
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The counter's text and whether it reports a problem.
fn status(search: &Search) -> (String, bool) {
    if search.error.is_some() {
        return ("Invalid pattern".into(), true);
    }
    if search.query.is_empty() {
        return (String::new(), false);
    }
    if search.hits.is_empty() {
        return ("No results".into(), true);
    }
    let total = format!(
        "{}{}",
        thousands(search.hits.len()),
        if search.capped { "+" } else { "" }
    );
    match search.current {
        Some(current) => (format!("{} of {total}", thousands(current + 1)), false),
        None => (format!("{total} matches"), false),
    }
}

/// The find bar that floats over the top right of the review's diff.
pub fn bar(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let search = &app.ui.review_search;
    let muted = d.color("muted");
    let field = super::controls::input("Find in review", &search.query)
        .id(INPUT_ID)
        .font(d.font())
        .size(FIELD_SIZE)
        .padding(FIELD_PADDING)
        .width(Fill)
        .style(super::design::input)
        .on_input(|query| action(Edit::Query(query)))
        .on_submit(action(Edit::Submit));
    let tooltip =
        |content: Element<'static, Message>, hint: &'static str| -> Element<'static, Message> {
            iced::widget::tooltip(
                content,
                container(
                    text(hint)
                        .size(STATUS_SIZE)
                        .font(d.font())
                        .color(d.color("text")),
                )
                .padding([3.0, 7.0])
                .style(move |_| container::Style {
                    background: Some(d.color("panel").into()),
                    border: Border {
                        color: d.color("line"),
                        width: 1.0,
                        radius: TOGGLE_RADIUS.into(),
                    },
                    ..Default::default()
                }),
                iced::widget::tooltip::Position::Bottom,
            )
            .into()
        };
    let toggle = |label: &'static str, on: bool, which: Toggle, hint: &'static str| {
        let amber = d.color("amber");
        let button =
            super::controls::button(text(label).size(TOGGLE_SIZE).font(d.font()).color(if on {
                amber
            } else {
                muted
            }))
            .padding(TOGGLE_PADDING)
            .style(move |_, status| button::Style {
                background: if on {
                    Some(amber.scale_alpha(0.16).into())
                } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    Some(d.color("panel-2").into())
                } else {
                    None
                },
                border: Border {
                    color: if on { amber } else { Color::TRANSPARENT },
                    width: 1.0,
                    radius: TOGGLE_RADIUS.into(),
                },
                ..Default::default()
            })
            .on_press(action(Edit::Toggle(which)));
        tooltip(button.into(), hint)
    };
    let icon_button = |icon: super::icons::Icon,
                       flip: bool,
                       message: Option<Message>,
                       hint: &'static str| {
        let mut glyph = icon.svg(ICON_SIZE, muted);
        if flip {
            glyph = glyph.rotation(iced::Radians(std::f32::consts::PI));
        }
        tooltip(
            super::controls::button(container(glyph).center(Fill))
                .width(ICON_BUTTON)
                .height(ICON_BUTTON)
                .padding(0)
                .style(move |_, status| button::Style {
                    background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                        .then(|| d.color("panel-2").into()),
                    border: Border {
                        radius: TOGGLE_RADIUS.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                })
                .on_press_maybe(message)
                .into(),
            hint,
        )
    };
    let (label, problem) = status(search);
    let stepping = !search.hits.is_empty();
    let content = row![
        super::icons::Icon::Search.svg(ICON_SIZE, muted),
        Element::from(field),
        toggle("Aa", search.case, Toggle::Case, "Match case"),
        toggle("ab", search.word, Toggle::Word, "Whole word"),
        toggle(".*", search.regex, Toggle::Regex, "Regular expression"),
        text(label)
            .size(STATUS_SIZE)
            .font(d.font())
            .color(if problem { d.color("red") } else { muted })
            .wrapping(iced::widget::text::Wrapping::None),
        container(space::vertical())
            .width(1)
            .height(SEPARATOR_HEIGHT)
            .style(move |_| d.surface("line")),
        icon_button(
            super::icons::Icon::ChevronDown,
            true,
            stepping.then(|| action(Edit::Step { backward: true })),
            "Previous match (⇧↩)",
        ),
        icon_button(
            super::icons::Icon::ChevronDown,
            false,
            stepping.then(|| action(Edit::Step { backward: false })),
            "Next match (↩)",
        ),
        icon_button(
            super::icons::Icon::Close,
            false,
            Some(action(Edit::Close)),
            "Close (Esc)",
        ),
    ]
    .spacing(BAR_GAP)
    .align_y(iced::Center);
    let bar = container(content)
        .padding(BAR_PADDING)
        .width(BAR_WIDTH)
        .style(move |_| container::Style {
            background: Some(d.color("panel").into()),
            text_color: Some(d.color("text")),
            border: Border {
                color: d.color("line"),
                width: 1.0,
                radius: BAR_RADIUS.into(),
            },
            shadow: d.shadow("shadow-md"),
            ..Default::default()
        });
    Element::new(Shortcuts { inner: bar.into() })
}

/// Handles the bar's shortcuts before its field, which would otherwise take
/// ⌘G or Ctrl+G as typing.
struct Shortcuts<'a> {
    inner: Element<'a, Message>,
}

impl iced::advanced::Widget<Message, iced::Theme, iced::Renderer> for Shortcuts<'_> {
    fn children(&self) -> Vec<iced::advanced::widget::Tree> {
        vec![iced::advanced::widget::Tree::new(&self.inner)]
    }
    fn diff(&self, tree: &mut iced::advanced::widget::Tree) {
        tree.diff_children(std::slice::from_ref(&self.inner));
    }
    fn size(&self) -> iced::Size<iced::Length> {
        self.inner.as_widget().size()
    }
    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) -> iced::advanced::layout::Node {
        self.inner
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.inner
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }
    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout<'_>,
        cursor: iced::advanced::mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &iced::Rectangle,
    ) {
        if let iced::Event::Keyboard(keyboard) = event {
            if let Some(edit) = shortcut(keyboard, true) {
                shell.publish(action(edit));
                shell.capture_event();
                return;
            }
        }
        self.inner.as_widget_mut().update(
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
    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout<'_>,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        self.inner.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }
    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout<'_>,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        self.inner.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &iced::Rectangle,
        translation: iced::Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.inner.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn diff(lines: &[&str]) -> Diff {
        let mut body = String::from("diff --git a/f b/f\n--- a/f\n+++ b/f\n");
        body.push_str(&format!("@@ -1,{0} +1,{0} @@\n", lines.len()));
        for line in lines {
            body.push(' ');
            body.push_str(line);
            body.push('\n');
        }
        super::super::review_diff::parse(&body)
    }

    fn ranges(hits: &[Hit]) -> Vec<(&str, Place, Range<usize>)> {
        hits.iter()
            .map(|hit| (hit.path.as_str(), hit.place, hit.range.clone()))
            .collect()
    }

    #[test]
    fn literal_queries_ignore_case_and_escape_pattern_characters() {
        let plain = pattern("a.b", false, false, false).unwrap();
        let mut found = Vec::new();
        find_all(&plain, "A.B axb a.b", |range| {
            found.push(range);
            true
        });
        assert_eq!(found, vec![0..3, 8..11]);
    }

    #[test]
    fn toggles_select_case_whole_words_and_regular_expressions() {
        let collect = |pattern: Regex, text: &str| {
            let mut found = Vec::new();
            find_all(&pattern, text, |range| {
                found.push(range);
                true
            });
            found
        };
        assert_eq!(
            collect(pattern("Line", true, false, false).unwrap(), "line Line"),
            vec![5..9]
        );
        assert_eq!(
            collect(pattern("line", false, true, false).unwrap(), "lines line"),
            vec![6..10]
        );
        assert_eq!(
            collect(
                pattern("l[a-z]+e", false, false, true).unwrap(),
                "line lane"
            ),
            vec![0..4, 5..9]
        );
        assert!(pattern("(", false, false, true).is_err());
        assert!(collect(pattern("x*", false, false, true).unwrap(), "abc").is_empty());
    }

    #[test]
    fn matches_follow_drawing_order_with_threads_after_their_line() {
        let detail = json!({
            "files": ["a.rs", "b.rs"],
            "threads": [
                {"id": 7, "path": "a.rs", "current_line": 1, "side": "right",
                 "messages": [{"body": "this needle"}, {"body": "no"}]},
                {"id": 8, "path": "a.rs", "current_line": 99, "side": "right",
                 "messages": [{"body": "needle off screen"}]},
                {"id": 9, "path": "b.rs", "current_line": 1, "side": "right",
                 "messages": [{"body": "needle in a folded file"}]}
            ]
        });
        let files = HashMap::from([
            ("a.rs".to_owned(), diff(&["needle one", "two needle"])),
            ("b.rs".to_owned(), diff(&["needle"])),
        ]);
        let needle = pattern("needle", false, false, false).unwrap();
        let (hits, capped) = collect(&detail, &files, &needle, |_| true, |path| path != "b.rs");
        assert!(!capped);
        let message = |thread, message| Place::Message { thread, message };
        assert_eq!(
            ranges(&hits),
            vec![
                ("a.rs", Place::Row(1), 0..6),
                ("a.rs", message(7, 0), 5..11),
                ("a.rs", Place::Row(2), 4..10),
                ("a.rs", message(8, 0), 0..6),
                ("b.rs", message(9, 0), 0..6),
            ]
        );
    }

    #[test]
    fn unsearched_files_and_the_limit_bound_the_matches() {
        let detail = json!({"files": ["a.rs", "b.rs"], "threads": []});
        let many = "x ".repeat(MATCH_LIMIT);
        let files = HashMap::from([
            ("a.rs".to_owned(), diff(&["x"])),
            ("b.rs".to_owned(), diff(&[many.as_str()])),
        ]);
        let x = pattern("x", false, false, false).unwrap();
        let (hits, capped) = collect(&detail, &files, &x, |path| path == "a.rs", |_| true);
        assert_eq!(hits.len(), 1);
        assert!(!capped);
        let (hits, capped) = collect(&detail, &files, &x, |_| true, |_| true);
        assert_eq!(hits.len(), MATCH_LIMIT);
        assert!(capped);
    }

    #[test]
    fn shortcuts_open_step_and_close_the_bar() {
        use iced::keyboard::{key::Named, Event, Key, Location, Modifiers};
        let press = |key: Key, modifiers: Modifiers| Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: iced::keyboard::key::Physical::Unidentified(
                iced::keyboard::key::NativeCode::Unidentified,
            ),
            location: Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        };
        let f = press(Key::Character("f".into()), Modifiers::COMMAND);
        assert!(matches!(shortcut(&f, false), Some(Edit::Open)));
        let g = press(
            Key::Character("g".into()),
            Modifiers::COMMAND | Modifiers::SHIFT,
        );
        assert!(shortcut(&g, false).is_none());
        assert!(matches!(
            shortcut(&g, true),
            Some(Edit::Step { backward: true })
        ));
        let escape = press(Key::Named(Named::Escape), Modifiers::empty());
        assert!(shortcut(&escape, false).is_none());
        assert!(matches!(shortcut(&escape, true), Some(Edit::Close)));
        let plain = press(Key::Character("f".into()), Modifiers::empty());
        assert!(shortcut(&plain, true).is_none());
    }

    #[test]
    fn the_counter_reports_position_total_and_problems() {
        let mut search = Search {
            open: true,
            query: "x".into(),
            ..Default::default()
        };
        assert_eq!(status(&search), ("No results".into(), true));
        let hit = Hit {
            path: "a".into(),
            place: Place::Row(1),
            range: 0..1,
        };
        search.set_hits(vec![hit; 1214], false);
        search.current = Some(2);
        assert_eq!(status(&search), ("3 of 1,214".into(), false));
        search.capped = true;
        search.current = None;
        assert_eq!(status(&search), ("1,214+ matches".into(), false));
        search.error = Some("bad".into());
        assert_eq!(status(&search), ("Invalid pattern".into(), true));
    }

    #[test]
    fn stepping_wraps_and_a_rail_count_finds_the_files_next_match() {
        let hit = |path: &str, row| Hit {
            path: path.to_owned(),
            place: Place::Row(row),
            range: 0..1,
        };
        let mut search = Search {
            open: true,
            query: "x".into(),
            ..Default::default()
        };
        search.set_hits(
            vec![hit("a", 1), hit("b", 1), hit("b", 2), hit("c", 1)],
            false,
        );
        assert_eq!(search.step(true), Some(3));
        assert_eq!(search.step(false), Some(0));
        assert_eq!(search.next_in("b"), Some(1));
        search.current = Some(1);
        assert_eq!(search.next_in("b"), Some(2));
        search.current = Some(2);
        assert_eq!(search.next_in("b"), Some(1));
        assert_eq!(search.file_count("b"), 2);
        assert_eq!(search.matched_files(), 3);
        assert_eq!(search.row_marks("b", 2), vec![(0..1, true)]);
        assert!(search.current_on_row("b", 2));
    }
}
