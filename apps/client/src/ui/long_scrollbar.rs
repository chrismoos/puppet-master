//! A vertical scrollbar beside a scrollable whose own is hidden, with a thumb
//! that stays long enough to see and grab however long the content is, as a
//! browser's does.

use crate::Message;
use iced::advanced::widget::operation::scrollable::{AbsoluteOffset, Scrollable};
use iced::advanced::widget::{tree, Id, Operation, Tree};
use iced::advanced::{layout, mouse, renderer, Clipboard, Layout, Renderer as _, Shell, Widget};
use iced::widget::scrollable;
use iced::{Element, Event, Length, Rectangle, Size, Theme, Vector};

/// The shortest the thumb gets.
const MIN_THUMB: f32 = 32.0;

/// The rail beside the content: its width, the thumb's width within it, and
/// the gap around the rail.
#[derive(Debug, Clone, Copy)]
pub struct Rail {
    pub width: f32,
    pub thumb: f32,
    pub margin: f32,
}

impl Rail {
    /// The strip the rail takes from the content's width.
    pub fn strip(self) -> f32 {
        self.width + 2.0 * self.margin
    }
}

/// Lays `content` out beside a rail that scrolls the scrollable named `id`
/// inside it, drawn with `style`'s vertical rail.
pub fn beside<'a>(
    content: impl Into<Element<'a, Message>>,
    id: Id,
    rail: Rail,
    style: impl Fn(&Theme, scrollable::Status) -> scrollable::Style + 'a,
) -> Element<'a, Message> {
    Element::new(Beside {
        content: content.into(),
        id,
        rail,
        style: Box::new(style),
    })
}

struct Beside<'a> {
    content: Element<'a, Message>,
    id: Id,
    rail: Rail,
    style: Box<dyn Fn(&Theme, scrollable::Status) -> scrollable::Style + 'a>,
}

/// What the scrollable shows: its viewport and content heights and how far
/// it is scrolled.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Extent {
    viewport: f32,
    content: f32,
    offset: f32,
}

#[derive(Default)]
struct State {
    extent: Extent,
    /// Where the pointer took hold of the thumb, from the thumb's top.
    grab: Option<f32>,
    hovered: bool,
}

/// The thumb's top and length along a track of `track` for `extent`, or
/// nothing when everything fits.
fn thumb(track: f32, extent: Extent) -> Option<(f32, f32)> {
    if extent.content <= extent.viewport || track <= 0.0 {
        return None;
    }
    let length = (track * extent.viewport / extent.content)
        .max(MIN_THUMB)
        .min(track);
    let range = extent.content - extent.viewport;
    let top = (extent.offset / range).clamp(0.0, 1.0) * (track - length);
    Some((top, length))
}

/// The scroll offset that puts the thumb's top at `top` along the track.
fn offset_at(track: f32, extent: Extent, top: f32) -> f32 {
    let Some((_, length)) = thumb(track, extent) else {
        return 0.0;
    };
    let travel = (track - length).max(f32::EPSILON);
    (top / travel).clamp(0.0, 1.0) * (extent.content - extent.viewport)
}

/// Reads or moves the scrollable named `id`, without looking inside it.
struct Reach<'a> {
    id: &'a Id,
    extent: Option<Extent>,
    scroll_to: Option<f32>,
}

impl Operation for Reach<'_> {
    fn traverse(&mut self, _: &mut dyn FnMut(&mut dyn Operation)) {}

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        if id != Some(self.id) {
            return;
        }
        if let Some(y) = self.scroll_to {
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(y),
            });
        }
        self.extent = Some(Extent {
            viewport: bounds.height,
            content: content.height,
            offset: translation.y,
        });
    }
}

impl Beside<'_> {
    fn track(&self, layout: Layout<'_>) -> Rectangle {
        let bounds = layout.bounds();
        let margin = self.rail.margin;
        Rectangle {
            x: bounds.x + bounds.width - self.rail.strip() + margin,
            y: bounds.y + margin,
            width: self.rail.width,
            height: (bounds.height - 2.0 * margin).max(0.0),
        }
    }

    fn reach(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        scroll_to: Option<f32>,
    ) -> Option<Extent> {
        let mut reach = Reach {
            id: &self.id,
            extent: None,
            scroll_to,
        };
        self.content.as_widget_mut().operate(
            &mut tree.children[0],
            layout.children().next()?,
            renderer,
            &mut reach,
        );
        reach.extent
    }
}

