//! The connections pages' building blocks, the dashboard's `cx-*` classes:
//! a section head with a count, filter and action, and auto-sized tables.

use super::controls::button;
use super::design::{self, Design};
use super::shell::txt;
use crate::Message;
use iced::widget::{column, container, row, space, Row};
use iced::{Border, Element, Fill, Length};

const SECTION_GAP: f32 = 28.0;
const HEAD_GAP: f32 = 10.0;
const HEAD_MARGIN: f32 = 10.0;
const TITLE_SIZE: f32 = 15.0;
const COUNT_SIZE: f32 = 11.0;
const FILTER_WIDTH: f32 = 240.0;
const FILTER_SIZE: f32 = 12.0;
const FILTER_PADDING: [f32; 2] = [4.0, 9.0];
const LEDE_CHARS: f32 = 70.0;
/// The lede's 2px top margin collapses into the section head's 10px.
const LEDE_MARGIN: [f32; 2] = [0.0, 14.0];
const WRAP_RADIUS: f32 = 5.0;
const HEAD_SIZE: f32 = 9.0;
const HEAD_PADDING: [f32; 2] = [8.0, 11.0];
const CELL_PADDING: [f32; 2] = [8.0, 11.0];
const EMPTY_PADDING: [f32; 2] = [18.0, 11.0];
const CELL_SIZE: f32 = 13.0;
const CELL_LINE: f32 = 1.5;
/// A badge sits on the text baseline, which deepens a row's line box:
/// Chromium lays a row of text and badges out 36px tall inside its border.
const BADGE_ROW_HEIGHT: f32 = 36.0;
const CHIP_SIZE: f32 = 11.0;
/// A badge's horizontal padding and border.
const BADGE_CHROME: f32 = 16.0;
const CHIP_PADDING: [f32; 2] = [2.0, 9.0];
const CHIP_RADIUS: f32 = 12.0;
const CHIP_GAP: f32 = 6.0;
const CHIP_COUNT_GAP: f32 = 4.0;
const INLINE_SELECT_PADDING: [f32; 2] = [1.0, 4.0];
/// Chromium indents a select's text past its padding.
const MENULIST_INSET: f32 = 4.0;
/// Chromium gives an 11px select a 16px content box.
const INLINE_SELECT_LINE: f32 = 16.0 / 11.0;
const PAGER_SIZE: f32 = 11.0;
const PAGER_GAP: f32 = 8.0;
const PAGER_PADDING: [f32; 2] = [7.0, 11.0];
const PAGER_SELECT_WIDTH: f32 = 50.0;

/// A filter field's input handler.
pub type OnInput<'a> = Box<dyn Fn(String) -> Message + 'a>;

/// `.cx-section-head`: the title and count, then the filter and action at the right.
pub fn section_head<'a>(
    d: Design,
    title: &str,
    count: String,
    filter: Option<(&str, &str, OnInput<'a>)>,
    action: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut trailing = Vec::new();
    if let Some((placeholder, value, on_input)) = filter {
        trailing.push(filter_input(d, placeholder, value, on_input));
    }
    trailing.extend(action);
    section_head_with(d, title, count, trailing)
}

/// `.cx-section-head` with any controls after the spacer.
pub fn section_head_with<'a>(
    d: Design,
    title: &str,
    count: String,
    trailing: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut head = row![
        txt(d, title.to_owned(), TITLE_SIZE)
            .font(d.weight(iced::font::Weight::Bold))
            .line_height(iced::widget::text::LineHeight::Relative(CELL_LINE))
            .color(d.color("bright")),
        txt(d, count, COUNT_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(CELL_LINE))
            .color(d.color("muted")),
        space::horizontal(),
    ]
    .spacing(HEAD_GAP)
    .align_y(iced::Center);
    for element in trailing {
        head = head.push(element);
    }
    container(head)
        .padding(iced::Padding {
            bottom: HEAD_MARGIN,
            ..Default::default()
        })
        .into()
}

