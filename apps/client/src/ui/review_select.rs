use super::{
    review_diff::{Kind, Row},
    review_stack::Edit,
    state::Action,
};
use crate::Message;
use iced::{
    advanced::{
        layout, mouse, overlay, renderer,
        text::{self as core_text, Paragraph as _, Renderer as _},
        widget::{tree, Operation, Tree},
        Clipboard, Layout, Renderer as _, Shell, Widget,
    },
    alignment, keyboard,
    widget::text::{LineHeight, Shaping, Span, Wrapping},
    Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Size, Theme, Vector,
};
use std::{any::Any, ops::Range};

type Paragraph = <iced::Renderer as core_text::Renderer>::Paragraph;

/// A caret between two bytes of a stacked diff row's code: the file's index in
/// the review's file order, the row's index in that file's diff, and a byte offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Mark {
    pub file: usize,
    pub row: usize,
    pub offset: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Mark,
    pub focus: Mark,
}

impl Selection {
    pub fn at(mark: Mark) -> Self {
        Self {
            anchor: mark,
            focus: mark,
        }
    }

    pub fn is_collapsed(self) -> bool {
        self.anchor == self.focus
    }

    fn ordered(self) -> (Mark, Mark) {
        if self.anchor <= self.focus {
            (self.anchor, self.focus)
        } else {
            (self.focus, self.anchor)
        }
    }

    /// The selected bytes of one row, with `usize::MAX` as an open end the
    /// caller clamps to the row's length.
    pub fn row_bounds(self, file: usize, row: usize) -> Option<(usize, usize)> {
        let (start, end) = self.ordered();
        if start == end {
            return None;
        }
        let here = (file, row);
        if here < (start.file, start.row) || here > (end.file, end.row) {
            return None;
        }
        let from = if here == (start.file, start.row) {
            start.offset
        } else {
            0
        };
        let to = if here == (end.file, end.row) {
            end.offset
        } else {
            usize::MAX
        };
        Some((from, to))
    }
}

/// What releasing a click on a code row does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    /// The press landed while text was selected, so it only clears that selection.
    Clear,
    /// The press dragged across text and selected it, so the selection stays.
    Keep,
    /// A plain click with nothing selected comments on the row.
    Comment,
}

/// Decides a row click from whether text was selected when the press began
/// and the selection the press and any drag left behind.
pub fn click(selected_at_press: bool, selection: Option<Selection>) -> Click {
    if selection.is_some_and(|selection| !selection.is_collapsed()) {
        Click::Keep
    } else if selected_at_press {
        Click::Clear
    } else {
        Click::Comment
    }
}

fn floor_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// What copying the selection yields: the code of every selected row in file
/// order, one line each, leaving out hunk headers, line numbers and signs.
/// `files` holds each file's rows when the stack shows them, in file order.
pub fn copied_text(selection: Selection, files: &[Option<&[Row]>]) -> String {
    let (start, end) = selection.ordered();
    if start == end {
        return String::new();
    }
    let mut lines: Vec<&str> = Vec::new();
    for file in start.file..=end.file {
        let Some(rows) = files.get(file).copied().flatten() else {
            continue;
        };
        for (index, row) in rows.iter().enumerate() {
            if row.kind == Kind::Hunk {
                continue;
            }
            let Some((from, to)) = selection.row_bounds(file, index) else {
                continue;
            };
            let from = floor_boundary(&row.text, from);
            let to = floor_boundary(&row.text, to);
            lines.push(row.text.get(from..to.max(from)).unwrap_or_default());
        }
    }
    lines.join("\n")
}

/// One styled stretch of a row's code.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub range: Range<usize>,
    pub font: Font,
    pub color: Color,
}

/// Splits runs at the selection's ends and flags the pieces inside it.
pub fn cut(runs: &[Run], selected: Option<(usize, usize)>) -> Vec<(Run, bool)> {
    let Some((from, to)) = selected.filter(|(from, to)| from < to) else {
        return runs.iter().cloned().map(|run| (run, false)).collect();
    };
    let mut pieces = Vec::with_capacity(runs.len() + 2);
    for run in runs {
        let Range { start, end } = run.range;
        let inner_start = from.clamp(start, end);
        let inner_end = to.clamp(start, end);
        for (range, inside) in [
            (start..inner_start, false),
            (inner_start..inner_end, true),
            (inner_end..end, false),
        ] {
            if !range.is_empty() {
                pieces.push((
                    Run {
                        range,
                        font: run.font,
                        color: run.color,
                    },
                    inside,
                ));
            }
        }
    }
    pieces
}

