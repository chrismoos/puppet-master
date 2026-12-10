//! The dashboard's `.modal`: a titled card on a scrim, held near the top of
//! the window, whose fields scroll while the actions row stays in reach.

use super::design::Design;
use super::shell::txt;
use crate::Message;
use iced::widget::{column, container, row, scrollable, space};
use iced::{Border, Element, Fill, Length};

/// `.modal` width.
pub const WIDTH: f32 = 460.0;
const PADDING: f32 = 20.0;
const GAP: f32 = 12.0;
const ACTIONS_MARGIN: f32 = 8.0;
const ACTIONS_GAP: f32 = 8.0;
const TITLE_SIZE: f32 = 13.0;
/// `.modal-backdrop` padding: `min(10dvh, 48px) 16px 16px`.
const BACKDROP_TOP_SHARE: f32 = 0.1;
const BACKDROP_TOP_MAX: f32 = 48.0;
const BACKDROP_EDGE: f32 = 16.0;

/// The backdrop's top padding for a window `height` tall.
pub fn top_inset(height: f32) -> f32 {
    (height * BACKDROP_TOP_SHARE).min(BACKDROP_TOP_MAX)
}

/// `.modal-title`.
pub fn title<'a>(d: Design, text: &str) -> Element<'a, Message> {
    txt(d, d.sentence(&d.label(text)), TITLE_SIZE)
        .font(d.weight(iced::font::Weight::Bold))
        .color(d.color("bright"))
        .into()
}

/// The card, placed inside a window of `viewport`, holding `fields` above `actions`.
pub fn frame<'a>(
    d: Design,
    viewport: iced::Size,
    fields: Vec<Element<'a, Message>>,
    actions: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let top = top_inset(viewport.height);
    let width = WIDTH.min(viewport.width - 2.0 * BACKDROP_EDGE);
    let max_height = (viewport.height - top - BACKDROP_EDGE).max(0.0);
    let body = column(fields).spacing(GAP).padding(iced::Padding {
        top: PADDING,
        right: PADDING,
        bottom: 0.0,
        left: PADDING,
    });
    let actions = row(std::iter::once(Element::from(space::horizontal())).chain(actions))
        .spacing(ACTIONS_GAP)
        .align_y(iced::Center)
        .padding(iced::Padding {
            top: GAP + ACTIONS_MARGIN,
            right: PADDING,
            bottom: PADDING,
            left: PADDING,
        });
    let card = container(column![
        scrollable(body)
            .height(Length::Shrink)
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new().width(0).scroller_width(0)
            )),
        actions
    ])
    .width(width)
    .max_height(max_height)
    .padding(1)
    .style(move |_| container::Style {
        background: Some(d.color("panel").into()),
        border: Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-box").into(),
        },
        text_color: Some(d.color("text")),
        ..Default::default()
    });
    container(card)
        .width(Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .padding(iced::Padding {
            top,
            right: BACKDROP_EDGE,
            bottom: BACKDROP_EDGE,
            left: BACKDROP_EDGE,
        })
        .into()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_backdrop_holds_the_card_a_tenth_down_capped_at_48px() {
        assert_eq!(super::top_inset(800.0), 48.0);
        assert_eq!(super::top_inset(300.0), 30.0);
    }
}
