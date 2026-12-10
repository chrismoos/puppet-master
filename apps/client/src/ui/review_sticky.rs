use crate::Message;
use iced::{
    advanced::{
        layout, mouse, overlay, renderer,
        widget::{operation::scrollable::Scrollable, tree, Id, Operation, Tree},
        Clipboard, Layout, Renderer as _, Shell, Widget,
    },
    Element, Event, Length, Point, Rectangle, Size, Theme, Vector,
};

/// The file whose head is pinned and the head's top relative to the viewport,
/// which goes negative as the next file's head pushes it out, like CSS
/// `position: sticky; top: 0` inside each file's section.
pub fn pin(sections: &[(f32, f32)], offset: f32, heads: &[f32]) -> Option<(usize, f32)> {
    sections
        .iter()
        .enumerate()
        .find_map(|(index, &(top, height))| {
            let top = top - offset;
            let bottom = top + height;
            (top < 0.0 && bottom > 0.0).then_some((index, bottom))
        })
        .and_then(|(index, bottom)| Some((index, (bottom - heads.get(index)?).min(0.0))))
}

/// Overlays a copy of the pinned file's head on the stack's scroller.
/// `heads` holds one head per section of the scroller's content, in order.
pub fn sticky<'a>(
    scroller: impl Into<Element<'a, Message>>,
    heads: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut children = Vec::with_capacity(heads.len() + 1);
    children.push(scroller.into());
    children.extend(heads);
    Element::new(Sticky { children })
}

struct Sticky<'a> {
    children: Vec<Element<'a, Message>>,
}

#[derive(Default)]
struct State {
    heads: Vec<layout::Node>,
    pin: Option<(usize, f32)>,
}

struct Translation(Option<f32>);

impl Operation for Translation {
    fn traverse(&mut self, _operate: &mut dyn FnMut(&mut dyn Operation)) {}

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        _bounds: Rectangle,
        _content: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.0.get_or_insert(translation.y);
    }
}

thread_local! {
    static PINNED_HEIGHT: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}

/// The tallest file head, which is what a pinned head covers at the top of
/// the diff.
pub fn pinned_head_height() -> f32 {
    PINNED_HEIGHT.get()
}

/// The sections' tops relative to the content and their heights, where the
/// scroller's content is the selection area whose only child is the column
/// of file sections.
fn sections(scroller: Layout<'_>) -> Vec<(f32, f32)> {
    let Some(content) = scroller.children().next() else {
        return Vec::new();
    };
    let Some(column) = content.children().next() else {
        return Vec::new();
    };
    let origin = content.position().y;
    column
        .children()
        .map(|section| {
            let bounds = section.bounds();
            (bounds.y - origin, bounds.height)
        })
        .collect()
}

fn compute_pin(
    scroller: &mut Element<'_, Message>,
    tree: &mut Tree,
    layout: Layout<'_>,
    renderer: &iced::Renderer,
    heads: &[layout::Node],
) -> Option<(usize, f32)> {
    let mut translation = Translation(None);
    scroller
        .as_widget_mut()
        .operate(tree, layout, renderer, &mut translation);
    let heights: Vec<f32> = heads.iter().map(|node| node.size().height).collect();
    pin(&sections(layout), translation.0?, &heights)
}

fn head_layout<'b>(scroller: Layout<'_>, node: &'b layout::Node, top: f32) -> Layout<'b> {
    Layout::with_offset(
        scroller.position() - Point::ORIGIN + Vector::new(0.0, top),
        node,
    )
}

impl Sticky<'_> {
    fn over_head(&self, state: &State, scroller: Layout<'_>, cursor: mouse::Cursor) -> bool {
        let Some((index, top)) = state.pin else {
            return false;
        };
        let Some(node) = state.heads.get(index) else {
            return false;
        };
        let Some(visible) = head_layout(scroller, node, top)
            .bounds()
            .intersection(&scroller.bounds())
        else {
            return false;
        };
        cursor
            .position()
            .is_some_and(|point| visible.contains(point))
    }
}