impl Widget<Message, Theme, iced::Renderer> for Beside<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let strip = self.rail.strip();
        let size = limits.resolve(Length::Fill, Length::Fill, Size::ZERO);
        let content_limits = layout::Limits::new(
            Size::ZERO,
            Size::new((size.width - strip).max(0.0), size.height),
        );
        let content =
            self.content
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, &content_limits);
        layout::Node::with_children(size, vec![content])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(content) = layout.children().next() {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                content,
                renderer,
                operation,
            );
        }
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
        let track = self.track(layout);
        let extent = tree.state.downcast_ref::<State>().extent;
        let hovered = cursor.is_over(track);
        let mut scroll_to = None;
        let mut captured = false;
        {
            let state = tree.state.downcast_mut::<State>();
            if state.hovered != hovered {
                state.hovered = hovered;
                shell.request_redraw();
            }
            match event {
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if hovered => {
                    if let (Some((top, length)), Some(point)) =
                        (thumb(track.height, extent), cursor.position())
                    {
                        let at = point.y - track.y;
                        let grab = if (top..top + length).contains(&at) {
                            at - top
                        } else {
                            length / 2.0
                        };
                        state.grab = Some(grab);
                        scroll_to = Some(offset_at(track.height, extent, at - grab));
                        captured = true;
                    }
                }
                Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    if let Some(grab) = state.grab {
                        let top = position.y - track.y - grab;
                        scroll_to = Some(offset_at(track.height, extent, top));
                        captured = true;
                    }
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    if state.grab.take().is_some() {
                        captured = true;
                        shell.request_redraw();
                    }
                }
                _ => {}
            }
        }
        if !captured {
            if let Some(content) = layout.children().next() {
                self.content.as_widget_mut().update(
                    &mut tree.children[0],
                    event,
                    content,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
            }
        } else {
            shell.capture_event();
        }
        if let Some(extent) = self.reach(tree, layout, renderer, scroll_to) {
            let state = tree.state.downcast_mut::<State>();
            if state.extent != extent {
                state.extent = extent;
                shell.request_redraw();
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(self.track(layout)) {
            return mouse::Interaction::Idle;
        }
        layout
            .children()
            .next()
            .map_or(mouse::Interaction::None, |content| {
                self.content.as_widget().mouse_interaction(
                    &tree.children[0],
                    content,
                    cursor,
                    viewport,
                    renderer,
                )
            })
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
        if let Some(content) = layout.children().next() {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                content,
                cursor,
                viewport,
            );
        }
        let state = tree.state.downcast_ref::<State>();
        let track = self.track(layout);
        let Some((top, length)) = thumb(track.height, state.extent) else {
            return;
        };
        let status = if state.grab.is_some() {
            scrollable::Status::Dragged {
                is_horizontal_scrollbar_dragged: false,
                is_vertical_scrollbar_dragged: true,
                is_horizontal_scrollbar_disabled: true,
                is_vertical_scrollbar_disabled: false,
            }
        } else {
            scrollable::Status::Hovered {
                is_horizontal_scrollbar_hovered: false,
                is_vertical_scrollbar_hovered: state.hovered,
                is_horizontal_scrollbar_disabled: true,
                is_vertical_scrollbar_disabled: false,
            }
        };
        let rail = (self.style)(theme, status).vertical_rail;
        renderer.with_layer(*viewport, |renderer| {
            if let Some(background) = rail.background {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: track,
                        border: rail.border,
                        ..Default::default()
                    },
                    background,
                );
            }
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: track.x + (track.width - self.rail.thumb) / 2.0,
                        y: track.y + top,
                        width: self.rail.thumb,
                        height: length,
                    },
                    border: rail.scroller.border,
                    ..Default::default()
                },
                rail.scroller.background,
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{offset_at, thumb, Extent, MIN_THUMB};

    const TRACK: f32 = 600.0;

    #[test]
    fn content_that_fits_shows_no_thumb() {
        let extent = Extent {
            viewport: 600.0,
            content: 600.0,
            offset: 0.0,
        };
        assert_eq!(thumb(TRACK, extent), None);
    }

    #[test]
    fn the_thumb_is_proportional_until_it_would_be_too_short_to_grab() {
        let half = Extent {
            viewport: 600.0,
            content: 1200.0,
            offset: 0.0,
        };
        assert_eq!(thumb(TRACK, half), Some((0.0, 300.0)));
        let huge = Extent {
            viewport: 600.0,
            content: 600_000.0,
            offset: 0.0,
        };
        assert_eq!(thumb(TRACK, huge), Some((0.0, MIN_THUMB)));
    }

    #[test]
    fn a_minimum_length_thumb_still_reaches_both_ends_of_the_track() {
        let end = Extent {
            viewport: 600.0,
            content: 600_000.0,
            offset: 599_400.0,
        };
        assert_eq!(thumb(TRACK, end), Some((TRACK - MIN_THUMB, MIN_THUMB)));
    }

    #[test]
    fn dragging_the_thumb_maps_back_to_the_offset_that_draws_it_there() {
        let extent = Extent {
            viewport: 600.0,
            content: 600_000.0,
            offset: 0.0,
        };
        let middle = (TRACK - MIN_THUMB) / 2.0;
        let offset = offset_at(TRACK, extent, middle);
        assert_eq!(offset, (600_000.0 - 600.0) / 2.0);
        assert_eq!(offset_at(TRACK, extent, -50.0), 0.0);
        assert_eq!(offset_at(TRACK, extent, TRACK * 2.0), 600_000.0 - 600.0);
    }
}