/// The 240px `.cx-section-head input`.
pub fn filter_input<'a>(
    d: Design,
    placeholder: &str,
    value: &str,
    on_input: OnInput<'a>,
) -> Element<'a, Message> {
    container(
        super::controls::input(placeholder, value)
            .font(d.font())
            .size(FILTER_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(CELL_LINE))
            .padding(design::inside_border(FILTER_PADDING, 1.0))
            .width(Fill)
            .style(|theme, status| {
                let d = Design::of(theme);
                iced::widget::text_input::Style {
                    background: d.color("panel").into(),
                    border: Border {
                        color: d.color("line"),
                        width: 1.0,
                        radius: d.px("radius-field").into(),
                    },
                    value: d.color("text"),
                    ..design::input(theme, status)
                }
            })
            .on_input(on_input),
    )
    .width(FILTER_WIDTH)
    .into()
}

/// A `.cx-section-head` holding only a filter and its chips.
pub fn filter_row<'a>(
    d: Design,
    placeholder: &str,
    value: &str,
    on_input: OnInput<'a>,
    chips: Element<'a, Message>,
) -> Element<'a, Message> {
    container(
        row![filter_input(d, placeholder, value, on_input), chips]
            .spacing(HEAD_GAP)
            .align_y(iced::Center),
    )
    .padding(iced::Padding {
        bottom: HEAD_MARGIN,
        ..Default::default()
    })
    .into()
}

/// One `.cx-chip`: a label, an optional count, whether it is pressed, and its message.
pub struct Chip {
    pub label: &'static str,
    pub count: Option<usize>,
    pub pressed: bool,
    pub on_press: Message,
}

/// `.cx-chips`: pill toggles, the pressed one outlined in blue.
pub fn chips<'a>(d: Design, chips: Vec<Chip>) -> Element<'a, Message> {
    Row::with_children(chips.into_iter().map(|chip| {
        let pressed = chip.pressed;
        let mut label = row![txt(d, chip.label, CHIP_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(CELL_LINE))
            .wrapping(iced::widget::text::Wrapping::None)];
        if let Some(count) = chip.count {
            label = label.push(
                txt(d, count.to_string(), CHIP_SIZE)
                    .font(d.weight(iced::font::Weight::Medium))
                    .line_height(iced::widget::text::LineHeight::Relative(CELL_LINE))
                    .color(d.color("slate")),
            );
        }
        button(label.spacing(CHIP_COUNT_GAP))
            .padding(design::inside_border(CHIP_PADDING, 1.0))
            .style(move |_, _| iced::widget::button::Style {
                background: pressed.then(|| d.color("selected-tint").into()),
                text_color: d.color(if pressed { "bright" } else { "muted" }),
                border: Border {
                    color: d.color(if pressed { "blue" } else { "line" }),
                    width: 1.0,
                    radius: CHIP_RADIUS.into(),
                },
                ..Default::default()
            })
            .on_press(chip.on_press)
            .into()
    }))
    .spacing(CHIP_GAP)
    .into()
}