/// Splits pieces further at each mark's ends and gives the pieces inside a
/// mark its color. Marks must not overlap.
pub fn tint(
    pieces: Vec<(Run, bool)>,
    marks: &[(Range<usize>, Color)],
) -> Vec<(Run, bool, Option<Color>)> {
    if marks.is_empty() {
        return pieces
            .into_iter()
            .map(|(run, inside)| (run, inside, None))
            .collect();
    }
    let mut out = Vec::with_capacity(pieces.len() + 2 * marks.len());
    for (run, inside) in pieces {
        let Range { start, end } = run.range;
        let mut cuts: Vec<usize> = marks
            .iter()
            .flat_map(|(range, _)| [range.start, range.end])
            .filter(|at| *at > start && *at < end)
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut from = start;
        for to in cuts.into_iter().chain(std::iter::once(end)) {
            let color = marks
                .iter()
                .find(|(range, _)| range.start <= from && to <= range.end)
                .map(|(_, color)| *color);
            out.push((
                Run {
                    range: from..to,
                    font: run.font,
                    color: run.color,
                },
                inside,
                color,
            ));
            from = to;
        }
    }
    out
}

#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub size: f32,
    pub line_factor: f32,
    pub font: Font,
    pub color: Color,
    pub selection: Color,
}

/// A row's code text that the stack's selection can hit-test and paint.
/// `runs` must tile `text` so paragraph offsets are offsets into `text`.
/// A word joiner keeps `-` and `>` in one shaping word, since the text
/// layout breaks words after a hyphen and the font's arrow ligature needs both.
const JOINER: char = '\u{2060}';

/// Source byte offsets of each `>` that follows a `-`, where a joiner is drawn.
fn joins(text: &str) -> Vec<usize> {
    text.match_indices("->").map(|(at, _)| at + 1).collect()
}

/// `text[range]` as drawn: a joiner before every `>` listed in `joins`.
fn drawn<'t>(
    text: &'t str,
    range: std::ops::Range<usize>,
    joins: &[usize],
) -> std::borrow::Cow<'t, str> {
    let fragment = &text[range.clone()];
    let inside: Vec<usize> = joins
        .iter()
        .copied()
        .filter(|at| range.contains(at))
        .collect();
    if inside.is_empty() {
        return std::borrow::Cow::Borrowed(fragment);
    }
    let mut out = String::with_capacity(fragment.len() + inside.len() * JOINER.len_utf8());
    let mut from = range.start;
    for at in inside {
        out.push_str(&text[from..at]);
        out.push(JOINER);
        from = at;
    }
    out.push_str(&text[from..range.end]);
    std::borrow::Cow::Owned(out)
}

/// The source offset of a cursor in the drawn text.
fn source_offset(drawn: usize, joins: &[usize]) -> usize {
    let width = JOINER.len_utf8();
    let before = joins
        .iter()
        .enumerate()
        .take_while(|(index, at)| *at + index * width < drawn)
        .count();
    drawn - before * width
}

pub fn code_line<'a>(
    text: &'a str,
    runs: &[Run],
    selected: Option<(usize, usize)>,
    marks: &[(Range<usize>, Color)],
    look: Look,
    file: usize,
    row: usize,
) -> Element<'a, Message> {
    let len = text.len();
    let selected = selected.map(|(from, to)| (from.min(len), to.min(len)));
    let joins = joins(text);
    let spans = tint(cut(runs, selected), marks)
        .into_iter()
        .filter_map(|(run, inside, mark)| {
            text.get(run.range.clone())?;
            let span = Span::new(drawn(text, run.range, &joins))
                .font(run.font)
                .color(run.color);
            Some(match (inside, mark) {
                (true, _) => span.background(look.selection),
                (false, Some(color)) => span.background(color),
                (false, None) => span,
            })
        })
        .collect();
    Element::new(CodeLine {
        spans,
        joins,
        key: Key { file, row },
        look,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Key {
    file: usize,
    row: usize,
}

struct CodeLine<'a> {
    spans: Vec<Span<'a, (), Font>>,
    joins: Vec<usize>,
    key: Key,
    look: Look,
}

struct LineState {
    key: Key,
    joins: Vec<usize>,
    spans: Vec<Span<'static, (), Font>>,
    paragraph: Paragraph,
}

impl LineState {
    fn offset_at(&self, point: Point) -> usize {
        let drawn = self
            .paragraph
            .hit_test(point)
            .map(core_text::Hit::cursor)
            .unwrap_or_default();
        source_offset(drawn, &self.joins)
    }
}

impl CodeLine<'_> {
    fn text<'b>(
        &self,
        content: &'b [Span<'b, (), Font>],
        bounds: Size,
    ) -> core_text::Text<&'b [Span<'b, (), Font>], Font> {
        core_text::Text {
            content,
            bounds,
            size: Pixels(self.look.size),
            line_height: LineHeight::Relative(self.look.line_factor),
            font: self.look.font,
            align_x: core_text::Alignment::Default,
            align_y: alignment::Vertical::Top,
            shaping: Shaping::Advanced,
            wrapping: Wrapping::WordOrGlyph,
        }
    }
}

