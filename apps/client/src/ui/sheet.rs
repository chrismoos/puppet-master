//! The large modal that holds Settings and Approvals over the session view.

use super::{
    design::{self, Design},
    icons::Icon,
    shell::txt,
    state::Action,
};
use crate::{App, Message};
use iced::{
    widget::{button, column, container, mouse_area, opaque, row, space},
    Border, Element, Fill, Shadow, Size, Vector,
};

/// The share of the window the sheet takes on each axis once the window is
/// large enough that the floor no longer applies.
const FRACTION: f32 = 0.8;
const MIN_WIDTH: f32 = 1080.0;
const MIN_HEIGHT: f32 = 740.0;
/// Keeps forms from stretching across very wide displays.
const MAX_WIDTH: f32 = 1760.0;
/// The least scrim left showing around the sheet on each side.
const MARGIN: f32 = 48.0;
/// At or below this window width the sheet fills the window.
const FULL_WINDOW_WIDTH: f32 = 760.0;
const BAR_HEIGHT: f32 = 50.0;
const BAR_PADDING: [f32; 2] = [0.0, 12.0];
const BAR_LEADING: f32 = 18.0;
const BAR_GAP: f32 = 12.0;
const RADIUS: f32 = 12.0;
const BORDER: f32 = 1.0;
const SHADOW_BLUR: f32 = 64.0;
const SHADOW_DROP: f32 = 20.0;
const SHADOW_ALPHA: f32 = 0.45;
const CLOSE_SIZE: f32 = 28.0;

fn full_window(viewport: Size) -> bool {
    viewport.width <= FULL_WINDOW_WIDTH
}

/// The sheet's outer size inside a window of `viewport`.
pub fn size(viewport: Size) -> Size {
    if full_window(viewport) {
        return viewport;
    }
    Size::new(
        extent(viewport.width, MIN_WIDTH).min(MAX_WIDTH),
        extent(viewport.height, MIN_HEIGHT),
    )
}

fn extent(window: f32, floor: f32) -> f32 {
    (window * FRACTION)
        .max(floor)
        .min(window - 2.0 * MARGIN)
        .max(0.0)
}

/// The width a page inside the sheet lays itself out against, standing in for
/// the window width the page used when it filled the window.
pub fn page_width(app: &App) -> f32 {
    let outer = size(app.ui.viewport).width;
    if full_window(app.ui.viewport) {
        outer
    } else {
        outer - 2.0 * BORDER
    }
}

/// The sheet's title bar: a title, an optional muted note after it, optional
/// controls at the end, and the close button.
pub fn bar<'a>(
    app: &App,
    title: &'a str,
    note: Option<String>,
    trailing: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let radius = corner(app);
    let mut items = row![txt(d, title, 14.0)
        .font(d.weight(iced::font::Weight::Semibold))
        .color(d.color("bright"))]
    .spacing(BAR_GAP)
    .align_y(iced::Center)
    .height(Fill);
    if let Some(note) = note {
        items = items.push(txt(d, note, 13.0).color(d.color("dim")));
    }
    items = items.push(space::horizontal());
    if let Some(trailing) = trailing {
        items = items.push(trailing);
    }
    items = items.push(
        button(container(Icon::Close.svg(16.0, d.color("muted"))).center(Fill))
            .padding(0)
            .width(CLOSE_SIZE)
            .height(CLOSE_SIZE)
            .style(design::quiet)
            .on_press(Message::Ui(Action::Sessions)),
    );
    container(items)
        .padding(iced::Padding {
            top: BAR_PADDING[0],
            right: BAR_PADDING[1],
            bottom: BAR_PADDING[0],
            left: BAR_LEADING,
        })
        .height(BAR_HEIGHT)
        .width(Fill)
        .style(move |_| container::Style {
            border: Border {
                radius: iced::border::top(radius),
                ..Default::default()
            },
            ..d.surface("panel")
        })
        .into()
}

/// The radius a page's own background takes at the sheet's corners, so it
/// stays inside the sheet's rounded border.
pub fn corner(app: &App) -> f32 {
    if full_window(app.ui.viewport) {
        0.0
    } else {
        RADIUS - BORDER
    }
}

fn divider<'a>(d: Design) -> Element<'a, Message> {
    container(space::horizontal())
        .width(Fill)
        .height(1)
        .style(move |_| d.surface("line"))
        .into()
}

/// The scrim and the sheet holding `bar` above `body`, laid over the app.
pub fn layer<'a>(
    app: &'a App,
    bar: Element<'a, Message>,
    body: Element<'a, Message>,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let viewport = app.ui.viewport;
    let full = full_window(viewport);
    let outer = size(viewport);
    let card = container(column![bar, divider(d), body].height(Fill))
        .width(outer.width)
        .height(outer.height)
        .padding(if full { 0.0 } else { BORDER })
        .clip(true)
        .id(super::controls::SHEET_SCOPE)
        .style(move |_| container::Style {
            background: Some(d.color("bg").into()),
            text_color: Some(d.color("text")),
            border: if full {
                Border::default()
            } else {
                Border {
                    color: d.color_or("line-strong", "line"),
                    width: BORDER,
                    radius: RADIUS.into(),
                }
            },
            shadow: if full {
                Shadow::default()
            } else {
                Shadow {
                    color: iced::Color::from_rgba(0.0, 0.0, 0.0, SHADOW_ALPHA),
                    offset: Vector::new(0.0, SHADOW_DROP),
                    blur_radius: SHADOW_BLUR,
                }
            },
            ..Default::default()
        });
    let scrim = mouse_area(
        container(space::horizontal())
            .width(Fill)
            .height(Fill)
            .style(move |_| container::Style {
                background: Some(d.color("scrim").into()),
                ..Default::default()
            }),
    )
    .on_press(Message::Ui(Action::Sessions));
    iced::widget::stack![scrim, container(opaque(card)).center(Fill)].into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sheet_leaves_a_margin_until_the_window_is_narrow() {
        assert_eq!(
            size(Size::new(1000.0, 700.0)),
            Size::new(1000.0 - 2.0 * MARGIN, 700.0 - 2.0 * MARGIN)
        );
        assert_eq!(
            size(Size::new(1280.0, 800.0)),
            Size::new(MIN_WIDTH, 800.0 - 2.0 * MARGIN)
        );
        let phone = Size::new(FULL_WINDOW_WIDTH, 900.0);
        assert_eq!(size(phone), phone);
    }

    #[test]
    fn the_sheet_takes_most_of_a_large_window() {
        assert_eq!(
            size(Size::new(1920.0, 1200.0)),
            Size::new(1920.0 * FRACTION, 1200.0 * FRACTION)
        );
        assert_eq!(size(Size::new(3440.0, 1440.0)).width, MAX_WIDTH);
    }
}
