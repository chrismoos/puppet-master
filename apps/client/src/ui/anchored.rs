//! A trigger with an optional popover placed against the trigger's laid-out
//! bounds, as the dashboard places cards from `getBoundingClientRect`.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::{Element, Event, Length, Point, Rectangle, Size, Vector};

/// Where the popover sits relative to its trigger.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Placement {
    /// Below the trigger, right edges aligned.
    BelowEnd,
    /// Below the trigger, left edges aligned.
    BelowStart,
}

pub struct Anchored<'a, Message> {
    trigger: Element<'a, Message>,
    popover: Option<Element<'a, Message>>,
    placement: Placement,
    gap: f32,
    margin: f32,
}

pub fn anchored<'a, Message>(
    trigger: impl Into<Element<'a, Message>>,
    popover: Option<Element<'a, Message>>,
    placement: Placement,
    gap: f32,
) -> Anchored<'a, Message> {
    Anchored {
        trigger: trigger.into(),
        popover,
        placement,
        gap,
        margin: 0.0,
    }
}

impl<Message> Anchored<'_, Message> {
    /// Keeps the popover at least this far inside the window.
    pub fn margin(mut self, margin: f32) -> Self {
        self.margin = margin;
        self
    }
}

/// The popover's origin for a trigger and popover size inside `viewport`.
pub fn place(
    trigger: Rectangle,
    size: Size,
    placement: Placement,
    gap: f32,
    margin: f32,
    viewport: Size,
) -> Point {
    let x = match placement {
        Placement::BelowEnd => trigger.x + trigger.width - size.width,
        Placement::BelowStart => trigger.x,
    };
    let max_x = (viewport.width - size.width - margin).max(margin);
    let max_y = (viewport.height - size.height - margin).max(margin);
    Point::new(
        x.clamp(margin, max_x),
        (trigger.y + trigger.height + gap).clamp(margin, max_y),
    )
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Anchored<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        let mut children = vec![Tree::new(&self.trigger)];
        if let Some(popover) = &self.popover {
            children.push(Tree::new(popover));
        }
        children
    }

    fn diff(&self, tree: &mut Tree) {
        match &self.popover {
            Some(popover) => tree.diff_children(&[&self.trigger, popover]),
            None => tree.diff_children(&[&self.trigger]),
        }
    }

    fn size(&self) -> Size<Length> {
        self.trigger.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.trigger.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.trigger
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
        self.trigger.as_widget_mut().update(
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
        self.trigger.as_widget().mouse_interaction(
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
        self.trigger.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.trigger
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
        let mut children = tree.children.iter_mut();
        let trigger = self.trigger.as_widget_mut().overlay(
            children.next().unwrap(),
            layout,
            renderer,
            viewport,
            translation,
        );
        let popover = match (&mut self.popover, children.next()) {
            (Some(popover), Some(tree)) => Some(overlay::Element::new(Box::new(Popover {
                popover,
                tree,
                trigger: layout.bounds() + translation,
                placement: self.placement,
                gap: self.gap,
                margin: self.margin,
            }))),
            _ => None,
        };
        if trigger.is_none() && popover.is_none() {
            return None;
        }
        Some(overlay::Group::with_children(trigger.into_iter().chain(popover).collect()).overlay())
    }
}

struct Popover<'a, 'b, Message> {
    popover: &'b mut Element<'a, Message>,
    tree: &'b mut Tree,
    trigger: Rectangle,
    placement: Placement,
    gap: f32,
    margin: f32,
}

impl<Message> overlay::Overlay<Message, iced::Theme, iced::Renderer> for Popover<'_, '_, Message> {
    fn layout(&mut self, renderer: &iced::Renderer, bounds: Size) -> layout::Node {
        let node = self.popover.as_widget_mut().layout(
            self.tree,
            renderer,
            &layout::Limits::new(Size::ZERO, bounds),
        );
        let origin = place(
            self.trigger,
            node.size(),
            self.placement,
            self.gap,
            self.margin,
            bounds,
        );
        node.move_to(origin)
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        self.popover.as_widget().draw(
            self.tree,
            renderer,
            theme,
            style,
            layout,
            cursor,
            &layout.bounds(),
        );
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        self.popover.as_widget_mut().update(
            self.tree,
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            &layout.bounds(),
        );
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.popover.as_widget().mouse_interaction(
            self.tree,
            layout,
            cursor,
            &layout.bounds(),
            renderer,
        )
    }

    fn operate(
        &mut self,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.popover
            .as_widget_mut()
            .operate(self.tree, layout, renderer, operation);
    }
}

impl<'a, Message: 'a> From<Anchored<'a, Message>> for Element<'a, Message> {
    fn from(anchored: Anchored<'a, Message>) -> Self {
        Element::new(anchored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_below_the_end_aligns_right_edges_with_the_gap() {
        let trigger = Rectangle::new(Point::new(1250.0, 49.5), Size::new(24.0, 24.0));
        let origin = place(
            trigger,
            Size::new(340.0, 183.0),
            Placement::BelowEnd,
            4.0,
            0.0,
            Size::new(1280.0, 800.0),
        );
        assert_eq!(origin, Point::new(934.0, 77.5));
    }

    #[test]
    fn a_popover_that_would_leave_the_window_is_kept_inside_its_margin() {
        let trigger = Rectangle::new(Point::new(4.0, 700.0), Size::new(24.0, 24.0));
        let origin = place(
            trigger,
            Size::new(340.0, 183.0),
            Placement::BelowEnd,
            4.0,
            8.0,
            Size::new(1280.0, 800.0),
        );
        assert_eq!(origin, Point::new(8.0, 609.0));
    }
}