impl Widget<Message, Theme, iced::Renderer> for CodeLine<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<LineState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(LineState {
            key: self.key,
            joins: Vec::new(),
            spans: Vec::new(),
            paragraph: Paragraph::default(),
        })
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<LineState>();
        state.key = self.key;
        state.joins.clone_from(&self.joins);
        layout::sized(limits, Length::Fill, Length::Shrink, |limits| {
            let bounds = limits.max();
            if state.spans != self.spans {
                state.paragraph = Paragraph::with_spans(self.text(&self.spans, bounds));
                state.spans = self.spans.iter().cloned().map(Span::to_static).collect();
            } else {
                match state
                    .paragraph
                    .compare(self.text(&[], bounds).with_content(()))
                {
                    core_text::Difference::None => {}
                    core_text::Difference::Bounds => state.paragraph.resize(bounds),
                    core_text::Difference::Shape => {
                        state.paragraph = Paragraph::with_spans(self.text(&self.spans, bounds));
                    }
                }
            }
            state.paragraph.min_bounds()
        })
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.custom(
            None,
            layout.bounds(),
            tree.state.downcast_mut::<LineState>(),
        );
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if !bounds.intersects(viewport) {
            return;
        }
        let state = tree.state.downcast_ref::<LineState>();
        let translation = bounds.position() - Point::ORIGIN;
        for (index, span) in self.spans.iter().enumerate() {
            let Some(highlight) = span.highlight else {
                continue;
            };
            for region in state.paragraph.span_bounds(index) {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: region + translation,
                        border: highlight.border,
                        ..Default::default()
                    },
                    highlight.background,
                );
            }
        }
        renderer.fill_paragraph(
            &state.paragraph,
            bounds.position(),
            self.look.color,
            *viewport,
        );
    }
}

/// Finds the code row whose band holds a point and the caret nearest to it.
struct Probe {
    point: Point,
    inside: bool,
    hit: Option<Mark>,
}

impl Probe {
    fn spans(&self, bounds: Rectangle) -> bool {
        self.point.y >= bounds.y && self.point.y < bounds.y + bounds.height
    }
}

impl Operation for Probe {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let enter = std::mem::replace(&mut self.inside, true);
        if enter && self.hit.is_none() {
            operate(self);
        }
        self.inside = true;
    }

    fn container(&mut self, _id: Option<&iced::advanced::widget::Id>, bounds: Rectangle) {
        self.inside = self.spans(bounds);
    }

    fn text(&mut self, _id: Option<&iced::advanced::widget::Id>, _bounds: Rectangle, _text: &str) {
        self.inside = true;
    }

    fn custom(
        &mut self,
        _id: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        state: &mut dyn Any,
    ) {
        self.inside = true;
        let Some(line) = state.downcast_ref::<LineState>() else {
            return;
        };
        if self.hit.is_some() || !self.spans(bounds) {
            return;
        }
        let offset = if self.point.x < bounds.x {
            0
        } else {
            line.offset_at(Point::new(
                (self.point.x - bounds.x).min(bounds.width),
                self.point.y - bounds.y,
            ))
        };
        self.hit = Some(Mark {
            file: line.key.file,
            row: line.key.row,
            offset,
        });
    }
}

fn probe(
    content: &mut Element<'_, Message>,
    tree: &mut Tree,
    layout: Layout<'_>,
    renderer: &iced::Renderer,
    point: Point,
) -> Option<Mark> {
    let mut probe = Probe {
        point,
        inside: true,
        hit: None,
    };
    content
        .as_widget_mut()
        .operate(tree, layout, renderer, &mut probe);
    probe.hit
}

fn copy_chord(modifiers: keyboard::Modifiers, mac: bool) -> bool {
    if mac {
        modifiers.logo()
    } else {
        modifiers.control()
    }
}

