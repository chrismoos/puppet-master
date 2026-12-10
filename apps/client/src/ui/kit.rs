//! The dashboard's shared settings building blocks, the `ui-*` and
//! `set-page-*` classes: a page head, titled sections of bordered lists,
//! rows with a control on the right, switches and steppers.

use super::controls::button;
use super::design::{self, Design};
use super::shell::txt;
use crate::Message;
use iced::widget::{column, container, row, space, Column};
use iced::{Border, Color, Element, Fill, Length};

const BODY_LINE: f32 = 1.5;
const PAGE_HEAD_GAP: f32 = 20.0;
const PAGE_HEAD_MARGIN: f32 = 22.0;
const PAGE_TITLE_LINE: f32 = 1.3;
const PAGE_DESCRIPTION_GAP: f32 = 3.0;
/// `.set-page-head p` is capped at 80ch of 13px text.
const PAGE_DESCRIPTION_CHARS: f32 = 80.0;
const SECTION_GAP: f32 = 26.0;
const SECTION_HEAD_GAP: f32 = 12.0;
const SECTION_HEAD_MARGIN: f32 = 8.0;
const SECTION_TITLE_SIZE: f32 = 13.0;
const SECTION_NOTE_SIZE: f32 = 12.0;
const ROW_GAP: f32 = 18.0;
const ROW_TITLE_SIZE: f32 = 13.0;
const ROW_DESCRIPTION_SIZE: f32 = 12.0;
/// `.ui-row .desc` is capped at 70ch of 12px text.
const ROW_DESCRIPTION_CHARS: f32 = 70.0;
const KEY_SIZE: f32 = 11.0;
const MODIFIED_BAR: f32 = 2.0;
const SWITCH_WIDTH: f32 = 36.0;
const SWITCH_HEIGHT: f32 = 20.0;
const SWITCH_KNOB: f32 = 14.0;
const SWITCH_INSET: f32 = 2.0;
const STEPPER_BUTTON: [f32; 2] = [26.0, 28.0];
const STEPPER_FIELD_WIDTH: f32 = 46.0;
const STEPPER_GAP: f32 = 8.0;
/// `.ui-w-sm` and `.ui-w-md` field widths.
pub const FIELD_SMALL: f32 = 220.0;
pub const FIELD_MEDIUM: f32 = 320.0;

/// `.set-page-head`: the page title and description, with actions at the right.
pub fn page_head<'a>(
    d: Design,
    title: &str,
    description: impl Into<Element<'a, Message>>,
    actions: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let text = column![
        txt(d, title.to_owned(), d.px("page-title-size"))
            .font(d.weight(iced::font::Weight::Semibold))
            .line_height(iced::widget::text::LineHeight::Relative(PAGE_TITLE_LINE))
            .color(d.color("bright")),
        container(description)
            .padding(iced::Padding {
                top: PAGE_DESCRIPTION_GAP,
                ..Default::default()
            })
            .max_width(d.ch(d.px("base-font-size")) * PAGE_DESCRIPTION_CHARS),
    ]
    .width(Fill);
    let mut head = row![text]
        .spacing(PAGE_HEAD_GAP)
        .align_y(iced::alignment::Vertical::Bottom);
    if let Some(actions) = actions {
        head = head.push(actions);
    }
    container(head)
        .padding(iced::Padding {
            bottom: PAGE_HEAD_MARGIN,
            ..Default::default()
        })
        .into()
}

/// Muted page description text.
pub fn description<'a>(d: Design, text: impl Into<String>) -> Element<'a, Message> {
    txt(d, text.into(), d.px("base-font-size"))
        .line_height(iced::widget::text::LineHeight::Relative(BODY_LINE))
        .color(d.color("muted"))
        .into()
}

/// `.ui-list`'s fill and border, from the theme's list tokens.
pub fn list_style(d: Design) -> container::Style {
    container::Style {
        background: Some(d.color_or("list-bg", "panel").into()),
        border: Border {
            color: d.color_or("card-line", "line"),
            width: if d.value("list-border-width").is_empty() {
                1.0
            } else {
                d.px("list-border-width")
            },
            radius: if d.value("list-radius").is_empty() {
                6.0
            } else {
                d.px("list-radius")
            }
            .into(),
        },
        ..Default::default()
    }
}

