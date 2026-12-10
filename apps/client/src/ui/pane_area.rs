//! The session's pane arrangement placed as the dashboard places it: every
//! pane at the rectangle `measure` gives it, 1px gutters that resize on drag,
//! headers that move panes onto drop targets, and the agent's hover grip.

use crate::pane_tree::{self, Axis, Gutter, Node, Pane, Placed, Position, Rect, HEAD_PX};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, tree, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Renderer as _, Shell};
use iced::{Border, Color, Element, Event, Length, Point, Rectangle, Shadow, Size, Vector};
use std::collections::{HashMap, HashSet};

/// Pointer travel before a header press becomes a move.
const MOVE_THRESHOLD_PX: f32 = 4.0;
/// How far up and left of the pointer the move ghost sits.
const GHOST_OFFSET_PX: f32 = 12.0;
/// Height of the agent grip's hover band before it opens to a header.
const GRIP_PX: f32 = 6.0;
/// How far either side of a gutter still grabs it.
pub(crate) const GUTTER_REACH_PX: f32 = 3.0;
const DROP_INSET_PX: f32 = 4.0;

/// Colors from the theme the area draws itself.
#[derive(Clone, Copy)]
pub struct Palette {
    pub line: Color,
    pub blue: Color,
}

/// Publishes a gutter drag: the split's path, its new shares, and whether the drag ended.
type ResizeHandler<'a, Message> = dyn Fn(Vec<usize>, Vec<f32>, bool) -> Message + 'a;

pub struct PaneArea<'a, Message> {
    tree: Node,
    root: Pane,
    panes: Vec<(Pane, Element<'a, Message>)>,
    grip: Option<Element<'a, Message>>,
    ghost: Vec<(Pane, Element<'a, Message>)>,
    collapsed: HashSet<Pane>,
    zoomed: Option<Pane>,
    palette: Palette,
    on_resize: Box<ResizeHandler<'a, Message>>,
    on_move: Box<dyn Fn(Pane, Pane, Position) -> Message + 'a>,
    on_zoom: Box<dyn Fn(Pane) -> Message + 'a>,
    on_focus: Box<dyn Fn(Pane) -> Message + 'a>,
}

#[allow(clippy::too_many_arguments)]
pub fn pane_area<'a, Message>(
    tree: Node,
    root: Pane,
    panes: Vec<(Pane, Element<'a, Message>)>,
    grip: Option<Element<'a, Message>>,
    ghost: HashMap<Pane, Element<'a, Message>>,
    collapsed: HashSet<Pane>,
    zoomed: Option<Pane>,
    palette: Palette,
    on_resize: impl Fn(Vec<usize>, Vec<f32>, bool) -> Message + 'a,
    on_move: impl Fn(Pane, Pane, Position) -> Message + 'a,
    on_zoom: impl Fn(Pane) -> Message + 'a,
    on_focus: impl Fn(Pane) -> Message + 'a,
) -> PaneArea<'a, Message> {
    let mut panes = panes;
    panes.sort_by_key(|(pane, _)| *pane);
    let mut ghost: Vec<_> = ghost.into_iter().collect();
    ghost.sort_by_key(|(pane, _)| *pane);
    PaneArea {
        tree,
        root,
        panes,
        grip,
        ghost,
        collapsed,
        zoomed,
        palette,
        on_resize: Box::new(on_resize),
        on_move: Box::new(on_move),
        on_zoom: Box::new(on_zoom),
        on_focus: Box::new(on_focus),
    }
}

#[derive(Default)]
struct State {
    hovered_gutter: Option<usize>,
    resizing: Option<Resizing>,
    pressed: Option<Press>,
    moving: Option<Moving>,
    grip_hovered: bool,
    last_header_click: Option<mouse::Click>,
}

struct Resizing {
    gutter: Gutter,
    origin: f32,
    shares: Option<Vec<f32>>,
}

struct Press {
    pane: Pane,
    origin: Point,
}

struct Moving {
    pane: Pane,
    cursor: Point,
    drop: Option<(Pane, Position)>,
}

struct Measured {
    panes: HashMap<Pane, Placed>,
    gutters: Vec<Gutter>,
}

