//! An icon glyph centered in a hover area, drawn where the browser paints an
//! inline SVG: at its own pixel-snapped position inside its button.

use super::icons::Icon;
use super::snap;
use iced::advanced::layout::{self, Layout};
use iced::advanced::svg::{self, Renderer as _};
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{mouse, renderer};
use iced::{Color, Element, Length, Rectangle, Size};

pub struct IconFace {
    handle: svg::Handle,
    glyph: f32,
    frame: f32,
    idle: Color,
    hover: Color,
}

/// `icon` at `glyph` pixels in a `frame` pixel square, `hover` colored while
/// the pointer is anywhere over the square.
pub fn icon_face(
    icon: Icon,
    glyph: f32,
    frame: f32,
    stroke: f32,
    idle: Color,
    hover: Color,
) -> IconFace {
    IconFace {
        handle: icon.handle(stroke),
        glyph,
        frame,
        idle,
        hover,
    }
}

/// The snapped glyph rectangle centered in `bounds`.
pub fn glyph_bounds(bounds: Rectangle, glyph: f32, scale: f32) -> Rectangle {
    let x = bounds.x + (bounds.width - glyph) / 2.0;
    let y = bounds.y + (bounds.height - glyph) / 2.0;
    Rectangle {
        x: x + snap::offset(x, scale),
        y: y + snap::offset(y, scale),
        width: glyph,
        height: glyph,
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for IconFace {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.frame), Length::Fixed(self.frame))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.resolve(self.frame, self.frame, Size::ZERO))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let color = if cursor.is_over(bounds) {
            self.hover
        } else {
            self.idle
        };
        renderer.draw_svg(
            svg::Svg::new(self.handle.clone()).color(color),
            glyph_bounds(bounds, self.glyph, snap::current_scale()),
            *viewport,
        );
    }
}

impl<'a, Message: 'a> From<IconFace> for Element<'a, Message> {
    fn from(face: IconFace) -> Self {
        Element::new(face)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::Point;

    #[test]
    fn the_glyph_snaps_inside_its_button_as_the_browser_paints_it() {
        let button = Rectangle::new(Point::new(1250.0, 49.5), Size::new(24.0, 24.0));
        let glyph = glyph_bounds(button, 13.0, 1.0);
        assert_eq!((glyph.x, glyph.y), (1256.0, 55.0));
        let retina = glyph_bounds(button, 13.0, 2.0);
        assert_eq!((retina.x, retina.y), (1255.5, 55.0));
    }
}