/// `.ui-list`: rows separated by `--line-soft` rules inside the list border.
pub fn list<'a>(d: Design, rows: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let style = list_style(d);
    let mut items = Column::new();
    for (index, item) in rows.into_iter().enumerate() {
        if index > 0 {
            items = items.push(
                container(space::horizontal())
                    .width(Fill)
                    .height(1)
                    .style(move |_| d.surface("line-soft")),
            );
        }
        items = items.push(item);
    }
    container(items)
        .padding(style.border.width)
        .width(Fill)
        .clip(true)
        .style(move |_| style)
        .into()
}

/// `.ui-sect`: a heading with an optional note, above its list.
pub fn section<'a>(
    d: Design,
    title: &str,
    note: Option<&str>,
    body: Element<'a, Message>,
    first: bool,
) -> Element<'a, Message> {
    let mut head = row![txt(d, title.to_owned(), SECTION_TITLE_SIZE)
        .font(d.weight(iced::font::Weight::Semibold))
        .line_height(iced::widget::text::LineHeight::Relative(BODY_LINE))
        .color(d.color("bright"))]
    .spacing(SECTION_HEAD_GAP)
    .align_y(iced::alignment::Vertical::Bottom);
    if let Some(note) = note {
        head = head.push(
            txt(d, note.to_owned(), SECTION_NOTE_SIZE)
                .line_height(iced::widget::text::LineHeight::Relative(BODY_LINE))
                .color(d.color("muted")),
        );
    }
    column![
        container(head).padding(iced::Padding {
            bottom: SECTION_HEAD_MARGIN,
            ..Default::default()
        }),
        body
    ]
    .padding(iced::Padding {
        top: if first { 0.0 } else { SECTION_GAP },
        ..Default::default()
    })
    .into()
}

/// The left side of a `.ui-row`: title, description and a key line.
pub fn row_main<'a>(
    d: Design,
    title: impl Into<String>,
    description: impl Into<String>,
    key: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut main = column![
        txt(d, title.into(), ROW_TITLE_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(BODY_LINE))
            .color(d.color("bright")),
        container(
            txt(d, description.into(), ROW_DESCRIPTION_SIZE)
                .line_height(iced::widget::text::LineHeight::Relative(BODY_LINE))
                .color(d.color("muted"))
        )
        .padding(iced::Padding {
            top: 1.0,
            ..Default::default()
        })
        .max_width(d.ch(ROW_DESCRIPTION_SIZE) * ROW_DESCRIPTION_CHARS),
    ]
    .width(Fill);
    if let Some(key) = key {
        main = main.push(key);
    }
    main.into()
}

/// `.ui-row`: content on the left, its control on the right, with an amber
/// bar at the left edge when the setting differs from its default.
pub fn list_row<'a>(
    d: Design,
    main: Element<'a, Message>,
    control: Element<'a, Message>,
    modified: bool,
) -> Element<'a, Message> {
    let content = container(
        iced::widget::row![main, control]
            .spacing(ROW_GAP)
            .align_y(iced::Center),
    )
    .padding(d.padding("row-pad"))
    .width(Fill);
    if !modified {
        return content.into();
    }
    iced::widget::stack![
        content,
        container(space::horizontal())
            .width(MODIFIED_BAR)
            .height(Fill)
            .style(move |_| d.surface("amber")),
    ]
    .into()
}

/// A `.ui-key` button: dim text that turns blue on hover.
pub fn key_button<'a>(
    d: Design,
    label: impl Into<String>,
    message: Message,
) -> Element<'a, Message> {
    button(
        txt(d, label.into(), KEY_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(BODY_LINE)),
    )
    .padding(0)
    .style(move |_, status| iced::widget::button::Style {
        text_color: d.color(
            if matches!(
                status,
                iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
            ) {
                "blue"
            } else {
                "dim"
            },
        ),
        ..Default::default()
    })
    .on_press(message)
    .into()
}

