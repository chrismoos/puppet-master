use super::{design::Design, session_status::Tally};
use crate::Message;
use iced::{
    advanced::{
        layout, mouse, overlay, renderer,
        widget::{Operation, Tree},
        Clipboard, Layout, Renderer as _, Shell, Widget,
    },
    widget::{button, container, text},
    Border, Color, Element, Event, Length, Point, Rectangle, Size, Theme,
};

/// The tile's border width, since the dashboard positions its markers from inside the border.
const TILE_BORDER: f32 = 1.0;
const DOT_SIZE: f32 = 10.0;
const DOT_RING: f32 = 2.0;
const DOT_OVERHANG: f32 = 3.0;
const BADGE_HEIGHT: f32 = 16.0;
const BADGE_TOP_OVERHANG: f32 = 5.0;
const BADGE_RIGHT_OVERHANG: f32 = 4.0;
const MARKER_LEFT: f32 = 11.0;
const MARKER_INSET: f32 = 6.0;
const MARKER_WIDTH: f32 = 4.0;
const MARKER_RADIUS: f32 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Corner {
    BottomLeft,
    BottomRight,
}

fn dot_bounds(tile: Rectangle, corner: Corner) -> Rectangle {
    let x = match corner {
        Corner::BottomLeft => tile.x + TILE_BORDER - DOT_OVERHANG,
        Corner::BottomRight => tile.x + tile.width - TILE_BORDER + DOT_OVERHANG - DOT_SIZE,
    };
    Rectangle {
        x,
        y: tile.y + tile.height - TILE_BORDER + DOT_OVERHANG - DOT_SIZE,
        width: DOT_SIZE,
        height: DOT_SIZE,
    }
}

fn badge_origin(tile: Size, badge: Size) -> Point {
    Point::new(
        tile.width - TILE_BORDER + BADGE_RIGHT_OVERHANG - badge.width,
        TILE_BORDER - BADGE_TOP_OVERHANG,
    )
}

fn marker_bounds(tile: Rectangle) -> Rectangle {
    Rectangle {
        x: tile.x + TILE_BORDER - MARKER_LEFT,
        y: tile.y + TILE_BORDER + MARKER_INSET,
        width: MARKER_WIDTH,
        height: tile.height - 2.0 * (TILE_BORDER + MARKER_INSET),
    }
}

fn decoration_bounds(tile: Rectangle) -> Rectangle {
    let reach = BADGE_TOP_OVERHANG.max(DOT_OVERHANG);
    Rectangle {
        x: tile.x - reach,
        y: tile.y - reach,
        width: tile.width + 2.0 * reach,
        height: tile.height + 2.0 * reach,
    }
}

pub fn style(
    d: Design,
    selected: bool,
    color: Option<Color>,
    image: bool,
    needs: bool,
    status: button::Status,
) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let mut style = button::Style {
        background: Some(d.color(if selected { "panel" } else { "panel-2" }).into()),
        text_color: d.color(if selected || hovered {
            "bright"
        } else {
            "muted"
        }),
        border: Border {
            radius: d.px("radius-card").into(),
            width: 1.0,
            color: d.color(if selected || hovered {
                "line-strong"
            } else {
                "line"
            }),
        },
        ..Default::default()
    };
    if let Some(color) = color {
        style.text_color = d.color("bright");
        style.background = Some(
            super::buckets::mix(
                color,
                d.color("panel-2"),
                if selected { 0.45 } else { 0.28 },
            )
            .into(),
        );
        style.border.color = super::buckets::mix(color, d.color("line"), 0.70);
    }
    if needs {
        style.border.color = d.color("amber");
    }
    if image {
        style.background = None;
        style.border.color = Color::TRANSPARENT;
    }
    style
}

