//! The Projects page's catalog tabs, search and table, laid out the way the
//! browser's automatic table layout sizes them.

use super::controls::button;
use super::design::{self, Design};
use super::ellipsis::width as text_width;
use super::shell::txt;
use crate::Message;
use iced::widget::{column, container, row, space, Row};
use iced::{Border, Element, Fill, Font, Length};

/// `.catalog-tabs button` and `.catalog-name` do not inherit the page font,
/// so the browser draws them in its default sans-serif, Arial.
#[cfg(target_os = "linux")]
const BUTTON_FAMILY: &str = "Liberation Sans";
#[cfg(not(target_os = "linux"))]
const BUTTON_FAMILY: &str = "Arial";
/// A button's default 13.333px text.
const BUTTON_TEXT: f32 = 13.333;
/// Arial's `line-height: normal` is 1.15em.
const BUTTON_LINE: f32 = 1.15;

const TAB_MIN_WIDTH: f32 = 110.0;
const TAB_PADDING: [f32; 2] = [10.0, 12.0];
const TAB_SIZE: f32 = 11.0;
const TAB_COUNT_SIZE: f32 = 10.0;
const TAB_COUNT_GAP: f32 = 5.0;
const TAB_BAR: f32 = 2.0;
const TOOLBAR_PADDING: f32 = 12.0;
const SEARCH_WIDTH: f32 = 320.0;
const SEARCH_PADDING: [f32; 2] = [7.0, 9.0];
const SEARCH_GAP: f32 = 7.0;
const SEARCH_RADIUS: f32 = 4.0;
const SEARCH_LINE: f32 = 1.4;
const WRAP_RADIUS: f32 = 5.0;
const CELL_PADDING: [f32; 2] = [10.0, 11.0];
const HEAD_PADDING: [f32; 2] = [8.0, 11.0];
const HEAD_SIZE: f32 = 9.0;
const HEAD_HEIGHT: f32 = 30.0;
const CELL_SIZE: f32 = 13.0;
const NAME_SUB_SIZE: f32 = 10.0;
const NAME_SUB_GAP: f32 = 2.0;
const NAME_SUB_MAX: f32 = 300.0;
const PILL_SIZE: f32 = 10.0;
const PILL_PADDING: [f32; 2] = [2.0, 7.0];
const PILL_RADIUS: f32 = 10.0;
const OPEN_SIZE: f32 = 28.0;
const OPEN_GLYPH: f32 = 18.0;
/// Measured row heights: a name with a path below it, and a single line.
const ROW_TALL: f32 = 54.5;
const ROW_SHORT: f32 = 48.5;

fn button_font(weight: iced::font::Weight) -> Font {
    Font {
        family: iced::font::Family::Name(BUTTON_FAMILY),
        weight,
        ..Font::DEFAULT
    }
}

/// The catalog's two tabs with their counts, Buckets then Projects.
pub fn tabs<'a>(
    d: Design,
    tabs: [(&'static str, usize, bool, Message); 2],
) -> Element<'a, Message> {
    let line = iced::widget::text::LineHeight::Relative(BUTTON_LINE);
    let bold = button_font(iced::font::Weight::Bold);
    let label_font = bold;
    let mut strip = Row::new();
    for (label, count, selected, message) in tabs {
        let label = format!("{} ", label.to_uppercase());
        let count = count.to_string();
        let content = text_width(&label, TAB_SIZE, label_font)
            + TAB_COUNT_GAP
            + text_width(&count, TAB_COUNT_SIZE, bold);
        let width = (content + 2.0 * TAB_PADDING[1]).max(TAB_MIN_WIDTH);
        let face = row![
            txt(d, label, TAB_SIZE)
                .font(label_font)
                .line_height(line)
                .color(d.color(if selected { "bright" } else { "muted" })),
            txt(d, count, TAB_COUNT_SIZE)
                .font(bold)
                .line_height(line)
                .color(d.color("slate")),
        ]
        .spacing(TAB_COUNT_GAP)
        .align_y(iced::alignment::Vertical::Bottom);
        strip = strip.push(
            column![
                button(container(face).center_x(Fill))
                    .padding(TAB_PADDING)
                    .width(Fill)
                    .style(|_, _| iced::widget::button::Style::default())
                    .on_press(message),
                container(space::horizontal())
                    .width(Fill)
                    .height(TAB_BAR)
                    .style(move |_| container::Style {
                        background: selected.then(|| d.color("amber").into()),
                        ..Default::default()
                    }),
            ]
            .width(width),
        );
    }
    column![
        strip,
        container(space::horizontal())
            .width(Fill)
            .height(1)
            .style(move |_| d.surface("line")),
    ]
    .into()
}