impl<Message> PaneArea<'_, Message> {
    fn measure(&self, bounds: Rectangle) -> Measured {
        let mut panes = HashMap::new();
        let mut gutters = Vec::new();
        let collapsed = |pane: Pane| self.collapsed.contains(&pane);
        pane_tree::measure(
            &self.tree,
            Rect {
                x: bounds.x,
                y: bounds.y,
                w: bounds.width,
                h: bounds.height,
            },
            None,
            &mut Vec::new(),
            &collapsed,
            &mut panes,
            &mut gutters,
        );
        Measured { panes, gutters }
    }

    fn rect_of(&self, measured: &Measured, bounds: Rectangle, pane: Pane) -> Option<Rect> {
        if self.zoomed == Some(pane) {
            return Some(Rect {
                x: bounds.x,
                y: bounds.y,
                w: bounds.width,
                h: bounds.height,
            });
        }
        measured.panes.get(&pane).map(|placed| placed.rect)
    }

    fn shown(&self, pane: Pane) -> bool {
        self.zoomed.is_none_or(|zoomed| zoomed == pane)
    }

    fn grip_rect(&self, measured: &Measured, bounds: Rectangle, open: bool) -> Option<Rectangle> {
        self.grip.as_ref()?;
        if !self.shown(self.root) || self.tree.leaf() == Some(self.root) {
            return None;
        }
        let rect = self.rect_of(measured, bounds, self.root)?;
        Some(Rectangle {
            x: rect.x,
            y: rect.y,
            width: rect.w,
            height: if open { HEAD_PX } else { GRIP_PX },
        })
    }

    fn gutter_at(&self, measured: &Measured, point: Point) -> Option<usize> {
        if self.zoomed.is_some() {
            return None;
        }
        measured.gutters.iter().position(|gutter| {
            let r = gutter.rect;
            let reach = match gutter.axis {
                Axis::Row => Rect {
                    x: r.x - GUTTER_REACH_PX,
                    w: r.w + GUTTER_REACH_PX * 2.0,
                    ..r
                },
                Axis::Column => Rect {
                    y: r.y - GUTTER_REACH_PX,
                    h: r.h + GUTTER_REACH_PX * 2.0,
                    ..r
                },
            };
            reach.contains(point.x, point.y)
        })
    }

    fn header_at(
        &self,
        measured: &Measured,
        bounds: Rectangle,
        point: Point,
        grip: bool,
    ) -> Option<Pane> {
        if grip {
            if let Some(rect) = self.grip_rect(measured, bounds, true) {
                if rect.contains(point) {
                    return Some(self.root);
                }
            }
        }
        self.panes.iter().find_map(|(pane, _)| {
            if *pane == self.root || !self.shown(*pane) {
                return None;
            }
            let rect = self.rect_of(measured, bounds, *pane)?;
            let sideways = self.collapsed.contains(pane)
                && measured.panes.get(pane).and_then(|p| p.axis) == Some(Axis::Row);
            let head = Rect {
                h: if sideways {
                    rect.h
                } else {
                    HEAD_PX.min(rect.h)
                },
                ..rect
            };
            head.contains(point.x, point.y).then_some(*pane)
        })
    }

    fn drop_at(&self, measured: &Measured, source: Pane, point: Point) -> Option<(Pane, Position)> {
        measured.panes.iter().find_map(|(target, placed)| {
            let rect = placed.rect;
            if *target == source || !rect.contains(point.x, point.y) {
                return None;
            }
            let x = (point.x - rect.x) / if rect.w == 0.0 { 1.0 } else { rect.w };
            let y = (point.y - rect.y) / if rect.h == 0.0 { 1.0 } else { rect.h };
            Some((*target, pane_tree::position_at(x, y)))
        })
    }

    fn children_layouts<'b>(&self, layout: Layout<'b>) -> impl Iterator<Item = Layout<'b>> {
        layout.children()
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for PaneArea<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        let mut children: Vec<Tree> = self.panes.iter().map(|(_, e)| Tree::new(e)).collect();
        if let Some(grip) = &self.grip {
            children.push(Tree::new(grip));
        }
        children.extend(self.ghost.iter().map(|(_, e)| Tree::new(e)));
        children
    }

    fn diff(&self, tree: &mut Tree) {
        let mut elements: Vec<&Element<'_, Message>> = self.panes.iter().map(|(_, e)| e).collect();
        if let Some(grip) = &self.grip {
            elements.push(grip);
        }
        elements.extend(self.ghost.iter().map(|(_, e)| e));
        tree.diff_children(&elements);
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
        let size = limits.max();
        let bounds = Rectangle::with_size(size);
        let measured = self.measure(bounds);
        let mut nodes = Vec::new();
        let rects: Vec<Rect> = self
            .panes
            .iter()
            .map(|(pane, _)| {
                self.rect_of(&measured, bounds, *pane).unwrap_or(Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 0.0,
                    h: 0.0,
                })
            })
            .collect();
        for (index, ((_, element), rect)) in self.panes.iter_mut().zip(rects).enumerate() {
            let limits = layout::Limits::new(Size::ZERO, Size::new(rect.w, rect.h))
                .width(rect.w)
                .height(rect.h);
            let node = element
                .as_widget_mut()
                .layout(&mut tree.children[index], renderer, &limits)
                .move_to(Point::new(rect.x, rect.y));
            nodes.push(node);
        }
        let grip_index = self.panes.len();
        let rect = self.rect_of(&measured, bounds, self.root).unwrap_or(Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        });
        if let Some(grip) = self.grip.as_mut() {
            let limits = layout::Limits::new(Size::ZERO, Size::new(rect.w, HEAD_PX))
                .width(rect.w)
                .height(HEAD_PX);
            nodes.push(
                grip.as_widget_mut()
                    .layout(&mut tree.children[grip_index], renderer, &limits)
                    .move_to(Point::new(rect.x, rect.y)),
            );
        }
        layout::Node::with_children(size, nodes)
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
        let bounds = layout.bounds();
        let measured = self.measure(bounds);
        let state = tree.state.downcast_mut::<State>();
        let point = cursor.position();

        if let Some(resizing) = &mut state.resizing {
            match event {
                Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    let along = match resizing.gutter.axis {
                        Axis::Row => position.x,
                        Axis::Column => position.y,
                    };
                    let shares =
                        pane_tree::resized_shares(&resizing.gutter, along - resizing.origin);
                    shell.publish((self.on_resize)(
                        resizing.gutter.path.clone(),
                        shares.clone(),
                        false,
                    ));
                    resizing.shares = Some(shares);
                    shell.capture_event();
                    return;
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    let resizing = state.resizing.take().unwrap();
                    if let Some(shares) = resizing.shares {
                        shell.publish((self.on_resize)(resizing.gutter.path, shares, true));
                    }
                    shell.capture_event();
                    return;
                }
                _ => {}
            }
        }

        if let Some(press) = &state.pressed {
            match event {
                Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    let started = state.moving.is_some()
                        || position.distance(press.origin) >= MOVE_THRESHOLD_PX;
                    if started {
                        let drop = self.drop_at(&measured, press.pane, *position);
                        state.moving = Some(Moving {
                            pane: press.pane,
                            cursor: *position,
                            drop,
                        });
                        shell.request_redraw();
                        shell.capture_event();
                        return;
                    }
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    let pane = press.pane;
                    state.pressed = None;
                    if let Some(moving) = state.moving.take() {
                        if let Some((target, position)) = moving.drop {
                            shell.publish((self.on_move)(pane, target, position));
                        }
                        shell.request_redraw();
                        shell.capture_event();
                        return;
                    }
                }
                _ => {}
            }
        }

        if let Event::Mouse(mouse::Event::CursorMoved { position }) = event {
            let hovered = self.gutter_at(&measured, *position);
            if hovered != state.hovered_gutter {
                state.hovered_gutter = hovered;
                shell.request_redraw();
            }
            let grip = self
                .grip_rect(&measured, bounds, state.grip_hovered)
                .is_some_and(|rect| rect.contains(*position));
            if grip != state.grip_hovered {
                state.grip_hovered = grip;
                shell.invalidate_layout();
                shell.request_redraw();
            }
        }
        if let Event::Mouse(mouse::Event::CursorLeft) = event {
            state.hovered_gutter = None;
            state.grip_hovered = false;
        }

        if let (Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)), Some(point)) =
            (event, point)
        {
            if let Some(index) = self.gutter_at(&measured, point) {
                let gutter = measured.gutters[index].clone();
                let origin = match gutter.axis {
                    Axis::Row => point.x,
                    Axis::Column => point.y,
                };
                state.resizing = Some(Resizing {
                    gutter,
                    origin,
                    shares: None,
                });
                shell.capture_event();
                return;
            }
        }

        if let (Event::Mouse(mouse::Event::ButtonPressed(_)), Some(point)) = (event, point) {
            let focused = self.panes.iter().find_map(|(pane, _)| {
                (self.shown(*pane)
                    && self
                        .rect_of(&measured, bounds, *pane)
                        .is_some_and(|rect| rect.contains(point.x, point.y)))
                .then_some(*pane)
            });
            if let Some(pane) = focused {
                shell.publish((self.on_focus)(pane));
            }
        }
        let grip_open = state.grip_hovered;
        let mut children = tree.children.iter_mut();
        let mut layouts = self.children_layouts(layout);
        let mut pane_trees: Vec<&mut Tree> = Vec::new();
        for _ in 0..self.panes.len() {
            pane_trees.push(children.next().unwrap());
        }
        let grip_tree = children.next();
        let pane_layouts: Vec<Layout<'_>> = (0..self.panes.len())
            .map(|_| layouts.next().unwrap())
            .collect();
        let grip_layout = layouts.next();

        if let (Some(grip), Some(grip_tree), Some(grip_layout)) =
            (&mut self.grip, grip_tree, grip_layout)
        {
            if grip_open {
                grip.as_widget_mut().update(
                    grip_tree,
                    event,
                    grip_layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
            }
        }
        let grip_hit = point.is_some_and(|point| {
            self.grip_rect(&measured, bounds, grip_open)
                .is_some_and(|rect| rect.contains(point))
        });
        for (((pane, element), child), child_layout) in
            self.panes.iter_mut().zip(pane_trees).zip(pane_layouts)
        {
            if self.zoomed.is_some_and(|zoomed| zoomed != *pane) {
                continue;
            }
            let blocked = grip_hit && *pane == self.root && matches!(event, Event::Mouse(_));
            let child_cursor = if blocked {
                mouse::Cursor::Unavailable
            } else {
                cursor
            };
            element.as_widget_mut().update(
                child,
                event,
                child_layout,
                child_cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }

        if shell.is_event_captured() {
            return;
        }
        if let (Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)), Some(point)) =
            (event, point)
        {
            if let Some(pane) = self.header_at(&measured, bounds, point, grip_open || grip_hit) {
                let click = mouse::Click::new(point, mouse::Button::Left, state.last_header_click);
                state.last_header_click = Some(click);
                if click.kind() == mouse::click::Kind::Double {
                    if !self.collapsed.contains(&pane) {
                        shell.publish((self.on_zoom)(pane));
                    }
                    shell.capture_event();
                    return;
                }
                if self.zoomed.is_none() {
                    state.pressed = Some(Press {
                        pane,
                        origin: point,
                    });
                }
                shell.capture_event();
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
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let measured = self.measure(bounds);
        if state.moving.is_some() {
            return mouse::Interaction::Grabbing;
        }
        let gutter = state
            .resizing
            .as_ref()
            .map(|resizing| resizing.gutter.axis)
            .or_else(|| {
                cursor
                    .position()
                    .and_then(|point| self.gutter_at(&measured, point))
                    .map(|index| measured.gutters[index].axis)
            });
        match gutter {
            Some(Axis::Row) => return mouse::Interaction::ResizingHorizontally,
            Some(Axis::Column) => return mouse::Interaction::ResizingVertically,
            None => {}
        }
        let mut layouts = layout.children();
        let grip_layout = layout.children().nth(self.panes.len());
        if state.grip_hovered {
            if let (Some(grip), Some(grip_layout)) = (&self.grip, grip_layout) {
                let interaction = grip.as_widget().mouse_interaction(
                    &tree.children[self.panes.len()],
                    grip_layout,
                    cursor,
                    viewport,
                    renderer,
                );
                return if interaction == mouse::Interaction::None {
                    mouse::Interaction::Grab
                } else {
                    interaction
                };
            }
        }
        for (index, (pane, element)) in self.panes.iter().enumerate() {
            let child_layout = layouts.next().unwrap();
            if !self.shown(*pane)
                || !child_layout
                    .bounds()
                    .contains(cursor.position().unwrap_or(Point::new(-1.0, -1.0)))
            {
                continue;
            }
            let interaction = element.as_widget().mouse_interaction(
                &tree.children[index],
                child_layout,
                cursor,
                viewport,
                renderer,
            );
            if interaction != mouse::Interaction::None {
                return interaction;
            }
            if cursor
                .position()
                .is_some_and(|point| self.header_at(&measured, bounds, point, false) == Some(*pane))
            {
                return mouse::Interaction::Grab;
            }
        }
        mouse::Interaction::None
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
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let measured = self.measure(bounds);
        let mut layouts = layout.children();
        for (index, (pane, element)) in self.panes.iter().enumerate() {
            let child_layout = layouts.next().unwrap();
            if !self.shown(*pane) {
                continue;
            }
            let moving = state.moving.as_ref().is_some_and(|m| m.pane == *pane);
            let draw = |renderer: &mut iced::Renderer| {
                element.as_widget().draw(
                    &tree.children[index],
                    renderer,
                    theme,
                    style,
                    child_layout,
                    cursor,
                    &child_layout.bounds(),
                )
            };
            renderer.with_layer(child_layout.bounds(), draw);
            if moving {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: child_layout.bounds(),
                        ..Default::default()
                    },
                    Color {
                        a: 0.4,
                        ..self.palette.line
                    },
                );
            }
        }
        if self.zoomed.is_none() {
            let active = state
                .resizing
                .as_ref()
                .map(|r| (r.gutter.path.clone(), r.gutter.index))
                .or_else(|| {
                    state
                        .hovered_gutter
                        .and_then(|i| measured.gutters.get(i))
                        .map(|g| (g.path.clone(), g.index))
                });
            renderer.with_layer(bounds, |renderer| {
                for gutter in &measured.gutters {
                    let hot = active.as_ref().is_some_and(|(path, index)| {
                        *path == gutter.path && *index == gutter.index
                    });
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle {
                                x: gutter.rect.x,
                                y: gutter.rect.y,
                                width: gutter.rect.w,
                                height: gutter.rect.h,
                            },
                            ..Default::default()
                        },
                        if hot {
                            self.palette.blue
                        } else {
                            self.palette.line
                        },
                    );
                }
            });
        }
        if let (Some(grip), Some(grip_layout)) =
            (&self.grip, layout.children().nth(self.panes.len()))
        {
            let moving = state.moving.as_ref().is_some_and(|m| m.pane == self.root);
            if (state.grip_hovered || moving) && self.grip_rect(&measured, bounds, true).is_some() {
                renderer.with_layer(grip_layout.bounds(), |renderer| {
                    grip.as_widget().draw(
                        &tree.children[self.panes.len()],
                        renderer,
                        theme,
                        style,
                        grip_layout,
                        cursor,
                        &grip_layout.bounds(),
                    );
                });
            }
        }
        let Some(moving) = &state.moving else {
            return;
        };
        if let Some((target, position)) = moving.drop {
            if let Some(placed) = measured.panes.get(&target) {
                let r = placed.rect;
                let target = Rectangle {
                    x: r.x,
                    y: r.y,
                    width: r.w,
                    height: r.h,
                };
                renderer.with_layer(bounds, |renderer| {
                    draw_drop(renderer, &self.palette, target, position);
                });
            }
        }
        let _ = viewport;
        let _ = moving.cursor;
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        let state = tree.state.downcast_ref::<State>();
        let ghost_at = state
            .moving
            .as_ref()
            .map(|moving| (moving.pane, moving.cursor));
        let (state_tree, children) = (&tree.state, &mut tree.children);
        let _ = state_tree;
        let mut overlays = Vec::new();
        let mut layouts = layout.children();
        let count = self.panes.len();
        let (pane_trees, rest) = children.split_at_mut(count);
        let (grip_trees, ghost_trees) = rest.split_at_mut(usize::from(self.grip.is_some()));
        for ((pane, element), child) in self.panes.iter_mut().zip(pane_trees.iter_mut()) {
            let child_layout = layouts.next().unwrap();
            if self.zoomed.is_some_and(|zoomed| zoomed != *pane) {
                continue;
            }
            if let Some(overlay) = element.as_widget_mut().overlay(
                child,
                child_layout,
                renderer,
                viewport,
                translation,
            ) {
                overlays.push(overlay);
            }
        }
        if let (Some(grip), Some(grip_tree), Some(grip_layout)) =
            (&mut self.grip, grip_trees.first_mut(), layouts.next())
        {
            if let Some(overlay) = grip.as_widget_mut().overlay(
                grip_tree,
                grip_layout,
                renderer,
                viewport,
                translation,
            ) {
                overlays.push(overlay);
            }
        }
        if let Some((pane, cursor)) = ghost_at {
            if let Some(((_, ghost), tree)) = self
                .ghost
                .iter_mut()
                .zip(ghost_trees.iter_mut())
                .find(|((key, _), _)| *key == pane)
            {
                overlays.push(overlay::Element::new(Box::new(Ghost {
                    ghost,
                    tree,
                    at: Point::new(cursor.x - GHOST_OFFSET_PX, cursor.y - GHOST_OFFSET_PX)
                        + translation,
                })));
            }
        }
        (!overlays.is_empty()).then(|| overlay::Group::with_children(overlays).overlay())
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        let mut layouts = layout.children();
        for ((_, element), child) in self.panes.iter_mut().zip(tree.children.iter_mut()) {
            let child_layout = layouts.next().unwrap();
            element
                .as_widget_mut()
                .operate(child, child_layout, renderer, operation);
        }
    }
}