pub fn decorate<'a>(
    inner: impl Into<Element<'a, Message>>,
    d: Design,
    selected: bool,
    image: bool,
    tally: Tally,
) -> Element<'a, Message> {
    let badge = container(
        text(tally.needs.to_string())
            .size(10)
            .font(d.font())
            .line_height(iced::widget::text::LineHeight::Absolute(16.0.into())),
    )
    .padding([0, 4])
    .height(BADGE_HEIGHT)
    .style(move |_| container::Style {
        background: Some(d.color("amber").into()),
        text_color: Some(d.color("accent-ink")),
        border: Border {
            radius: 999.0.into(),
            ..Default::default()
        },
        ..Default::default()
    });
    Element::new(Indicators {
        inner: inner.into(),
        badge: badge.into(),
        d,
        selected,
        image,
        tally,
    })
}
struct Indicators<'a> {
    inner: Element<'a, Message>,
    badge: Element<'a, Message>,
    d: Design,
    selected: bool,
    image: bool,
    tally: Tally,
}
impl Widget<Message, Theme, iced::Renderer> for Indicators<'_> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.inner), Tree::new(&self.badge)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.inner, &self.badge]);
    }
    fn size(&self) -> Size<Length> {
        self.inner.as_widget().size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let inner = self
            .inner
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let badge = self.badge.as_widget_mut().layout(
            &mut tree.children[1],
            renderer,
            &layout::Limits::new(Size::new(BADGE_HEIGHT, BADGE_HEIGHT), Size::INFINITE),
        );
        let position = badge_origin(inner.size(), badge.size());
        layout::Node::with_children(inner.size(), vec![inner, badge.move_to(position)])
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.inner.as_widget_mut().operate(
            &mut tree.children[0],
            layout.children().next().unwrap(),
            renderer,
            operation,
        );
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
        self.inner.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.children().next().unwrap(),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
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
        let b = layout.bounds();
        let d = self.d;
        if self.selected {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: marker_bounds(b),
                    border: Border {
                        radius: iced::border::Radius::default().right(MARKER_RADIUS),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                d.color("bright"),
            );
        }
        let ring = if self.tally.needs > 0 {
            Some((d.color("amber"), if self.image { 2.0 } else { 1.0 }))
        } else if self.image && (self.selected || cursor.is_over(b)) {
            Some((d.color("line-strong"), 1.0))
        } else {
            None
        };
        if let Some((color, width)) = ring {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: b.x - width,
                        y: b.y - width,
                        width: b.width + 2.0 * width,
                        height: b.height + 2.0 * width,
                    },
                    border: Border {
                        color,
                        width,
                        radius: (d.px("radius-card") + width).into(),
                    },
                    ..Default::default()
                },
                Color::TRANSPARENT,
            );
        }
        let mut children = layout.children();
        self.inner.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            children.next().unwrap(),
            cursor,
            viewport,
        );
        let decorated = self.tally.working > 0 || self.tally.finished > 0 || self.tally.needs > 0;
        let Some(clip) = decoration_bounds(b)
            .intersection(viewport)
            .filter(|_| decorated)
        else {
            return;
        };
        let badge_layout = children.next().unwrap();
        // A separate layer keeps the dots above the tile's image and glyph, which draw after quads.
        renderer.with_layer(clip, |renderer| {
            for (count, corner, color) in [
                (self.tally.working, Corner::BottomLeft, "blue"),
                (self.tally.finished, Corner::BottomRight, "green"),
            ] {
                if count > 0 {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: dot_bounds(b, corner),
                            border: Border {
                                color: d.color("panel-3"),
                                width: DOT_RING,
                                radius: 999.0.into(),
                            },
                            ..Default::default()
                        },
                        d.color(color),
                    );
                }
            }
            if self.tally.needs > 0 {
                self.badge.as_widget().draw(
                    &tree.children[1],
                    renderer,
                    theme,
                    style,
                    badge_layout,
                    cursor,
                    viewport,
                );
            }
        });
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.inner.as_widget().mouse_interaction(
            &tree.children[0],
            layout.children().next().unwrap(),
            cursor,
            viewport,
            renderer,
        )
    }
    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut Tree,
        layout: Layout<'a>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: iced::Vector,
    ) -> Option<overlay::Element<'a, Message, Theme, iced::Renderer>> {
        self.inner.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next().unwrap(),
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TILE: Rectangle = Rectangle {
        x: 10.0,
        y: 20.0,
        width: 38.0,
        height: 38.0,
    };

    #[test]
    fn status_dots_overhang_the_bottom_corners_like_the_dashboard() {
        assert_eq!(
            dot_bounds(TILE, Corner::BottomLeft),
            Rectangle {
                x: 8.0,
                y: 50.0,
                width: 10.0,
                height: 10.0
            }
        );
        assert_eq!(
            dot_bounds(TILE, Corner::BottomRight),
            Rectangle {
                x: 40.0,
                y: 50.0,
                width: 10.0,
                height: 10.0
            }
        );
    }

    #[test]
    fn needs_badge_sits_over_the_top_right_corner() {
        let origin = badge_origin(Size::new(38.0, 38.0), Size::new(16.0, 16.0));
        assert_eq!(origin, Point::new(25.0, -4.0));
    }

    #[test]
    fn selected_marker_sits_left_of_the_tile() {
        assert_eq!(
            marker_bounds(TILE),
            Rectangle {
                x: 0.0,
                y: 27.0,
                width: 4.0,
                height: 24.0
            }
        );
    }

    #[test]
    fn decorations_fit_inside_their_layer() {
        let clip = decoration_bounds(TILE);
        for corner in [Corner::BottomLeft, Corner::BottomRight] {
            assert!(clip.contains(dot_bounds(TILE, corner).position()));
            let dot = dot_bounds(TILE, corner);
            assert!(clip.contains(Point::new(dot.x + dot.width, dot.y + dot.height)));
        }
        let badge = badge_origin(TILE.size(), Size::new(16.0, 16.0));
        assert!(clip.contains(Point::new(TILE.x + badge.x, TILE.y + badge.y)));
        assert!(clip.contains(Point::new(TILE.x + badge.x + 16.0, TILE.y + badge.y)));
    }
    #[test]
    fn picture_icons_keep_transparent_frames_and_attention_overrides_custom_color() {
        let d = Design::default();
        let custom = Color::from_rgb(0.5, 0.2, 0.8);
        let style = style(d, false, Some(custom), false, true, button::Status::Active);
        assert_eq!(style.border.color, d.color("amber"));
        assert_eq!(style.text_color, d.color("bright"));
        let style = super::style(d, true, Some(custom), true, true, button::Status::Hovered);
        assert!(style.background.is_none());
        assert_eq!(style.border.color, Color::TRANSPARENT);
    }
}