/// `.ui-switch`: a 36 by 20 track whose knob slides right when on.
pub fn switch<'a>(d: Design, on: bool, message: Option<Message>) -> Element<'a, Message> {
    let knob = container(space::horizontal())
        .width(SWITCH_KNOB)
        .height(SWITCH_KNOB)
        .style(move |_| container::Style {
            background: Some(d.color(if on { "accent-ink" } else { "muted" }).into()),
            border: Border {
                radius: (SWITCH_KNOB / 2.0).into(),
                ..Default::default()
            },
            ..Default::default()
        });
    let travel = SWITCH_WIDTH - 2.0 * (SWITCH_INSET + 1.0) - SWITCH_KNOB;
    let track = container(knob)
        .width(SWITCH_WIDTH)
        .height(SWITCH_HEIGHT)
        .padding(iced::Padding {
            top: SWITCH_INSET + 1.0,
            left: SWITCH_INSET + 1.0 + if on { travel } else { 0.0 },
            ..Default::default()
        })
        .style(move |_| container::Style {
            background: Some(d.color(if on { "blue" } else { "panel-3" }).into()),
            border: Border {
                color: d.color(if on { "blue" } else { "line-strong" }),
                width: 1.0,
                radius: (SWITCH_HEIGHT / 2.0).into(),
            },
            ..Default::default()
        });
    button(track)
        .padding(0)
        .style(|_, _| iced::widget::button::Style::default())
        .on_press_maybe(message)
        .into()
}

fn stepper_button<'a>(
    d: Design,
    glyph: &'static str,
    message: Option<Message>,
) -> Element<'a, Message> {
    button(container(txt(d, glyph, d.px("base-font-size"))).center(Fill))
        .width(STEPPER_BUTTON[0])
        .height(STEPPER_BUTTON[1])
        .padding(0)
        .style(move |_, status| {
            let hot = matches!(
                status,
                iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
            );
            iced::widget::button::Style {
                background: hot.then(|| d.color("panel-2").into()),
                text_color: d.color(if hot { "bright" } else { "muted" }),
                ..Default::default()
            }
        })
        .on_press_maybe(message)
        .into()
}

/// The `.ui-stepper` field's style: borderless inside the box, bold and centered.
pub fn stepper_field(
    theme: &iced::Theme,
    status: iced::widget::text_input::Status,
) -> iced::widget::text_input::Style {
    let d = Design::of(theme);
    let focused = matches!(status, iced::widget::text_input::Status::Focused { .. });
    iced::widget::text_input::Style {
        background: if focused {
            d.color("selected-tint").into()
        } else {
            Color::TRANSPARENT.into()
        },
        border: Border::default(),
        icon: d.color("muted"),
        placeholder: d.color("dim"),
        value: d.color("bright"),
        selection: d.color("blue"),
    }
}

/// `.ui-stepper`: − field + inside a bordered box, then the unit.
pub fn stepper<'a>(
    d: Design,
    field: Element<'a, Message>,
    decrease: Option<Message>,
    increase: Option<Message>,
    unit: &str,
) -> Element<'a, Message> {
    let rule = || {
        container(space::horizontal())
            .width(1)
            .height(STEPPER_BUTTON[1])
            .style(move |_| d.surface("line"))
    };
    let field = container(field)
        .width(STEPPER_FIELD_WIDTH)
        .height(STEPPER_BUTTON[1]);
    let boxed = container(row![
        stepper_button(d, "−", decrease),
        rule(),
        field,
        rule(),
        stepper_button(d, "+", increase),
    ])
    .padding(1)
    .clip(true)
    .style(move |_| container::Style {
        background: Some(d.color("panel-3").into()),
        border: Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-input").into(),
        },
        ..Default::default()
    });
    let mut line = row![boxed].spacing(STEPPER_GAP).align_y(iced::Center);
    if !unit.is_empty() {
        line = line.push(txt(d, unit.to_owned(), SECTION_NOTE_SIZE).color(d.color("muted")));
    }
    line.into()
}

/// `.ui-empty`: a dashed box with a bold line, a note and actions.
pub fn empty<'a>(
    d: Design,
    title: &str,
    note: &str,
    actions: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    const EMPTY_PADDING: f32 = 22.0;
    const EMPTY_GAP: f32 = 4.0;
    const NOTE_CHARS: f32 = 62.0;
    let size = d.px("base-font-size");
    let mut body = column![
        txt(d, title.to_owned(), size)
            .font(d.weight(iced::font::Weight::Semibold))
            .line_height(iced::widget::text::LineHeight::Relative(BODY_LINE))
            .color(d.color("bright")),
        container(
            txt(d, note.to_owned(), size)
                .line_height(iced::widget::text::LineHeight::Relative(BODY_LINE))
                .color(d.color("muted"))
        )
        .max_width(d.ch(size) * NOTE_CHARS),
    ]
    .spacing(EMPTY_GAP);
    if !actions.is_empty() {
        body = body.push(iced::widget::Row::with_children(actions).spacing(8));
    }
    let radius = if d.value("radius-card").is_empty() {
        6.0
    } else {
        d.px("radius-card")
    };
    super::dashed::dashed(
        container(body).padding(EMPTY_PADDING).width(Fill),
        d.color("line-strong"),
        1.0,
    )
    .radius(radius)
    .into()
}