/// `.catalog-search`: a magnifier and a bare input in a bordered box.
pub fn search<'a>(
    d: Design,
    placeholder: &str,
    value: &str,
    on_input: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let input = super::controls::input(placeholder, value)
        .font(d.font())
        .size(d.px("base-font-size"))
        .line_height(iced::widget::text::LineHeight::Relative(SEARCH_LINE))
        .padding(0)
        .width(Fill)
        .style(|theme, status| iced::widget::text_input::Style {
            background: iced::Color::TRANSPARENT.into(),
            border: Border::default(),
            ..design::input(theme, status)
        })
        .on_input(on_input);
    container(
        container(
            row![
                txt(d, "⌕", d.px("base-font-size")).color(d.color("muted")),
                input
            ]
            .spacing(SEARCH_GAP)
            .align_y(iced::Center),
        )
        .padding(SEARCH_PADDING)
        .width(SEARCH_WIDTH)
        .style(move |_| container::Style {
            background: Some(d.color("bg").into()),
            border: Border {
                color: d.color("line"),
                width: 1.0,
                radius: SEARCH_RADIUS.into(),
            },
            ..Default::default()
        }),
    )
    .padding([TOOLBAR_PADDING, 0.0])
    .into()
}

/// One table cell.
pub enum Cell {
    /// `.catalog-name`: a bold name with an optional smaller line below.
    Name {
        title: String,
        sub: Option<String>,
        message: Message,
    },
    /// Plain text, marked with a blue ↳ when it is inherited.
    Text { value: String, inherited: bool },
    /// `.catalog-bucket-pill` when `info`, else `.catalog-count`.
    Pill { value: String, info: bool },
    /// `.catalog-open`: the › that opens the row's editor.
    Open { message: Message },
}

pub struct TableRow {
    pub cells: Vec<Cell>,
    pub selected: bool,
}

const INHERIT: &str = "↳ ";

fn content_width(d: Design, cell: &Cell) -> f32 {
    match cell {
        Cell::Name { title, sub, .. } => {
            let title = text_width(
                title,
                BUTTON_TEXT,
                button_font(iced::font::Weight::Semibold),
            );
            let sub = sub.as_deref().map_or(0.0, |sub| {
                text_width(sub, NAME_SUB_SIZE, button_font(iced::font::Weight::Normal))
                    .min(NAME_SUB_MAX)
            });
            title.max(sub)
        }
        Cell::Text { value, inherited } => {
            let marker = if *inherited {
                text_width(INHERIT, CELL_SIZE, d.font())
            } else {
                0.0
            };
            marker + text_width(value, CELL_SIZE, d.font())
        }
        Cell::Pill { value, .. } => {
            text_width(value, PILL_SIZE, d.font()) + 2.0 * PILL_PADDING[1] + 2.0
        }
        Cell::Open { .. } => OPEN_SIZE,
    }
}

/// Column widths as automatic table layout assigns them: each column's
/// max-content width, with any room left over shared in proportion to them.
pub fn auto_widths(max_content: &[f32], available: f32) -> Vec<f32> {
    let total: f32 = max_content.iter().sum();
    if total <= 0.0 || total >= available {
        return max_content.to_vec();
    }
    let scale = available / total;
    max_content.iter().map(|width| width * scale).collect()
}

/// Column widths as automatic table layout assigns them from each column's
/// min-content and max-content widths: max-content when that fits, otherwise
/// min-content plus a share of the room left in proportion to how much more
/// each column wants. The widths add up to more than `available` only when the
/// min-content widths already do.
pub fn table_widths(min_content: &[f32], max_content: &[f32], available: f32) -> Vec<f32> {
    let floor: f32 = min_content.iter().sum();
    if max_content.iter().sum::<f32>() <= available {
        return auto_widths(max_content, available);
    }
    if floor >= available {
        return min_content.to_vec();
    }
    let want: Vec<f32> = min_content
        .iter()
        .zip(max_content)
        .map(|(min, max)| (max - min).max(0.0))
        .collect();
    let scale = (available - floor) / want.iter().sum::<f32>();
    min_content
        .iter()
        .zip(&want)
        .map(|(min, want)| min + want * scale)
        .collect()
}