/// A small select in a table cell or pager (`.cx-select-inline`, `.ui-pager select`).
pub fn inline_select<'a>(
    d: Design,
    choices: Vec<super::spawn::Choice>,
    selected: &str,
    width: f32,
    on_select: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let current = choices.iter().find(|choice| choice.id == selected).cloned();
    container(super::kit::native_select(
        super::select::pick_list(choices, current, move |choice| on_select(choice.id))
            .width(Fill)
            .font(d.font())
            .text_size(CHIP_SIZE)
            .text_line_height(iced::widget::text::LineHeight::Relative(INLINE_SELECT_LINE))
            .padding(iced::Padding {
                left: INLINE_SELECT_PADDING[1] + MENULIST_INSET + 1.0,
                ..design::inside_border(INLINE_SELECT_PADDING, 1.0)
            })
            .style(|theme, status| {
                let d = Design::of(theme);
                iced::widget::pick_list::Style {
                    background: d.color("panel").into(),
                    border: Border {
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
    .width(width)
    .into()
}

/// The rows offered per page.
pub const PAGE_SIZES: [usize; 3] = [25, 50, 100];

/// `.ui-pager`: the visible range, rows per page, and Previous and Next.
pub fn pager<'a>(
    d: Design,
    total: usize,
    size: usize,
    page: usize,
    on_size: impl Fn(String) -> Message + 'a,
    on_page: impl Fn(usize) -> Message,
) -> Element<'a, Message> {
    let pages = total.div_ceil(size).max(1);
    let page = page.min(pages - 1);
    let from = if total == 0 { 0 } else { page * size + 1 };
    let to = (page * size + size).min(total);
    let small = |value: String| {
        txt(d, value, PAGER_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(CELL_LINE))
            .color(d.color("muted"))
    };
    let sizes = PAGE_SIZES
        .iter()
        .map(|size| super::spawn::Choice {
            id: size.to_string(),
            label: size.to_string(),
        })
        .collect();
    container(
        row![
            small(format!("{from}–{to} of {total}")),
            space::horizontal(),
            small("Rows".into()),
            inline_select(d, sizes, &size.to_string(), PAGER_SELECT_WIDTH, on_size),
            super::shell::btn(d, "Previous", (page > 0).then(|| on_page(page - 1)), false),
            small(format!("Page {} of {pages}", page + 1)),
            super::shell::btn(
                d,
                "Next",
                (page + 1 < pages).then(|| on_page(page + 1)),
                false
            ),
        ]
        .spacing(PAGER_GAP)
        .align_y(iced::Center),
    )
    .padding(PAGER_PADDING)
    .width(Fill)
    .style(move |_| d.surface("panel"))
    .into()
}

/// `.ui-pager.compact`: the visible range of `noun` and Previous and Next,
/// without the rows-per-page select.
pub fn compact_pager<'a>(
    d: Design,
    total: usize,
    size: usize,
    page: usize,
    noun: &str,
    on_page: impl Fn(usize) -> Message,
) -> Element<'a, Message> {
    let pages = total.div_ceil(size).max(1);
    let page = page.min(pages - 1);
    let from = if total == 0 { 0 } else { page * size + 1 };
    let to = (page * size + size).min(total);
    let small = |value: String| {
        txt(d, value, PAGER_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(CELL_LINE))
            .color(d.color("muted"))
    };
    container(
        row![
            container(small(format!("{from}–{to} of {total} {noun}"))).width(Fill),
            super::shell::btn(d, "Previous", (page > 0).then(|| on_page(page - 1)), false),
            small(format!("Page {} of {pages}", page + 1)),
            super::shell::btn(
                d,
                "Next",
                (page + 1 < pages).then(|| on_page(page + 1)),
                false
            ),
        ]
        .spacing(PAGER_GAP)
        .align_y(iced::Center),
    )
    .padding(PAGER_PADDING)
    .width(Fill)
    .style(move |_| d.surface("panel"))
    .into()
}

/// `.cx-lede`: muted text under a section head, capped at 70ch.
pub fn lede<'a>(d: Design, text: &str) -> Element<'a, Message> {
    let size = d.px("base-font-size");
    container(
        container(
            txt(d, text.to_owned(), size)
                .line_height(iced::widget::text::LineHeight::Relative(CELL_LINE))
                .color(d.color("muted")),
        )
        .max_width(d.ch(size) * LEDE_CHARS),
    )
    .padding(iced::Padding {
        top: LEDE_MARGIN[0],
        bottom: LEDE_MARGIN[1],
        ..Default::default()
    })
    .into()
}

/// The gap between consecutive `.cx-section`s.
pub fn section_gap<'a>() -> Element<'a, Message> {
    space::vertical().height(SECTION_GAP).into()
}

/// A `.cx-table` column heading.
pub struct Column {
    pub label: &'static str,
    pub right: bool,
}

/// A `.cx-table` cell.
pub enum Cell<'a> {
    Text {
        value: String,
        tone: &'static str,
    },
    /// `.cx-name`: bright at weight 500.
    Name(String),
    /// A `max-width` cell: its column counts at most `max` wide, padding
    /// included, and the text ends in an ellipsis where the column ends.
    Clipped {
        value: String,
        tone: &'static str,
        max: f32,
    },
    Widget {
        element: Element<'a, Message>,
        width: f32,
    },
    Badges(Vec<(String, Tone)>),
    Empty,
}