/// `.ap-drop-target` and its `.pane-drop-region` for a move hovering `target`.
fn draw_drop(
    renderer: &mut iced::Renderer,
    palette: &Palette,
    target: Rectangle,
    position: Position,
) {
    let glow = Color {
        a: 0.18,
        ..palette.blue
    };
    renderer.fill_quad(
        renderer::Quad {
            bounds: target,
            border: Border {
                color: palette.blue,
                width: 1.0,
                radius: 0.0.into(),
            },
            shadow: Shadow {
                color: glow,
                offset: Vector::ZERO,
                blur_radius: 36.0,
            },
            ..Default::default()
        },
        Color::TRANSPARENT,
    );
    let inner = Rectangle {
        x: target.x + DROP_INSET_PX,
        y: target.y + DROP_INSET_PX,
        width: (target.width - DROP_INSET_PX * 2.0).max(0.0),
        height: (target.height - DROP_INSET_PX * 2.0).max(0.0),
    };
    let (left, top, width, height) = match position {
        Position::Left => (0.0, 0.0, 0.5, 1.0),
        Position::Right => (0.5, 0.0, 0.5, 1.0),
        Position::Above => (0.0, 0.0, 1.0, 0.5),
        Position::Below => (0.0, 0.5, 1.0, 0.5),
        Position::Swap => (0.0, 0.0, 1.0, 1.0),
    };
    renderer.fill_quad(
        renderer::Quad {
            bounds: Rectangle {
                x: inner.x + inner.width * left,
                y: inner.y + inner.height * top,
                width: inner.width * width,
                height: inner.height * height,
            },
            border: Border {
                color: palette.blue,
                width: 2.0,
                radius: 10.0.into(),
            },
            shadow: Shadow {
                color: Color {
                    a: 0.14,
                    ..palette.blue
                },
                offset: Vector::ZERO,
                blur_radius: 36.0,
            },
            ..Default::default()
        },
        Color {
            a: 0.18,
            ..palette.blue
        },
    );
}

/// The `.pane-drag-ghost` label following the pointer during a move.
struct Ghost<'a, 'b, Message> {
    ghost: &'b mut Element<'a, Message>,
    tree: &'b mut Tree,
    at: Point,
}

impl<Message> overlay::Overlay<Message, iced::Theme, iced::Renderer> for Ghost<'_, '_, Message> {
    fn layout(&mut self, renderer: &iced::Renderer, bounds: Size) -> layout::Node {
        self.ghost
            .as_widget_mut()
            .layout(
                self.tree,
                renderer,
                &layout::Limits::new(Size::ZERO, bounds),
            )
            .move_to(self.at)
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        self.ghost.as_widget().draw(
            self.tree,
            renderer,
            theme,
            style,
            layout,
            cursor,
            &layout.bounds(),
        );
    }
}

impl<'a, Message: 'a> From<PaneArea<'a, Message>> for Element<'a, Message> {
    fn from(area: PaneArea<'a, Message>) -> Self {
        Element::new(area)
    }
}