fn edit(edit: Edit) -> Message {
    Message::Ui(Action::ReviewStack(edit))
}

/// Wraps the stacked files so a press-drag across code rows selects text.
pub fn area<'a>(content: impl Into<Element<'a, Message>>, selected: bool) -> Element<'a, Message> {
    Element::new(Area {
        content: content.into(),
        selected,
    })
}

struct Area<'a> {
    content: Element<'a, Message>,
    selected: bool,
}

#[derive(Default)]
struct AreaState {
    dragging: bool,
    last: Option<Mark>,
}

impl Widget<Message, Theme, iced::Renderer> for Area<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<AreaState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(AreaState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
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
        let node = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(node.size(), vec![node])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout.child(0),
                renderer,
                operation,
            );
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let content = layout.child(0);
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(point) = cursor.position_over(layout.bounds()) {
                    let hit = probe(
                        &mut self.content,
                        &mut tree.children[0],
                        content,
                        renderer,
                        point,
                    );
                    let state = tree.state.downcast_mut::<AreaState>();
                    state.dragging = hit.is_some();
                    state.last = hit;
                    shell.publish(edit(Edit::Press(hit)));
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. })
                if tree.state.downcast_ref::<AreaState>().dragging =>
            {
                if let Some(point) = cursor.position() {
                    let hit = probe(
                        &mut self.content,
                        &mut tree.children[0],
                        content,
                        renderer,
                        point,
                    );
                    let state = tree.state.downcast_mut::<AreaState>();
                    if let Some(mark) = hit.filter(|mark| state.last != Some(*mark)) {
                        state.last = Some(mark);
                        shell.publish(edit(Edit::Extend(mark)));
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                tree.state.downcast_mut::<AreaState>().dragging = false;
            }
            _ => {}
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            content,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if shell.is_event_captured() || !self.selected {
            return;
        }
        if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event {
            match key {
                keyboard::Key::Character(c)
                    if c.eq_ignore_ascii_case("c")
                        && copy_chord(*modifiers, crate::keys::history_platform_is_mac()) =>
                {
                    shell.publish(edit(Edit::Copy));
                    shell.capture_event();
                }
                keyboard::Key::Named(keyboard::key::Named::Escape) => {
                    shell.publish(edit(Edit::Unselect));
                }
                _ => {}
            }
        }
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout.child(0),
            cursor,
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
            layout.child(0),
            cursor,
            viewport,
            renderer,
        )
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
            layout.child(0),
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod joiner_tests {
    #[test]
    fn arrows_are_drawn_with_a_joiner_and_offsets_map_back() {
        let text = "fn f() -> u8 { a->b }";
        let joins = super::joins(text);
        assert_eq!(joins, vec![8, 17]);
        assert_eq!(
            super::drawn(text, 0..text.len(), &joins),
            "fn f() -\u{2060}> u8 { a-\u{2060}>b }"
        );
        assert_eq!(super::drawn(text, 0..8, &joins), "fn f() -");
        assert_eq!(super::drawn(text, 8..10, &joins), "\u{2060}> ");
        assert_eq!(super::source_offset(7, &joins), 7);
        assert_eq!(super::source_offset(8, &joins), 8);
        assert_eq!(super::source_offset(11, &joins), 8);
        assert_eq!(super::source_offset(12, &joins), 9);
        assert_eq!(super::source_offset(23, &joins), 17);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(file: usize, row: usize, offset: usize) -> Mark {
        Mark { file, row, offset }
    }

    fn row(kind: Kind, text: &str) -> Row {
        Row {
            kind,
            old: None,
            new: None,
            text: text.into(),
        }
    }

    #[test]
    fn a_selection_covers_its_rows_in_order_whichever_way_it_was_dragged() {
        let down = Selection {
            anchor: mark(0, 2, 3),
            focus: mark(1, 1, 4),
        };
        let up = Selection {
            anchor: down.focus,
            focus: down.anchor,
        };
        for selection in [down, up] {
            assert_eq!(selection.row_bounds(0, 1), None);
            assert_eq!(selection.row_bounds(0, 2), Some((3, usize::MAX)));
            assert_eq!(selection.row_bounds(0, 9), Some((0, usize::MAX)));
            assert_eq!(selection.row_bounds(1, 0), Some((0, usize::MAX)));
            assert_eq!(selection.row_bounds(1, 1), Some((0, 4)));
            assert_eq!(selection.row_bounds(1, 2), None);
        }
        let within = Selection {
            anchor: mark(0, 2, 5),
            focus: mark(0, 2, 1),
        };
        assert_eq!(within.row_bounds(0, 2), Some((1, 5)));
        assert_eq!(Selection::at(mark(0, 2, 1)).row_bounds(0, 2), None);
    }

    #[test]
    fn marks_split_pieces_and_color_only_what_they_cover() {
        let plain = |range| Run {
            range,
            font: Font::MONOSPACE,
            color: Color::BLACK,
        };
        let yellow = Color::from_rgb(1.0, 1.0, 0.0);
        let orange = Color::from_rgb(1.0, 0.5, 0.0);
        let pieces = vec![(plain(0..4), false), (plain(4..10), true)];
        let tinted: Vec<_> = tint(pieces, &[(2..6, yellow), (8..9, orange)])
            .into_iter()
            .map(|(run, inside, color)| (run.range, inside, color))
            .collect();
        assert_eq!(
            tinted,
            vec![
                (0..2, false, None),
                (2..4, false, Some(yellow)),
                (4..6, true, Some(yellow)),
                (6..8, true, None),
                (8..9, true, Some(orange)),
                (9..10, true, None),
            ]
        );
    }

    #[test]
    fn copying_joins_selected_code_without_hunks_or_hidden_files() {
        let first = [
            row(Kind::Hunk, "@@ -1,3 +1,3 @@"),
            row(Kind::Context, "fn main() {"),
            row(Kind::Delete, "    old();"),
            row(Kind::Add, "    new();"),
        ];
        let second = [row(Kind::Hunk, "@@ -1 +1 @@"), row(Kind::Add, "")];
        let third = [row(Kind::Add, "let é = 1;")];
        let files = [Some(&first[..]), None, Some(&second[..]), Some(&third[..])];
        let selection = Selection {
            anchor: mark(3, 0, 6),
            focus: mark(0, 1, 3),
        };
        assert_eq!(
            copied_text(selection, &files),
            "main() {\n    old();\n    new();\n\nlet é"
        );
        let inside = Selection {
            anchor: mark(3, 0, 4),
            focus: mark(3, 0, 5),
        };
        assert_eq!(copied_text(inside, &files), "");
        assert_eq!(copied_text(Selection::at(mark(0, 1, 2)), &files), "");
    }

    #[test]
    fn a_selection_splits_runs_at_its_ends_and_flags_the_inside() {
        let a = Run {
            range: 0..4,
            font: Font::MONOSPACE,
            color: Color::WHITE,
        };
        let b = Run {
            range: 4..10,
            font: Font::MONOSPACE,
            color: Color::BLACK,
        };
        let runs = [a.clone(), b.clone()];
        let ranges = |pieces: Vec<(Run, bool)>| {
            pieces
                .into_iter()
                .map(|(run, inside)| (run.range, inside))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ranges(cut(&runs, Some((2, 6)))),
            [(0..2, false), (2..4, true), (4..6, true), (6..10, false)]
        );
        assert_eq!(
            ranges(cut(&runs, Some((0, usize::MAX)))),
            [(0..4, true), (4..10, true)]
        );
        assert_eq!(ranges(cut(&runs, None)), [(0..4, false), (4..10, false)]);
        assert_eq!(
            ranges(cut(&runs, Some((3, 3)))),
            [(0..4, false), (4..10, false)]
        );
        assert_eq!(cut(&runs, Some((4, 10)))[1].0.color, Color::BLACK);
    }

    #[test]
    fn a_click_comments_only_when_nothing_was_selected_at_the_press() {
        let caret = Some(Selection::at(mark(0, 3, 2)));
        let dragged = Some(Selection {
            anchor: mark(0, 3, 2),
            focus: mark(0, 4, 1),
        });
        assert_eq!(click(false, None), Click::Comment);
        assert_eq!(click(false, caret), Click::Comment);
        assert_eq!(click(true, None), Click::Clear);
        assert_eq!(click(true, caret), Click::Clear);
        assert_eq!(click(false, dragged), Click::Keep);
        assert_eq!(click(true, dragged), Click::Keep);
    }

    #[test]
    fn the_copy_chord_is_command_on_mac_and_control_elsewhere() {
        assert!(copy_chord(keyboard::Modifiers::LOGO, true));
        assert!(!copy_chord(keyboard::Modifiers::CTRL, true));
        assert!(copy_chord(keyboard::Modifiers::CTRL, false));
        assert!(!copy_chord(keyboard::Modifiers::LOGO, false));
    }
}
