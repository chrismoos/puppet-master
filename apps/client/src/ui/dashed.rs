//! A box with a dashed border, as CSS `border-style: dashed` draws one:
//! dashes three times the border width, spaced so each side starts and ends
//! on a dash.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Renderer as _, Shell};
use iced::{Color, Element, Event, Length, Rectangle, Size, Vector};

const DASH_WIDTHS: f32 = 3.0;
const GAP_WIDTHS: f32 = 2.0;

pub struct Dashed<'a, Message> {
    content: Element<'a, Message>,
    color: Color,
    hover: Option<Color>,
    width: f32,
    radius: f32,
}

pub fn dashed<'a, Message>(
    content: impl Into<Element<'a, Message>>,
    color: Color,
    width: f32,
) -> Dashed<'a, Message> {
    Dashed {
        content: content.into(),
        color,
        hover: None,
        width,
        radius: 0.0,
    }
}

impl<Message> Dashed<'_, Message> {
    /// Rounds the corners, which are drawn solid with the dashes between them.
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }
    /// The dash color while the pointer is over the box.
    pub fn hover(mut self, color: Color) -> Self {
        self.hover = Some(color);
        self
    }
}

/// Start offsets of the dashes along a side of `length`.
pub fn dashes(length: f32, width: f32) -> Vec<(f32, f32)> {
    let dash = DASH_WIDTHS * width;
    if length <= dash {
        return vec![(0.0, length)];
    }
    let count = ((length + GAP_WIDTHS * width) / (dash + GAP_WIDTHS * width))
        .round()
        .max(2.0) as usize;
    let gap = (length - count as f32 * dash) / (count - 1) as f32;
    (0..count)
        .map(|i| (i as f32 * (dash + gap), dash))
        .collect()
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Dashed<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.content]);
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
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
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
        self.content.as_widget_mut().update(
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
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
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
            layout,
            cursor,
            viewport,
        );
        let b = layout.bounds();
        let w = self.width;
        let color = match self.hover {
            Some(hover) if cursor.is_over(b) => hover,
            _ => self.color,
        };
        let mut quad = |x: f32, y: f32, width: f32, height: f32| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x,
                        y,
                        width,
                        height,
                    },
                    snap: true,
                    ..Default::default()
                },
                color,
            );
        };
        let r = self.radius.min(b.width / 2.0).min(b.height / 2.0);
        for (start, length) in dashes(b.width - 2.0 * r, w) {
            quad(b.x + r + start, b.y, length, w);
            quad(b.x + r + start, b.y + b.height - w, length, w);
        }
        for (start, length) in dashes(b.height - 2.0 * r, w) {
            quad(b.x, b.y + r + start, w, length);
            quad(b.x + b.width - w, b.y + r + start, w, length);
        }
        if r > 0.0 {
            for (x, y) in [
                (b.x, b.y),
                (b.x + b.width - r, b.y),
                (b.x, b.y + b.height - r),
                (b.x + b.width - r, b.y + b.height - r),
            ] {
                renderer.with_layer(
                    Rectangle {
                        x,
                        y,
                        width: r,
                        height: r,
                    },
                    |renderer| {
                        renderer.fill_quad(
                            renderer::Quad {
                                bounds: b,
                                border: iced::Border {
                                    color,
                                    width: w,
                                    radius: r.into(),
                                },
                                ..Default::default()
                            },
                            Color::TRANSPARENT,
                        );
                    },
                );
            }
        }
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Dashed<'a, Message>> for Element<'a, Message> {
    fn from(dashed: Dashed<'a, Message>) -> Self {
        Element::new(dashed)
    }
}

#[cfg(test)]
mod tests {
    use super::dashes;

    #[test]
    fn dashes_start_and_end_on_the_corners_of_each_side() {
        let side = dashes(83.0, 1.0);
        assert_eq!(side.first().unwrap().0, 0.0);
        let (start, length) = *side.last().unwrap();
        assert!((start + length - 83.0).abs() < 1e-4);
        assert!(side.iter().all(|(_, length)| *length == 3.0));
        assert_eq!(dashes(2.0, 1.0), vec![(0.0, 2.0)]);
    }
}