fn header_font(d: Design) -> Font {
    d.weight(iced::font::Weight::Bold)
}

fn pill<'a>(d: Design, value: String, info: bool) -> Element<'a, Message> {
    container(
        txt(d, value, PILL_SIZE)
            .color(d.color(if info { "info-text" } else { "slate" }))
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding(design::inside_border(PILL_PADDING, 1.0))
    .style(move |_| container::Style {
        background: Some(d.color(if info { "info-bg" } else { "panel-2" }).into()),
        border: Border {
            color: d.color(if info { "info-line" } else { "line" }),
            width: 1.0,
            radius: PILL_RADIUS.into(),
        },
        ..Default::default()
    })
    .into()
}

fn hover_blue(
    rest: &'static str,
) -> impl Fn(&iced::Theme, iced::widget::button::Status) -> iced::widget::button::Style {
    move |theme, status| {
        let d = Design::of(theme);
        let hot = matches!(
            status,
            iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
        );
        iced::widget::button::Style {
            text_color: d.color(if hot { "blue" } else { rest }),
            ..Default::default()
        }
    }
}

/// Which family a `.catalog-name` button draws in.
#[derive(Clone, Copy)]
pub enum NameFont {
    /// The browser's default button font, where the page does not set one.
    Button,
    /// The page font, inside `.set-page`, which makes buttons inherit it.
    Page,
}

/// `line-height: normal` for each family: its ascent, descent and gap.
const BUTTON_NORMAL_LINE: f32 = 1.149;
const PAGE_NORMAL_LINE: f32 = 1.32;

/// `.catalog-name`: a bold name over a smaller muted line, turning blue on hover.
pub fn name_button<'a>(
    d: Design,
    title: String,
    sub: Option<String>,
    message: Message,
    family: NameFont,
) -> Element<'a, Message> {
    let (font, ratio) = match family {
        NameFont::Button => (button_font(iced::font::Weight::Normal), BUTTON_NORMAL_LINE),
        NameFont::Page => (d.font(), PAGE_NORMAL_LINE),
    };
    let line = |size: f32| iced::widget::text::LineHeight::Absolute((size * ratio).round().into());
    let mut name = column![iced::widget::text(title)
        .size(BUTTON_TEXT)
        .font(Font {
            weight: iced::font::Weight::Semibold,
            ..font
        })
        .line_height(line(BUTTON_TEXT))
        .wrapping(iced::widget::text::Wrapping::None)]
    .spacing(NAME_SUB_GAP);
    if let Some(sub) = sub {
        name = name.push(
            txt(
                d,
                super::ellipsis::fit(&sub, NAME_SUB_SIZE, font, NAME_SUB_MAX),
                NAME_SUB_SIZE,
            )
            .font(font)
            .line_height(line(NAME_SUB_SIZE))
            .color(d.color("muted"))
            .wrapping(iced::widget::text::Wrapping::None),
        );
    }
    button(name)
        .padding(0)
        .style(hover_blue("bright"))
        .on_press(message)
        .into()
}

fn cell<'a>(d: Design, cell: Cell) -> Element<'a, Message> {
    let line = iced::widget::text::LineHeight::Relative(BUTTON_LINE);
    match cell {
        Cell::Name {
            title,
            sub,
            message,
        } => name_button(d, title, sub, message, NameFont::Button),
        Cell::Text { value, inherited } => {
            let mut spans = Vec::new();
            if inherited {
                spans.push(
                    iced::widget::text::Span::<'static, ()>::new(INHERIT).color(d.color("blue")),
                );
            }
            spans.push(iced::widget::text::Span::new(value).color(d.color("text")));
            iced::widget::rich_text(spans)
                .size(CELL_SIZE)
                .font(d.font())
                .line_height(iced::widget::text::LineHeight::Relative(1.5))
                .wrapping(iced::widget::text::Wrapping::None)
                .into()
        }
        Cell::Pill { value, info } => pill(d, value, info),
        Cell::Open { message } => button(
            container(
                iced::widget::text("›")
                    .size(OPEN_GLYPH)
                    .font(button_font(iced::font::Weight::Normal))
                    .line_height(line),
            )
            .center(Fill),
        )
        .width(OPEN_SIZE)
        .height(OPEN_SIZE)
        .padding(0)
        .style(hover_blue("muted"))
        .on_press(message)
        .into(),
    }
}