pub struct TableRow<'a> {
    pub cells: Vec<Cell<'a>>,
    pub on_press: Option<Message>,
}

fn header_font(d: Design) -> iced::Font {
    d.weight(iced::font::Weight::Medium)
}

fn cell_width(d: Design, cell: &Cell<'_>) -> f32 {
    match cell {
        Cell::Text { value, .. } | Cell::Name(value) => {
            super::ellipsis::width(value, CELL_SIZE, d.font())
        }
        Cell::Clipped { value, max, .. } => {
            super::ellipsis::width(value, CELL_SIZE, d.font()).min(max - 2.0 * CELL_PADDING[1])
        }
        Cell::Badges(badges) => badges
            .iter()
            .map(|(label, _)| {
                let size = d.px("badge-size");
                let tracking = label.chars().count() as f32 * d.em("badge-tracking") * size;
                super::ellipsis::width(label, size, d.font()) + tracking + BADGE_CHROME
            })
            .sum(),
        Cell::Widget { width, .. } => *width,
        Cell::Empty => 0.0,
    }
}

/// Column widths for `available`, sharing spare room like automatic table
/// layout and, when the content overflows, capping the widest columns so the
/// row still fits.
fn fit_widths(max_content: &[f32], available: f32) -> Vec<f32> {
    if max_content.iter().sum::<f32>() <= available {
        return super::catalog_table::auto_widths(max_content, available);
    }
    let mut sorted = max_content.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut remaining = available.max(0.0);
    let mut cap = f32::INFINITY;
    for (index, width) in sorted.iter().enumerate() {
        let left = (sorted.len() - index) as f32;
        if width * left > remaining {
            cap = remaining / left;
            break;
        }
        remaining -= width;
    }
    max_content.iter().map(|width| width.min(cap)).collect()
}

/// `.cx-table-wrap` and its table, sized by automatic table layout.
pub fn table<'a>(
    d: Design,
    columns: &[Column],
    rows: Vec<TableRow<'a>>,
    empty: &str,
    available: f32,
    footer: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    build_table(d, columns, rows, empty, available, footer, false)
}

/// [`table`], keeping each column at its content width and scrolling
/// sideways when they overflow, as `.cx-table-wrap` does with `overflow-x`.
pub fn scrolling_table<'a>(
    d: Design,
    columns: &[Column],
    rows: Vec<TableRow<'a>>,
    empty: &str,
    available: f32,
    footer: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    build_table(d, columns, rows, empty, available, footer, true)
}