/// A field `width` wide, or the remaining width when narrower.
pub fn sized<'a>(element: impl Into<Element<'a, Message>>, width: f32) -> Element<'a, Message> {
    container(element).width(Length::Fixed(width)).into()
}

/// The `.ui-input` style with the dashboard's 2px focus halo.
pub fn input_style(
    theme: &iced::Theme,
    status: iced::widget::text_input::Status,
) -> iced::widget::text_input::Style {
    let d = Design::of(theme);
    let mut style = design::input(theme, status);
    if matches!(status, iced::widget::text_input::Status::Hovered) {
        style.border.color = d.color("line-strong");
    }
    style
}

/// `.ui-field`: a 12px label above its control, with an optional hint below.
pub fn field<'a>(
    d: Design,
    label: &str,
    control: impl Into<Element<'a, Message>>,
    hint: Option<&str>,
) -> Element<'a, Message> {
    const FIELD_GAP: f32 = 5.0;
    const LABEL_SIZE: f32 = 12.0;
    let mut field = column![
        txt(d, label.to_owned(), LABEL_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(BODY_LINE))
            .color(d.color("text")),
        control.into(),
    ]
    .spacing(FIELD_GAP);
    if let Some(hint) = hint {
        field = field.push(hint_text(d, hint));
    }
    field.into()
}

/// `.ui-hint`: muted 12px guidance, capped at 68ch.
pub fn hint_text<'a>(d: Design, text: &str) -> Element<'a, Message> {
    const HINT_SIZE: f32 = 12.0;
    const HINT_CHARS: f32 = 68.0;
    container(
        txt(d, text.to_owned(), HINT_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(BODY_LINE))
            .color(d.color("muted")),
    )
    .max_width(d.ch(HINT_SIZE) * HINT_CHARS)
    .into()
}

/// `.ui-form-card`: a titled header, a padded body of fields spaced 14px
/// apart, and a shaded footer of actions.
pub fn form_card<'a>(
    d: Design,
    title: Option<&str>,
    fields: Vec<Element<'a, Message>>,
    footer: Vec<Element<'a, Message>>,
    max_width: f32,
) -> Element<'a, Message> {
    const HEADER_PADDING: [f32; 2] = [12.0, 16.0];
    const BODY_PADDING: f32 = 16.0;
    const FIELD_SPACING: f32 = 14.0;
    const FOOTER_PADDING: [f32; 2] = [10.0, 16.0];
    const FOOTER_GAP: f32 = 8.0;
    let rule = || {
        container(space::horizontal())
            .width(Fill)
            .height(1)
            .style(move |_| d.surface("line-soft"))
    };
    let radius = if d.value("radius-card").is_empty() {
        6.0
    } else {
        d.px("radius-card")
    };
    let mut card = column![];
    if let Some(title) = title {
        card = card
            .push(
                container(
                    txt(d, title.to_owned(), SECTION_TITLE_SIZE)
                        .font(d.weight(iced::font::Weight::Semibold))
                        .line_height(iced::widget::text::LineHeight::Relative(BODY_LINE))
                        .color(d.color("bright")),
                )
                .padding(HEADER_PADDING)
                .width(Fill),
            )
            .push(rule());
    }
    let body = container(Column::with_children(fields).spacing(FIELD_SPACING))
        .padding(BODY_PADDING)
        .width(Fill);
    let footer = container(
        iced::widget::Row::with_children(footer)
            .spacing(FOOTER_GAP)
            .align_y(iced::Center),
    )
    .padding(FOOTER_PADDING)
    .width(Fill)
    .style(move |_| container::Style {
        background: Some(d.color_or("card-foot-bg", "panel-3").into()),
        border: Border {
            radius: iced::border::Radius::default()
                .bottom_left(radius - 1.0)
                .bottom_right(radius - 1.0),
            ..Default::default()
        },
        ..Default::default()
    });
    container(card.push(body).push(rule()).push(footer))
        .padding(1)
        .max_width(max_width)
        .style(move |_| container::Style {
            background: Some(d.color("panel").into()),
            border: Border {
                color: d.color_or("card-line", "line"),
                width: 1.0,
                radius: radius.into(),
            },
            ..Default::default()
        })
        .into()
}