/// `.catalog-table-wrap` around the table: headers, then one line per row.
pub fn table<'a>(
    d: Design,
    headers: &[&str],
    rows: Vec<TableRow>,
    available: f32,
) -> Element<'a, Message> {
    let mut max_content: Vec<f32> = headers
        .iter()
        .map(|header| text_width(&header.to_uppercase(), HEAD_SIZE, header_font(d)))
        .collect();
    for row in &rows {
        for (index, cell) in row.cells.iter().enumerate() {
            max_content[index] = max_content[index].max(content_width(d, cell));
        }
    }
    let padded: Vec<f32> = max_content
        .iter()
        .map(|width| width + 2.0 * CELL_PADDING[1])
        .collect();
    let widths = auto_widths(&padded, available - 2.0);
    let head = Row::with_children(headers.iter().zip(&widths).map(|(header, width)| {
        container(
            txt(d, header.to_uppercase(), HEAD_SIZE)
                .font(header_font(d))
                .color(d.color("muted"))
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .padding(HEAD_PADDING)
        .width(*width)
        .height(HEAD_HEIGHT)
        .align_y(iced::Center)
        .into()
    }))
    .width(Length::Shrink);
    let mut body = column![container(head).style(move |_| d.surface("panel"))];
    for table_row in rows {
        let tall = table_row
            .cells
            .iter()
            .any(|cell| matches!(cell, Cell::Name { sub: Some(_), .. }));
        let height = if tall { ROW_TALL } else { ROW_SHORT } - 1.0;
        let selected = table_row.selected;
        let cells = table_row.cells.into_iter().zip(&widths).enumerate().map(
            |(index, (content, width))| {
                let top = matches!(content, Cell::Name { .. });
                let inner = container(cell(d, content))
                    .padding(CELL_PADDING)
                    .width(*width)
                    .height(height)
                    .align_y(if top {
                        iced::alignment::Vertical::Top
                    } else {
                        iced::alignment::Vertical::Center
                    });
                if index == 0 && selected {
                    iced::widget::stack![
                        inner,
                        container(space::horizontal())
                            .width(2)
                            .height(Fill)
                            .style(move |_| d.surface("blue")),
                    ]
                    .into()
                } else {
                    inner.into()
                }
            },
        );
        body = body
            .push(
                container(space::horizontal())
                    .width(Fill)
                    .height(1)
                    .style(move |_| d.surface("line-soft")),
            )
            .push(
                container(Row::with_children(cells.collect::<Vec<_>>())).style(move |_| {
                    container::Style {
                        background: selected.then(|| d.color("info-bg").into()),
                        ..Default::default()
                    }
                }),
            );
    }
    let total: f32 = widths.iter().sum();
    let table = container(body.width(total))
        .padding(1)
        .clip(true)
        .style(move |_| container::Style {
            background: Some(d.color("bg").into()),
            border: Border {
                color: d.color("line"),
                width: 1.0,
                radius: WRAP_RADIUS.into(),
            },
            ..Default::default()
        });
    if total + 2.0 <= available + 0.5 {
        table.width(Fill).into()
    } else {
        iced::widget::scrollable(table)
            .direction(iced::widget::scrollable::Direction::Horizontal(
                iced::widget::scrollable::Scrollbar::new()
                    .width(0)
                    .scroller_width(0),
            ))
            .into()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn spare_room_is_shared_in_proportion_to_max_content() {
        let widths = super::auto_widths(&[170.97, 116.0, 50.0], 400.0);
        let scale = widths[0] / 170.97;
        assert!((widths[1] / 116.0 - scale).abs() < 1e-4);
        assert!((widths.iter().sum::<f32>() - 400.0).abs() < 1e-3);
        assert_eq!(
            super::auto_widths(&[300.0, 200.0], 400.0),
            vec![300.0, 200.0]
        );
    }

    #[test]
    fn overflowing_columns_keep_their_min_content_and_share_the_rest() {
        let min = [100.0, 50.0, 80.0];
        let max = [400.0, 50.0, 180.0];
        assert_eq!(
            super::table_widths(&min, &max, 430.0),
            vec![250.0, 50.0, 130.0]
        );
        assert_eq!(super::table_widths(&min, &max, 200.0), min.to_vec());
        assert_eq!(
            super::table_widths(&min, &max, 630.0),
            super::auto_widths(&max, 630.0)
        );
    }
}