impl Widget<Message, Theme, iced::Renderer> for Sticky<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn size(&self) -> Size<Length> {
        self.children[0].as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let Tree {
            state, children, ..
        } = tree;
        let state = state.downcast_mut::<State>();
        let (scroller, heads) = self.children.split_at_mut(1);
        let (scroller_tree, head_trees) = children.split_at_mut(1);
        let node = scroller[0]
            .as_widget_mut()
            .layout(&mut scroller_tree[0], renderer, limits);
        let width = node
            .children()
            .first()
            .map_or(node.size().width, |content| content.size().width);
        let head_limits = layout::Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
        state.heads = heads
            .iter_mut()
            .zip(head_trees.iter_mut())
            .map(|(head, tree)| head.as_widget_mut().layout(tree, renderer, &head_limits))
            .collect();
        super::review_stack::record_heights(&sections(Layout::new(&node)));
        PINNED_HEIGHT.set(
            state
                .heads
                .iter()
                .map(|head| head.size().height)
                .fold(0.0, f32::max),
        );
        state.pin = compute_pin(
            &mut scroller[0],
            &mut scroller_tree[0],
            Layout::new(&node),
            renderer,
            &state.heads,
        );
        layout::Node::with_children(node.size(), vec![node])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let Tree {
            state, children, ..
        } = tree;
        let state = state.downcast_ref::<State>();
        let scroller = layout.child(0);
        self.children[0]
            .as_widget_mut()
            .operate(&mut children[0], scroller, renderer, operation);
        if let Some((index, top)) = state.pin {
            if let (Some(head), Some(tree), Some(node)) = (
                self.children.get_mut(index + 1),
                children.get_mut(index + 1),
                state.heads.get(index),
            ) {
                head.as_widget_mut().operate(
                    tree,
                    head_layout(scroller, node, top),
                    renderer,
                    operation,
                );
            }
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
        let scroller = layout.child(0);
        let over_head = self.over_head(tree.state.downcast_ref::<State>(), scroller, cursor);
        {
            let Tree {
                state, children, ..
            } = &mut *tree;
            let state = state.downcast_ref::<State>();
            if let Some((index, top)) = state.pin {
                if let (Some(head), Some(tree), Some(node)) = (
                    self.children.get_mut(index + 1),
                    children.get_mut(index + 1),
                    state.heads.get(index),
                ) {
                    head.as_widget_mut().update(
                        tree,
                        event,
                        head_layout(scroller, node, top),
                        cursor,
                        renderer,
                        clipboard,
                        shell,
                        viewport,
                    );
                }
            }
        }
        if shell.is_event_captured() {
            return;
        }
        let scroller_cursor =
            if over_head && !matches!(event, Event::Mouse(mouse::Event::WheelScrolled { .. })) {
                cursor.levitate()
            } else {
                cursor
            };
        let Tree {
            state, children, ..
        } = tree;
        self.children[0].as_widget_mut().update(
            &mut children[0],
            event,
            scroller,
            scroller_cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        let state = state.downcast_mut::<State>();
        let pin = compute_pin(
            &mut self.children[0],
            &mut children[0],
            scroller,
            renderer,
            &state.heads,
        );
        if pin != state.pin {
            state.pin = pin;
            shell.request_redraw();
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
        let state = tree.state.downcast_ref::<State>();
        let scroller = layout.child(0);
        let scroller_cursor = if self.over_head(state, scroller, cursor) {
            cursor.levitate()
        } else {
            cursor
        };
        self.children[0].as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            scroller,
            scroller_cursor,
            viewport,
        );
        let Some((index, top)) = state.pin else {
            return;
        };
        let (Some(head), Some(head_tree), Some(node)) = (
            self.children.get(index + 1),
            tree.children.get(index + 1),
            state.heads.get(index),
        ) else {
            return;
        };
        let Some(clip) = scroller.bounds().intersection(viewport) else {
            return;
        };
        renderer.with_layer(clip, |renderer| {
            head.as_widget().draw(
                head_tree,
                renderer,
                theme,
                style,
                head_layout(scroller, node, top),
                cursor,
                &clip,
            );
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
        let state = tree.state.downcast_ref::<State>();
        let scroller = layout.child(0);
        if self.over_head(state, scroller, cursor) {
            if let Some((index, top)) = state.pin {
                if let (Some(head), Some(head_tree), Some(node)) = (
                    self.children.get(index + 1),
                    tree.children.get(index + 1),
                    state.heads.get(index),
                ) {
                    return head.as_widget().mouse_interaction(
                        head_tree,
                        head_layout(scroller, node, top),
                        cursor,
                        viewport,
                        renderer,
                    );
                }
            }
        }
        self.children[0].as_widget().mouse_interaction(
            &tree.children[0],
            scroller,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.children[0].as_widget_mut().overlay(
            &mut tree.children[0],
            layout.child(0),
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: f32 = 30.0;

    #[test]
    fn no_head_is_pinned_until_the_first_section_scrolls_past_the_top() {
        let sections = [(0.0, 300.0), (300.0, 200.0)];
        assert_eq!(pin(&sections, 0.0, &[HEAD, HEAD]), None);
    }

    #[test]
    fn the_current_section_pins_its_head_and_the_next_head_pushes_it_up() {
        let sections = [(0.0, 300.0), (300.0, 200.0), (500.0, HEAD)];
        let heads = [HEAD, HEAD, HEAD];
        assert_eq!(pin(&sections, 100.0, &heads), Some((0, 0.0)));
        assert_eq!(pin(&sections, 280.0, &heads), Some((0, -10.0)));
        assert_eq!(pin(&sections, 300.0, &heads), None);
        assert_eq!(pin(&sections, 301.0, &heads), Some((1, 0.0)));
        assert_eq!(pin(&sections, 510.0, &heads), Some((2, -10.0)));
    }

    #[test]
    fn sections_without_a_matching_head_pin_nothing() {
        assert_eq!(pin(&[(0.0, 900.0)], 50.0, &[]), None);
    }
}