/// A `.ui-input` text field bound to a form value.
pub fn input<'a>(
    d: Design,
    placeholder: &str,
    value: &str,
    secret: bool,
    on_input: impl Fn(String) -> Message + 'a,
) -> super::controls::Input<'a> {
    super::controls::input(placeholder, value)
        .secure(secret)
        .font(d.font())
        .size(d.px("base-font-size"))
        .line_height(iced::widget::text::LineHeight::Relative(BODY_LINE))
        .padding(d.control_padding())
        .style(input_style)
        .width(Fill)
        .on_input(on_input)
}

/// `.ui-badge` tones.
#[derive(Clone, Copy)]
pub enum Tone {
    Ok,
    Warn,
}

/// `.ui-badge`: a small bordered label in the theme's badge type.
pub fn badge<'a>(d: Design, label: &str, tone: Tone) -> Element<'a, Message> {
    const BADGE_PADDING: [f32; 2] = [1.0, 7.0];
    let (text, line, fill) = match tone {
        Tone::Ok => ("green", "ok-line", Some("ok-bg")),
        Tone::Warn => ("amber", "warn-line", Some("warn-bg")),
    };
    let size = d.px("badge-size");
    let label = if d.value("badge-transform").trim() == "uppercase" {
        label.to_uppercase()
    } else {
        label.to_owned()
    };
    let radius = if d.value("radius-badge").is_empty() {
        3.0
    } else {
        d.px("radius-badge")
    };
    container(
        txt(d, label, size)
            .font(d.font())
            .line_height(iced::widget::text::LineHeight::Relative(BODY_LINE))
            .color(d.color(text))
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding(design::inside_border(BADGE_PADDING, 1.0))
    .style(move |_| container::Style {
        background: fill.map(|fill| d.color(fill).into()),
        border: Border {
            color: d.color(line),
            width: 1.0,
            radius: radius.into(),
        },
        ..Default::default()
    })
    .into()
}

/// Chromium's own control marks, which the dashboard leaves unstyled.
#[derive(Clone, Copy)]
pub enum NativeGlyph {
    Chevron,
    Grip,
    DisclosureClosed,
    DisclosureOpen,
}
/// A `summary` label starts 14px after its marker's left edge.
pub const DISCLOSURE_GAP: f32 = 6.0;
pub const CHEVRON_INSET: f32 = 4.0;
pub const GRIP_INSET: f32 = 2.0;

pub fn native_glyph<'a>(d: Design, glyph: NativeGlyph) -> Element<'a, Message> {
    let (width, height, body, color) = match glyph {
        NativeGlyph::Chevron => (
            10.0,
            8.0,
            "<path d='M1 1.5L5 5.5L9 1.5' stroke-width='2'/>",
            d.color("bright"),
        ),
        NativeGlyph::DisclosureClosed => (
            8.0,
            8.0,
            "<path d='M0 0L7.5 4L0 8Z' fill='currentColor' stroke='none'/>",
            d.color("text"),
        ),
        NativeGlyph::DisclosureOpen => (
            8.0,
            8.0,
            "<path d='M0 0.5L8 0.5L4 8Z' fill='currentColor' stroke='none'/>",
            d.color("text"),
        ),
        NativeGlyph::Grip => (
            8.0,
            8.0,
            "<path d='M0.5 7.5L6.5 1.5M4.5 7.5L6.5 5.5' stroke-width='1'/>",
            if d.dark {
                iced::Color::from_rgb8(0x9a, 0x9a, 0x9a)
            } else {
                iced::Color::from_rgb8(0x61, 0x62, 0x63)
            },
        ),
    };
    let rgb = color.into_rgba8();
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {width} {height}' fill='none' color='rgb({0},{1},{2})' stroke='rgb({0},{1},{2})'>{body}</svg>",
        rgb[0], rgb[1], rgb[2]
    );
    iced::widget::svg(iced::widget::svg::Handle::from_memory(svg.into_bytes()))
        .width(width)
        .height(height)
        .into()
}

/// A full-width select in `style`, with Chromium's chevron in place of iced's arrow.
pub fn native_select<'a>(
    list: super::select::PickList<'a, super::spawn::Choice>,
    d: Design,
) -> Element<'a, Message> {
    iced::widget::stack![
        list.handle(iced::widget::pick_list::Handle::None),
        container(native_glyph(d, NativeGlyph::Chevron))
            .width(Fill)
            .height(Fill)
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::Center)
            .padding(iced::Padding {
                right: CHEVRON_INSET,
                ..Default::default()
            }),
    ]
    .into()
}
