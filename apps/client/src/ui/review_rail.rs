use crate::Message;
use iced::{
    advanced::{layout, mouse, renderer, widget::Tree, Clipboard, Layout, Shell, Widget},
    Element, Event, Length, Rectangle, Renderer, Size, Theme,
};

const FILE: &str = "client-review-rail-width";
const KEY: &str = "pm.reviewRailWidth";
const MIN: f32 = 160.0;
const MAX: f32 = 620.0;
const DEFAULT: f32 = 240.0;
pub const HANDLE: f32 = 6.0;
pub const COLLAPSED: f32 = 26.0;

fn normalize(width: f32) -> f32 {
    if width.is_finite() {
        width.round().clamp(MIN, MAX)
    } else {
        DEFAULT
    }
}

pub fn load() -> f32 {
    normalize(
        super::local_preferences::read(FILE, KEY)
            .and_then(|width| width.parse().ok())
            .unwrap_or(DEFAULT),
    )
}

pub fn save(width: f32) {
    super::local_preferences::write(FILE, KEY, &normalize(width).to_string());
}

pub struct Drag {
    start_x: f32,
    start_width: f32,
}

impl Drag {
    pub fn new(start_x: f32, start_width: f32) -> Self {
        Self {
            start_x,
            start_width,
        }
    }

    pub fn width_at(&self, x: f32) -> f32 {
        normalize(self.start_width + (x - self.start_x))
    }
}

pub fn handle() -> Element<'static, Message> {
    Element::new(Handle)
}

struct Handle;

impl Widget<Message, Theme, Renderer> for Handle {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(HANDLE), Length::Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(Length::Fixed(HANDLE), Length::Fill, Size::ZERO))
    }

    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        ) {
            if let Some(point) = cursor
                .position_over(layout.bounds())
                .filter(|p| viewport.contains(*p))
            {
                shell.publish(Message::BeginReviewRailResize(point.x));
                shell.capture_event();
            }
        }
    }

    fn draw(
        &self,
        _: &Tree,
        _: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
    }

    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::ResizingHorizontally
        } else {
            mouse::Interaction::None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rail_drag_preserves_the_grip_and_clamps_to_dashboard_limits() {
        let drag = Drag::new(540.0, DEFAULT);
        assert_eq!(drag.width_at(540.0), DEFAULT);
        assert_eq!(drag.width_at(580.0), 280.0);
        assert_eq!(drag.width_at(0.0), MIN);
        assert_eq!(drag.width_at(1_500.0), MAX);
    }
}
