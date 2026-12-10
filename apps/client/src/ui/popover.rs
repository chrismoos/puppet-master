//! The dashboard's `.popover-menu`: a framed column of `.popover-item` rows,
//! separators and group labels, shared by every context and dropdown menu.

use super::controls::button;
use super::design::{self, Design};
use super::shell::txt;
use crate::Message;
use iced::widget::{column, container, space};
use iced::{Border, Color, Element, Fill};

const ITEM_PADDING: [u16; 2] = [6, 8];
const ITEM_SIZE: f32 = 12.0;
const ITEM_LINE: f32 = 18.0;
const MENU_PADDING: f32 = 4.0;
const MENU_GAP: f32 = 1.0;
const SEPARATOR_MARGIN: f32 = 4.0;
/// `.popover-menu` min-width.
pub const MENU_MIN_WIDTH: f32 = 208.0;

pub enum Entry {
    Item(String, Option<Box<Message>>),
    Separator,
}

/// One item's height: its padding around an 18px line.
pub const ITEM_HEIGHT: f32 = ITEM_LINE + 12.0;

/// The menu's outer height for these entries.
pub fn height(entries: &[Entry]) -> f32 {
    let rows: f32 = entries
        .iter()
        .map(|entry| match entry {
            Entry::Separator => 1.0 + SEPARATOR_MARGIN * 2.0,
            _ => ITEM_HEIGHT,
        })
        .sum();
    rows + MENU_GAP * entries.len().saturating_sub(1) as f32 + (MENU_PADDING + 1.0) * 2.0
}

/// `.popover-group-label`: a small tracked label above a group of items.
pub fn group_label<'a>(d: Design, label: &str) -> Element<'a, Message> {
    const GROUP_LABEL_SIZE: f32 = 10.0;
    container(
        txt(d, d.sentence(&d.label(label)), GROUP_LABEL_SIZE)
            .font(d.font())
            .color(d.color("muted")),
    )
    .padding([2, 8])
    .into()
}

/// `.popover-hint`: muted guidance under a group.
pub fn hint<'a>(d: Design, text: &str) -> Element<'a, Message> {
    const HINT_SIZE: f32 = 10.0;
    container(txt(d, d.sentence(text), HINT_SIZE).color(d.color("muted")))
        .padding(iced::Padding {
            top: 2.0,
            right: 8.0,
            bottom: 4.0,
            left: 8.0,
        })
        .into()
}

/// `.popover-item.popover-radio`: a dot that reads ● when chosen, then the label.
pub fn radio<'a>(d: Design, label: String, active: bool, message: Message) -> Element<'a, Message> {
    radio_item(d, label, active, message, false)
}

/// A radio item, drawn as `.popover-item-danger` when `danger`.
pub fn radio_item<'a>(
    d: Design,
    label: String,
    active: bool,
    message: Message,
    danger: bool,
) -> Element<'a, Message> {
    const DOT_SIZE: f32 = 10.0;
    button(
        iced::widget::row![
            txt(d, if active { "●" } else { "○" }, DOT_SIZE)
                .width(DOT_SIZE)
                .color(d.color(if active { "blue" } else { "muted" })),
            txt(d, label, ITEM_SIZE)
                .line_height(iced::widget::text::LineHeight::Absolute(ITEM_LINE.into()))
                .style(move |theme: &iced::Theme| iced::widget::text::Style {
                    color: (active && !danger).then(|| Design::of(theme).color("bright")),
                }),
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .padding(ITEM_PADDING)
    .width(Fill)
    .style(move |theme, status| item_style(theme, status, danger))
    .on_press(message)
    .into()
}

/// `.popover-sep`.
pub fn separator<'a>(d: Design) -> Element<'a, Message> {
    container(
        container(space::horizontal())
            .height(1)
            .width(Fill)
            .style(move |_| d.surface("line")),
    )
    .padding([SEPARATOR_MARGIN, 0.0])
    .into()
}

pub fn menu<'a>(d: Design, width: f32, entries: Vec<Entry>) -> Element<'a, Message> {
    let mut list = column![].spacing(MENU_GAP);
    for entry in entries {
        list = list.push(match entry {
            Entry::Item(label, message) => item(d, label, message.map(|message| *message), false),
            Entry::Separator => container(
                container(space::horizontal())
                    .height(1)
                    .width(Fill)
                    .style(move |_| d.surface("line")),
            )
            .padding([SEPARATOR_MARGIN, 0.0])
            .into(),
        });
    }
    frame(d, width, list)
}

/// The `.popover-menu` box around any content.
pub fn frame<'a>(
    d: Design,
    width: f32,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(content)
        .width(width)
        .padding(design::inside_border(MENU_PADDING, 1.0))
        .style(move |_| container::Style {
            background: Some(d.color("panel-2").into()),
            border: Border {
                color: d.color("line"),
                width: 1.0,
                radius: d.px("radius-menu").into(),
            },
            shadow: d.shadow("shadow-md"),
            ..Default::default()
        })
        .into()
}

pub fn item<'a>(
    d: Design,
    label: String,
    message: Option<Message>,
    danger: bool,
) -> Element<'a, Message> {
    button(
        txt(d, label, ITEM_SIZE)
            .line_height(iced::widget::text::LineHeight::Absolute(ITEM_LINE.into())),
    )
    .padding(ITEM_PADDING)
    .width(Fill)
    .style(move |theme, status| item_style(theme, status, danger))
    .on_press_maybe(message)
    .into()
}

/// `.popover-item` and `.popover-item-danger`.
pub fn item_style(
    theme: &iced::Theme,
    status: iced::widget::button::Status,
    danger: bool,
) -> iced::widget::button::Style {
    use iced::widget::button::Status;
    let d = Design::of(theme);
    let hovered = matches!(status, Status::Hovered | Status::Pressed);
    let (background, text) = match (danger, hovered) {
        (false, false) => (None, d.color("text")),
        (false, true) => (Some(d.color("panel")), d.color("bright")),
        (true, false) => (None, d.color("red")),
        (true, true) => (Some(design::mix(d.color("red"), 12.0)), d.color("red")),
    };
    iced::widget::button::Style {
        background: background.map(Into::into),
        text_color: if status == Status::Disabled {
            Color { a: 0.4, ..text }
        } else {
            text
        },
        border: Border {
            radius: d.px("radius-item").into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pane_menu_with_a_separator_is_the_dashboard_height() {
        let entries = [
            Entry::Item("a".into(), None),
            Entry::Item("b".into(), None),
            Entry::Separator,
            Entry::Item("c".into(), None),
        ];
        assert_eq!(height(&entries[..2]), 71.0);
        assert_eq!(height(&entries), 71.0 + 9.0 + 1.0 + 30.0 + 1.0);
    }
}