fn build_table<'a>(
    d: Design,
    columns: &[Column],
    rows: Vec<TableRow<'a>>,
    empty: &str,
    available: f32,
    footer: Option<Element<'a, Message>>,
    scroll: bool,
) -> Element<'a, Message> {
    let mut max_content: Vec<f32> = columns
        .iter()
        .map(|column| super::ellipsis::width(&d.label(column.label), HEAD_SIZE, header_font(d)))
        .collect();
    for row in &rows {
        for (index, cell) in row.cells.iter().enumerate() {
            max_content[index] = max_content[index].max(cell_width(d, cell));
        }
    }
    let padded: Vec<f32> = max_content
        .iter()
        .map(|width| width + 2.0 * CELL_PADDING[1])
        .collect();
    let natural: f32 = padded.iter().sum();
    let overflow = scroll && natural > available - 2.0;
    let widths = if overflow {
        padded.clone()
    } else {
        fit_widths(&padded, available - 2.0)
    };
    let align = |right: bool| {
        if right {
            iced::alignment::Horizontal::Right
        } else {
            iced::alignment::Horizontal::Left
        }
    };
    let head = Row::with_children(columns.iter().zip(&widths).map(|(column, width)| {
        container(
            txt(d, d.label(column.label), HEAD_SIZE)
                .font(header_font(d))
                .line_height(iced::widget::text::LineHeight::Relative(CELL_LINE))
                .color(d.color("muted"))
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .padding(HEAD_PADDING)
        .width(*width)
        .align_x(align(column.right))
        .into()
    }));
    let rule = || {
        container(space::horizontal())
            .width(Fill)
            .height(1)
            .style(move |_| d.surface("line-soft"))
    };
    let mut body = column![container(head).style(move |_| d.surface_or("table-head-bg", "panel"))];
    if rows.is_empty() {
        body = body.push(rule()).push(
            container(
                txt(d, empty.to_owned(), CELL_SIZE)
                    .line_height(iced::widget::text::LineHeight::Relative(CELL_LINE))
                    .color(d.color("muted")),
            )
            .padding(EMPTY_PADDING)
            .width(Fill)
            .align_x(iced::alignment::Horizontal::Center),
        );
    }
    for table_row in rows {
        let badged = table_row
            .cells
            .iter()
            .any(|cell| matches!(cell, Cell::Badges(_)));
        let cells = table_row
            .cells
            .into_iter()
            .zip(columns.iter().zip(&widths))
            .map(|(cell, (column, width))| {
                let fixed = badged && !matches!(cell, Cell::Widget { .. });
                let content: Element<'a, Message> = match cell {
                    Cell::Text { value, tone } => txt(d, value, CELL_SIZE)
                        .line_height(iced::widget::text::LineHeight::Relative(CELL_LINE))
                        .color(d.color(tone))
                        .wrapping(iced::widget::text::Wrapping::None)
                        .into(),
                    Cell::Badges(badges) => iced::widget::Row::with_children(
                        badges
                            .into_iter()
                            .map(|(label, tone)| badge(d, &label, tone)),
                    )
                    .spacing(4)
                    .into(),
                    Cell::Name(value) => txt(d, value, CELL_SIZE)
                        .font(d.weight(iced::font::Weight::Medium))
                        .line_height(iced::widget::text::LineHeight::Relative(CELL_LINE))
                        .color(d.color("bright"))
                        .wrapping(iced::widget::text::Wrapping::None)
                        .into(),
                    Cell::Clipped { value, tone, .. } => txt(
                        d,
                        super::ellipsis::fit(
                            &value,
                            CELL_SIZE,
                            d.font(),
                            width - 2.0 * CELL_PADDING[1],
                        ),
                        CELL_SIZE,
                    )
                    .line_height(iced::widget::text::LineHeight::Relative(CELL_LINE))
                    .color(d.color(tone))
                    .wrapping(iced::widget::text::Wrapping::None)
                    .into(),
                    Cell::Widget { element, .. } => element,
                    Cell::Empty => space::horizontal().width(0).into(),
                };
                container(content)
                    .padding(CELL_PADDING)
                    .width(*width)
                    .clip(true)
                    .height(if fixed {
                        Length::Fixed(BADGE_ROW_HEIGHT)
                    } else {
                        Length::Shrink
                    })
                    .align_x(align(column.right))
                    .align_y(iced::Center)
                    .into()
            })
            .collect::<Vec<_>>();
        let line = Row::with_children(cells).align_y(iced::Center);
        let row: Element<'a, Message> = match table_row.on_press {
            Some(message) => button(line)
                .padding(0)
                .width(Fill)
                .style(move |_, status| iced::widget::button::Style {
                    background: matches!(
                        status,
                        iced::widget::button::Status::Hovered
                            | iced::widget::button::Status::Pressed
                    )
                    .then(|| d.color("hover-tint").into()),
                    text_color: d.color("text"),
                    ..Default::default()
                })
                .on_press(message)
                .into(),
            None => line.into(),
        };
        body = body.push(rule()).push(row);
    }
    if let Some(footer) = footer {
        body = body.push(rule()).push(footer);
    }
    let style = super::kit::list_style(d);
    let wrap = container(body.width(Length::Fill))
        .padding(style.border.width)
        .width(if overflow {
            Length::Fixed(natural + 2.0 * style.border.width)
        } else {
            Fill
        })
        .clip(true)
        .style(move |_| container::Style {
            background: Some(d.color_or("table-bg", "bg").into()),
            border: Border {
                color: style.border.color,
                width: style.border.width,
                radius: WRAP_RADIUS.into(),
            },
            ..Default::default()
        });
    if overflow {
        iced::widget::scrollable(wrap)
            .direction(iced::widget::scrollable::Direction::Horizontal(
                iced::widget::scrollable::Scrollbar::new()
                    .width(0)
                    .scroller_width(0),
            ))
            .width(Fill)
            .into()
    } else {
        wrap.into()
    }
}

