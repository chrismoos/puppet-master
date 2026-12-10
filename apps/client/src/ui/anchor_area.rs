use super::{controls, design::Design};
use crate::Message;
use iced::{
    advanced::{
        layout, mouse, overlay, renderer,
        text::{self, Renderer as _},
        widget::{tree, Operation, Tree},
        Clipboard, Layout, Renderer as _, Shell, Widget,
    },
    Element, Event, Length, Point, Rectangle, Size, Theme,
};

const DRAG_TOLERANCE: f32 = 3.0;
/// The block's negative margin and matching padding, so the hover fill
/// reaches past the text without moving it.
const INSET: f32 = 8.0;
const MARKER_TOP: f32 = 4.0;
const MARKER_OVERHANG: f32 = 18.0;
const MARKER_HEIGHT: f32 = 14.0;
const MARKER_MIN_WIDTH: f32 = 14.0;
const MARKER_PADDING: f32 = 4.0;
const MARKER_DIGIT_WIDTH: f32 = 6.0;
const MARKER_DOT: f32 = 7.0;
const MARKER_TEXT_SIZE: f32 = 10.0;
const HOVER_ALPHA: f32 = 0.07;
type Key = (u64, u64, u32);
#[derive(Default)]
struct Gesture {
    pressed: Option<Point>,
    dragged: bool,
}
impl Gesture {
    fn press(&mut self, point: Point) {
        self.pressed = Some(point);
        self.dragged = false;
    }
    fn motion(&mut self, point: Point) {
        if self
            .pressed
            .is_some_and(|start| start.distance(point) > DRAG_TOLERANCE)
        {
            self.dragged = true;
        }
    }
    fn release(&mut self, point: Point) -> bool {
        self.motion(point);
        self.pressed.take().is_some() && !self.dragged
    }
    fn cancel(&mut self) {
        self.pressed = None;
        self.dragged = false;
    }
}
struct State {
    key: Key,
    gesture: Gesture,
    hovered: bool,
    position: Option<Point>,
}
struct Area<'a> {
    inner: Element<'a, Message>,
    press: Option<Message>,
    design: Design,
    key: Key,
    threads: usize,
}
/// A clickable rendered block, with the dashboard's amber marker in its
/// right margin when `threads` is above zero.
pub fn view<'a>(
    inner: Element<'a, Message>,
    press: Option<Message>,
    design: Design,
    key: Key,
    threads: usize,
) -> Element<'a, Message> {
    controls::region(
        Element::new(Area {
            inner,
            press: press.clone(),
            design,
            key,
            threads,
        }),
        press,
    )
}
fn surface(bounds: Rectangle) -> Rectangle {
    Rectangle {
        x: bounds.x - INSET,
        width: bounds.width + 2.0 * INSET,
        ..bounds
    }
}
fn marker(bounds: Rectangle, threads: usize) -> Option<Rectangle> {
    if threads == 0 {
        return None;
    }
    let (width, height) = if threads == 1 {
        (MARKER_DOT, MARKER_DOT)
    } else {
        let digits = threads.to_string().len() as f32;
        (
            (digits * MARKER_DIGIT_WIDTH + 2.0 * MARKER_PADDING).max(MARKER_MIN_WIDTH),
            MARKER_HEIGHT,
        )
    };
    let right = surface(bounds).x + surface(bounds).width + MARKER_OVERHANG;
    Some(Rectangle {
        x: right - width,
        y: bounds.y + MARKER_TOP,
        width,
        height,
    })
}
impl Widget<Message, Theme, iced::Renderer> for Area<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State {
            key: self.key,
            gesture: Gesture::default(),
            hovered: false,
            position: None,
        })
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.inner)]
    }
    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.key != self.key {
            state.key = self.key;
            state.gesture.cancel();
            state.hovered = false;
            state.position = None;
        }
        tree.diff_children(std::slice::from_ref(&self.inner));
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
        self.inner
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.inner
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        let state = tree.state.downcast_mut::<State>();
        let hit = surface(layout.bounds());
        let hovered = cursor
            .position()
            .is_some_and(|point| hit.contains(point) && viewport.contains(point));
        if hovered != state.hovered {
            state.hovered = hovered;
            shell.request_redraw();
        }
        if self.press.is_none() || shell.is_event_captured() {
            state.gesture.cancel();
            return;
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(point) = state
                    .position
                    .or_else(|| cursor.position())
                    .filter(|point| hit.contains(*point) && viewport.contains(*point))
                {
                    state.gesture.press(point);
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                state.position = Some(*position);
                state.gesture.motion(*position);
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                state.position = None;
                state.gesture.cancel();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let clicked = cursor
                    .position()
                    .is_some_and(|point| state.gesture.release(point));
                if clicked && hovered {
                    shell.publish(self.press.clone().unwrap());
                    shell.capture_event();
                }
                state.gesture.cancel();
            }
            Event::Touch(iced::touch::Event::FingerPressed { position, .. })
                if hit.contains(*position) =>
            {
                state.gesture.press(*position)
            }
            Event::Touch(iced::touch::Event::FingerMoved { position, .. }) => {
                state.gesture.motion(*position)
            }
            Event::Touch(iced::touch::Event::FingerLifted { position, .. }) => {
                let clicked = state.gesture.release(*position);
                if clicked && hit.contains(*position) {
                    shell.publish(self.press.clone().unwrap());
                    shell.capture_event();
                }
            }
            Event::Touch(iced::touch::Event::FingerLost { .. })
            | Event::Window(iced::window::Event::Unfocused) => state.gesture.cancel(),
            _ => {}
        }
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
        if self.press.is_some() && tree.state.downcast_ref::<State>().hovered {
            if let Some(bounds) = surface(layout.bounds()).intersection(viewport) {
                let mut color = self.design.color("blue");
                color.a = HOVER_ALPHA;
                renderer.fill_quad(
                    renderer::Quad {
                        bounds,
                        border: iced::Border {
                            radius: self.design.px("radius-input").into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                    color,
                );
            }
        }
        self.inner.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        if let Some(bounds) = marker(layout.bounds(), self.threads) {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: iced::Border {
                        radius: (bounds.height / 2.0).into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                self.design.color("amber"),
            );
            if self.threads > 1 {
                renderer.fill_text(
                    text::Text {
                        content: self.threads.to_string(),
                        bounds: bounds.size(),
                        size: MARKER_TEXT_SIZE.into(),
                        line_height: text::LineHeight::Relative(1.0),
                        font: self.design.weight(iced::font::Weight::Semibold),
                        align_x: text::Alignment::Center,
                        align_y: iced::alignment::Vertical::Center,
                        shaping: text::Shaping::Basic,
                        wrapping: text::Wrapping::None,
                    },
                    bounds.center(),
                    self.design.color("bg"),
                    *viewport,
                );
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
        let inner = self.inner.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        );
        if inner != mouse::Interaction::None {
            inner
        } else if self.press.is_some() && cursor.is_over(surface(layout.bounds())) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::None
        }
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
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dragging_or_cancellation_does_not_open_a_comment() {
        let mut gesture = Gesture::default();
        gesture.press(Point::ORIGIN);
        assert!(gesture.release(Point::new(1.0, 1.0)));
        gesture.press(Point::ORIGIN);
        gesture.motion(Point::new(10.0, 0.0));
        assert!(!gesture.release(Point::ORIGIN));
        gesture.press(Point::ORIGIN);
        gesture.cancel();
        assert!(!gesture.release(Point::ORIGIN));
    }
    #[test]
    fn the_marker_is_a_dot_for_one_thread_and_a_counted_pill_for_more() {
        let block = Rectangle::new(Point::new(100.0, 50.0), Size::new(400.0, 40.0));
        assert!(marker(block, 0).is_none());
        let dot = marker(block, 1).unwrap();
        assert_eq!((dot.width, dot.height), (MARKER_DOT, MARKER_DOT));
        assert_eq!(dot.x + dot.width, 500.0 + INSET + MARKER_OVERHANG);
        assert_eq!(dot.y, 50.0 + MARKER_TOP);
        let pill = marker(block, 3).unwrap();
        assert_eq!((pill.width, pill.height), (MARKER_MIN_WIDTH, MARKER_HEIGHT));
        assert!(marker(block, 12).unwrap().width > MARKER_MIN_WIDTH);
    }
    #[test]
    fn the_hover_surface_reaches_past_the_text_on_both_sides() {
        let block = Rectangle::new(Point::new(100.0, 50.0), Size::new(400.0, 40.0));
        let hit = surface(block);
        assert_eq!(hit.x, 100.0 - INSET);
        assert_eq!(hit.width, 400.0 + 2.0 * INSET);
        assert_eq!((hit.y, hit.height), (50.0, 40.0));
    }
}
