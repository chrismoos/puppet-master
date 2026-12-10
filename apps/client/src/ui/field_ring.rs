//! The dashboard's `input:focus-visible` outline: a 2px ring 1px outside a
//! text field that holds focus, which a text field shows for pointer focus
//! as well as keyboard focus.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, operation, tree, Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Renderer as _, Shell};
use iced::{Border, Color, Element, Event, Length, Rectangle, Size, Vector};

const RING_WIDTH: f32 = 2.0;
const RING_OFFSET: f32 = 1.0;

#[derive(Default)]
struct State {
    focused: bool,
}

/// Reports whether any focusable widget it visits holds focus.
struct FindFocus(bool);

impl Operation for FindFocus {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _id: Option<&widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn operation::Focusable,
    ) {
        self.0 |= state.is_focused();
    }
}

pub struct FieldRing<'a, Message> {
    content: Element<'a, Message>,
    bottom_only: bool,
}

pub fn field_ring<'a, Message>(content: impl Into<Element<'a, Message>>) -> FieldRing<'a, Message> {
    FieldRing {
        content: content.into(),
        bottom_only: false,
    }
}

impl<Message> FieldRing<'_, Message> {
    /// Draws only the ring's bottom edge, inside the field: what shows of the
    /// outline when the field sits flush in a card that clips its other sides.
    pub fn bottom_only(mut self) -> Self {
        self.bottom_only = true;
        self
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for FieldRing<'_, Message> {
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
        let mut find = FindFocus(false);
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, &mut find);
        let state = tree.state.downcast_mut::<State>();
        if state.focused != find.0 {
            state.focused = find.0;
            shell.request_redraw();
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
        if tree.state.downcast_ref::<State>().focused && self.bottom_only {
            let d = super::design::Design::of(theme);
            let bounds = layout.bounds();
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        y: bounds.y + bounds.height - RING_WIDTH,
                        height: RING_WIDTH,
                        ..bounds
                    },
                    snap: true,
                    ..Default::default()
                },
                d.color("blue"),
            );
        } else if tree.state.downcast_ref::<State>().focused {
            let d = super::design::Design::of(theme);
            let grow = RING_WIDTH + RING_OFFSET;
            renderer.fill_quad(
                renderer::Quad {
                    bounds: layout.bounds().expand(grow),
                    border: Border {
                        color: d.color("blue"),
                        width: RING_WIDTH,
                        radius: (d.px("radius-field") + grow).into(),
                    },
                    snap: true,
                    ..Default::default()
                },
                Color::TRANSPARENT,
            );
        }
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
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

impl<'a, Message: 'a> From<FieldRing<'a, Message>> for Element<'a, Message> {
    fn from(ring: FieldRing<'a, Message>) -> Self {
        Element::new(ring)
    }
}