/// `.cx-badge-*` tones.
#[derive(Clone, Copy)]
pub enum Tone {
    Ok,
    Pending,
    Bad,
    Muted,
    Info,
}

/// `.badge.cx-badge-*`: a status chip in the theme's badge type.
pub fn badge<'a>(d: Design, label: &str, tone: Tone) -> Element<'a, Message> {
    let (text, line, fill, bold) = match tone {
        Tone::Ok => (
            d.color("green"),
            d.color("green"),
            Some(design::mix(d.color("green"), 10.0)),
            false,
        ),
        Tone::Pending => (
            d.color("accent-ink"),
            d.color("amber"),
            Some(d.color("amber")),
            true,
        ),
        Tone::Bad => (
            d.color("red"),
            d.color("red"),
            Some(design::mix(d.color("red"), 10.0)),
            false,
        ),
        Tone::Muted => (
            d.color("slate"),
            d.color("slate"),
            Some(design::mix(d.color("slate"), 8.0)),
            false,
        ),
        Tone::Info => (
            d.color("blue"),
            d.color("blue"),
            Some(design::mix(d.color("blue"), 10.0)),
            false,
        ),
    };
    let size = d.px("badge-size");
    let label = if d.value("badge-transform").trim() == "uppercase" {
        label.to_uppercase()
    } else {
        label.to_owned()
    };
    let weight = if bold {
        iced::font::Weight::Bold
    } else {
        iced::font::Weight::Normal
    };
    container(
        txt(d, label, size)
            .font(d.weight(weight))
            .color(text)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding(design::inside_border(d.padding("badge-pad"), 1.0))
    .style(move |_| container::Style {
        background: fill.map(Into::into),
        border: Border {
            color: line,
            width: 1.0,
            radius: d.px("radius-badge").into(),
        },
        ..Default::default()
    })
    .into()
}

/// An endpoint as the connections table shows it: host and path, no scheme.
pub fn short_endpoint(endpoint: &str) -> String {
    let Some((_, rest)) = endpoint.split_once("://") else {
        return endpoint.to_owned();
    };
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    rest.strip_suffix('/')
        .filter(|host| !host.contains('/'))
        .unwrap_or(rest)
        .to_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn overflowing_columns_cap_the_widest_and_fit_the_row() {
        let widths = super::fit_widths(&[200.0, 700.0, 90.0, 110.0, 80.0], 900.0);
        assert!((widths.iter().sum::<f32>() - 900.0).abs() < 1e-3);
        assert_eq!(widths[0], 200.0);
        assert_eq!(widths[2..], [90.0, 110.0, 80.0]);
        assert!((widths[1] - 420.0).abs() < 1e-3);
        let spare = super::fit_widths(&[100.0, 100.0], 400.0);
        assert_eq!(spare, vec![200.0, 200.0]);
    }
    #[test]
    fn endpoints_drop_their_scheme_and_a_bare_root_path() {
        assert_eq!(
            super::short_endpoint("http://127.0.0.1:9/mcp"),
            "127.0.0.1:9/mcp"
        );
        assert_eq!(super::short_endpoint("https://api.example/"), "api.example");
        assert_eq!(super::short_endpoint("not a url"), "not a url");
    }
}
