//! The session's pane arrangement as the controller stores it: an n-ary tree
//! of rows and columns whose children carry percentage shares. Layout, resize
//! and move follow the dashboard so both clients place panes identically.

use std::collections::HashMap;

/// Pixels a pane header takes, and all a collapsed pane keeps on its axis.
pub const HEAD_PX: f32 = 24.0;
/// Width of the divider between panes.
pub const GUTTER_PX: f32 = 1.0;
const FULL_SHARE: f32 = 100.0;
/// How far into a pane, as a fraction of its size, an edge drop reaches.
const EDGE_BAND: f32 = 0.28;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    Row,
    Column,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Pane(u32);

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Leaf {
        pane: Pane,
        size: Option<f32>,
    },
    Split {
        axis: Axis,
        items: Vec<Node>,
        size: Option<f32>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    Left,
    Right,
    Above,
    Below,
    Swap,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub rect: Rect,
    /// The axis of the split holding the pane, which turns a collapsed pane
    /// sideways when it is a row.
    pub axis: Option<Axis>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gutter {
    pub axis: Axis,
    pub rect: Rect,
    pub path: Vec<usize>,
    pub index: usize,
    pub shares: Vec<f32>,
    pub lengths: Vec<f32>,
}

impl Node {
    fn size(&self) -> Option<f32> {
        match self {
            Node::Leaf { size, .. } | Node::Split { size, .. } => *size,
        }
    }

    fn with_size(mut self, value: Option<f32>) -> Self {
        match &mut self {
            Node::Leaf { size, .. } | Node::Split { size, .. } => *size = value,
        }
        self
    }

    fn share(&self, count: usize) -> f32 {
        self.size().unwrap_or(FULL_SHARE / count as f32)
    }

    pub fn leaf(&self) -> Option<Pane> {
        match self {
            Node::Leaf { pane, .. } => Some(*pane),
            Node::Split { .. } => None,
        }
    }

    fn holds(&self, target: Pane) -> bool {
        match self {
            Node::Leaf { pane, .. } => *pane == target,
            Node::Split { items, .. } => items.iter().any(|item| item.holds(target)),
        }
    }

    pub fn panes(&self, out: &mut Vec<Pane>) {
        match self {
            Node::Leaf { pane, .. } => out.push(*pane),
            Node::Split { items, .. } => items.iter().for_each(|item| item.panes(out)),
        }
    }
}

fn round(value: f32) -> f32 {
    (value * 10.0).round() / 10.0
}

fn rescaled(items: &[Node], original: usize) -> Vec<Node> {
    let total: f32 = items.iter().map(|item| item.share(original)).sum();
    let total = if total == 0.0 { 1.0 } else { total };
    items
        .iter()
        .map(|item| {
            let share = round(item.share(original) / total * FULL_SHARE);
            item.clone().with_size(Some(share))
        })
        .collect()
}

/// Lays the tree out in pixels: a collapsed pane keeps only its header along
/// its parent's axis, and the rest share what remains by their sizes.
pub fn measure(
    node: &Node,
    rect: Rect,
    axis: Option<Axis>,
    path: &mut Vec<usize>,
    collapsed: &dyn Fn(Pane) -> bool,
    panes: &mut HashMap<Pane, Placed>,
    gutters: &mut Vec<Gutter>,
) {
    let (split_axis, items) = match node {
        Node::Leaf { pane, .. } => {
            panes.insert(*pane, Placed { rect, axis });
            return;
        }
        Node::Split { axis, items, .. } => (*axis, items),
    };
    let horizontal = split_axis == Axis::Row;
    let count = items.len();
    let length =
        if horizontal { rect.w } else { rect.h } - GUTTER_PX * count.saturating_sub(1) as f32;
    let shares: Vec<f32> = items.iter().map(|item| item.share(count)).collect();
    let folded: Vec<bool> = items
        .iter()
        .map(|item| item.leaf().is_some_and(collapsed))
        .collect();
    let fixed = folded.iter().filter(|f| **f).count() as f32 * HEAD_PX;
    let flex: f32 = shares
        .iter()
        .zip(&folded)
        .filter(|(_, f)| !**f)
        .map(|(share, _)| share)
        .sum();
    let flex = if flex == 0.0 { 1.0 } else { flex };
    let lengths: Vec<f32> = shares
        .iter()
        .zip(&folded)
        .map(|(share, f)| {
            if *f {
                HEAD_PX
            } else {
                ((length - fixed) * share / flex).max(0.0)
            }
        })
        .collect();
    let mut offset = if horizontal { rect.x } else { rect.y };
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            let gutter = if horizontal {
                Rect {
                    x: offset,
                    y: rect.y,
                    w: GUTTER_PX,
                    h: rect.h,
                }
            } else {
                Rect {
                    x: rect.x,
                    y: offset,
                    w: rect.w,
                    h: GUTTER_PX,
                }
            };
            if !folded[index - 1] && !folded[index] {
                gutters.push(Gutter {
                    axis: split_axis,
                    rect: gutter,
                    path: path.clone(),
                    index: index - 1,
                    shares: shares.clone(),
                    lengths: lengths.clone(),
                });
            }
            offset += GUTTER_PX;
        }
        let size = lengths[index];
        let child = if horizontal {
            Rect {
                x: offset,
                y: rect.y,
                w: size,
                h: rect.h,
            }
        } else {
            Rect {
                x: rect.x,
                y: offset,
                w: rect.w,
                h: size,
            }
        };
        path.push(index);
        measure(
            item,
            child,
            Some(split_axis),
            path,
            collapsed,
            panes,
            gutters,
        );
        path.pop();
        offset += size;
    }
}

/// Where a drop at these fractions of a pane's width and height lands.
pub fn position_at(x: f32, y: f32) -> Position {
    let mut edges = [
        (Position::Left, x),
        (Position::Right, 1.0 - x),
        (Position::Above, y),
        (Position::Below, 1.0 - y),
    ];
    edges.sort_by(|a, b| a.1.total_cmp(&b.1));
    if edges[0].1 < EDGE_BAND {
        edges[0].0
    } else {
        Position::Swap
    }
}

/// The new shares for the pair beside `gutter` when it is dragged `delta`
/// pixels, keeping two headers' room on either side.
pub fn resized_shares(gutter: &Gutter, delta: f32) -> Vec<f32> {
    let a = gutter.lengths[gutter.index];
    let b = gutter.lengths[gutter.index + 1];
    let pair = gutter.shares[gutter.index] + gutter.shares[gutter.index + 1];
    let first = (a + delta).max(HEAD_PX * 2.0).min(a + b - HEAD_PX * 2.0);
    let mut next = gutter.shares.clone();
    next[gutter.index] = round(first / (a + b) * pair);
    next[gutter.index + 1] = round(pair - next[gutter.index]);
    next
}

/// The tree with the children at `path` given `shares`.
pub fn with_sizes(node: &Node, path: &[usize], shares: &[f32]) -> Node {
    match (node, path.split_first()) {
        (Node::Split { axis, items, size }, None) => Node::Split {
            axis: *axis,
            size: *size,
            items: items
                .iter()
                .zip(shares)
                .map(|(item, share)| item.clone().with_size(Some(*share)))
                .collect(),
        },
        (Node::Split { axis, items, size }, Some((index, rest))) => Node::Split {
            axis: *axis,
            size: *size,
            items: items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    if i == *index {
                        with_sizes(item, rest, shares)
                    } else {
                        item.clone()
                    }
                })
                .collect(),
        },
        _ => node.clone(),
    }
}

fn swap_leaves(node: &Node, a: Pane, b: Pane) -> Node {
    match node {
        Node::Leaf { pane, size } => Node::Leaf {
            pane: if *pane == a {
                b
            } else if *pane == b {
                a
            } else {
                *pane
            },
            size: *size,
        },
        Node::Split { axis, items, size } => Node::Split {
            axis: *axis,
            size: *size,
            items: items.iter().map(|item| swap_leaves(item, a, b)).collect(),
        },
    }
}

/// Removes a leaf and merges away any split left with one child or nested in
/// a split of its own axis.
fn remove_leaf(node: &Node, id: Pane) -> Option<Node> {
    let (axis, items, size) = match node {
        Node::Leaf { pane, .. } => return (*pane != id).then(|| node.clone()),
        Node::Split { axis, items, size } => (*axis, items, *size),
    };
    let kept: Vec<Node> = items
        .iter()
        .filter_map(|item| remove_leaf(item, id))
        .collect();
    match kept.len() {
        0 => return None,
        1 => return Some(kept.into_iter().next().unwrap().with_size(size)),
        _ => {}
    }
    let mut flattened = Vec::new();
    for item in rescaled(&kept, items.len()) {
        match &item {
            Node::Split {
                axis: inner,
                items: children,
                ..
            } if *inner == axis => {
                let outer = item.size().unwrap_or_default();
                for child in rescaled(children, children.len()) {
                    let share = round(child.size().unwrap_or_default() * outer / FULL_SHARE);
                    flattened.push(child.with_size(Some(share)));
                }
            }
            _ => flattened.push(item),
        }
    }
    Some(Node::Split {
        axis,
        items: flattened,
        size,
    })
}

fn insert_beside(node: &Node, target: Pane, source: Pane, axis: Axis, before: bool) -> Node {
    match node {
        Node::Leaf { pane, size } => {
            if *pane != target {
                return node.clone();
            }
            let moved = Node::Leaf {
                pane: source,
                size: Some(FULL_SHARE / 2.0),
            };
            let kept = Node::Leaf {
                pane: target,
                size: Some(FULL_SHARE / 2.0),
            };
            Node::Split {
                axis,
                items: if before {
                    vec![moved, kept]
                } else {
                    vec![kept, moved]
                },
                size: *size,
            }
        }
        Node::Split {
            axis: split,
            items,
            size,
        } => {
            if *split == axis {
                if let Some(index) = items.iter().position(|item| item.leaf() == Some(target)) {
                    let mut next = rescaled(items, items.len());
                    let half = round(next[index].size().unwrap_or_default() / 2.0);
                    next[index] = next[index].clone().with_size(Some(half));
                    next.insert(
                        if before { index } else { index + 1 },
                        Node::Leaf {
                            pane: source,
                            size: Some(half),
                        },
                    );
                    return Node::Split {
                        axis: *split,
                        items: next,
                        size: *size,
                    };
                }
            }
            Node::Split {
                axis: *split,
                size: *size,
                items: items
                    .iter()
                    .map(|item| insert_beside(item, target, source, axis, before))
                    .collect(),
            }
        }
    }
}

fn placement(position: Position) -> (Axis, bool) {
    match position {
        Position::Left => (Axis::Row, true),
        Position::Right | Position::Swap => (Axis::Row, false),
        Position::Above => (Axis::Column, true),
        Position::Below => (Axis::Column, false),
    }
}

/// The tree with a new leaf `id` beside `target`.
pub fn insert_pane(tree: &Node, id: Pane, target: Pane, position: Position) -> Node {
    let (axis, before) = placement(position);
    insert_beside(tree, target, id, axis, before)
}

/// The tree with `source` moved beside `target`, or the two exchanged.
pub fn move_pane(tree: &Node, source: Pane, target: Pane, position: Position) -> Node {
    if source == target || !tree.holds(source) || !tree.holds(target) {
        return tree.clone();
    }
    if position == Position::Swap {
        return swap_leaves(tree, source, target);
    }
    let Some(removed) = remove_leaf(tree, source) else {
        return tree.clone();
    };
    let (axis, before) = placement(position);
    insert_beside(&removed, target, source, axis, before)
}

/// Panes keyed by stable handles over the shared tree, with the local zoom.
#[derive(Clone, Debug)]
pub struct State<T> {
    tree: Node,
    views: HashMap<Pane, T>,
    next: u32,
    maximized: Option<Pane>,
}

impl<T> State<T> {
    pub fn new(view: T) -> (Self, Pane) {
        let pane = Pane(0);
        (
            Self {
                tree: Node::Leaf { pane, size: None },
                views: HashMap::from([(pane, view)]),
                next: 1,
                maximized: None,
            },
            pane,
        )
    }

    /// Builds a state from a tree whose leaves carry their views.
    pub fn from_tree(tree: Tree<T>) -> Self {
        let mut state = Self {
            tree: Node::Leaf {
                pane: Pane(0),
                size: None,
            },
            views: HashMap::new(),
            next: 0,
            maximized: None,
        };
        state.tree = state.adopt(tree);
        state
    }

    fn adopt(&mut self, tree: Tree<T>) -> Node {
        match tree {
            Tree::Leaf(view, size) => {
                let pane = Pane(self.next);
                self.next += 1;
                self.views.insert(pane, view);
                Node::Leaf { pane, size }
            }
            Tree::Split(axis, items, size) => Node::Split {
                axis,
                size,
                items: items.into_iter().map(|item| self.adopt(item)).collect(),
            },
        }
    }

    pub fn tree(&self) -> &Node {
        &self.tree
    }

    pub fn get(&self, pane: Pane) -> Option<&T> {
        self.views.get(&pane)
    }

    pub fn len(&self) -> usize {
        self.views.len()
    }

    /// Panes in tree order.
    pub fn iter(&self) -> impl Iterator<Item = (Pane, &T)> {
        let mut order = Vec::new();
        self.tree.panes(&mut order);
        order
            .into_iter()
            .filter_map(move |pane| Some((pane, self.views.get(&pane)?)))
    }

    pub fn maximized(&self) -> Option<Pane> {
        self.maximized.filter(|pane| self.views.contains_key(pane))
    }

    pub fn maximize(&mut self, pane: Pane) {
        if self.views.contains_key(&pane) {
            self.maximized = Some(pane);
        }
    }

    pub fn restore(&mut self) {
        self.maximized = None;
    }

    /// Removes a pane, returning its view and a remaining pane to focus.
    pub fn close(&mut self, pane: Pane) -> Option<(T, Pane)> {
        let tree = remove_leaf(&self.tree, pane)?;
        let mut left = Vec::new();
        tree.panes(&mut left);
        let sibling = *left.first()?;
        self.tree = tree;
        if self.maximized == Some(pane) {
            self.maximized = None;
        }
        Some((self.views.remove(&pane)?, sibling))
    }

    /// Adds `view` beside `target`.
    pub fn split(&mut self, position: Position, target: Pane, view: T) -> Option<Pane> {
        if !self.tree.holds(target) {
            return None;
        }
        let pane = Pane(self.next);
        self.next += 1;
        self.tree = insert_pane(&self.tree, pane, target, position);
        self.views.insert(pane, view);
        Some(pane)
    }

    pub fn move_pane(&mut self, source: Pane, target: Pane, position: Position) {
        self.tree = move_pane(&self.tree, source, target, position);
    }

    pub fn resize(&mut self, path: &[usize], shares: &[f32]) {
        self.tree = with_sizes(&self.tree, path, shares);
    }

    /// The tree with each leaf's view mapped, for saving or comparing.
    pub fn map<U>(&self, f: &dyn Fn(&T) -> Option<U>) -> Option<Tree<U>> {
        fn walk<T, U>(
            node: &Node,
            views: &HashMap<Pane, T>,
            f: &dyn Fn(&T) -> Option<U>,
        ) -> Option<Tree<U>> {
            match node {
                Node::Leaf { pane, size } => Some(Tree::Leaf(f(views.get(pane)?)?, *size)),
                Node::Split { axis, items, size } => Some(Tree::Split(
                    *axis,
                    items
                        .iter()
                        .map(|item| walk(item, views, f))
                        .collect::<Option<_>>()?,
                    *size,
                )),
            }
        }
        walk(&self.tree, &self.views, f)
    }
}

/// A tree described by its leaves' contents, before panes get handles.
#[derive(Clone, Debug, PartialEq)]
pub enum Tree<T> {
    Leaf(T, Option<f32>),
    Split(Axis, Vec<Tree<T>>, Option<f32>),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(n: u32, size: Option<f32>) -> Node {
        Node::Leaf {
            pane: Pane(n),
            size,
        }
    }

    fn row(items: Vec<Node>, size: Option<f32>) -> Node {
        Node::Split {
            axis: Axis::Row,
            items,
            size,
        }
    }

    fn column(items: Vec<Node>, size: Option<f32>) -> Node {
        Node::Split {
            axis: Axis::Column,
            items,
            size,
        }
    }

    fn layout(
        tree: &Node,
        w: f32,
        h: f32,
        collapsed: &[u32],
    ) -> (HashMap<Pane, Placed>, Vec<Gutter>) {
        let mut panes = HashMap::new();
        let mut gutters = Vec::new();
        let folded = |pane: Pane| collapsed.contains(&pane.0);
        measure(
            tree,
            Rect {
                x: 0.0,
                y: 0.0,
                w,
                h,
            },
            None,
            &mut Vec::new(),
            &folded,
            &mut panes,
            &mut gutters,
        );
        (panes, gutters)
    }

    #[test]
    fn a_row_divides_the_width_less_one_pixel_gutters_by_share() {
        let tree = row(vec![leaf(0, None), leaf(1, None)], None);
        let (panes, gutters) = layout(&tree, 976.0, 722.0, &[]);
        assert_eq!(
            panes[&Pane(0)].rect,
            Rect {
                x: 0.0,
                y: 0.0,
                w: 487.5,
                h: 722.0
            }
        );
        assert_eq!(
            panes[&Pane(1)].rect,
            Rect {
                x: 488.5,
                y: 0.0,
                w: 487.5,
                h: 722.0
            }
        );
        assert_eq!(gutters.len(), 1);
        assert_eq!(gutters[0].rect.x, 487.5);
    }

    #[test]
    fn a_collapsed_pane_keeps_only_its_header_and_drops_its_gutters() {
        let tree = column(
            vec![
                leaf(0, Some(60.0)),
                leaf(1, Some(20.0)),
                leaf(2, Some(20.0)),
            ],
            None,
        );
        let (panes, gutters) = layout(&tree, 400.0, 802.0, &[1]);
        assert_eq!(panes[&Pane(1)].rect.h, HEAD_PX);
        assert_eq!(panes[&Pane(0)].rect.h, (800.0 - HEAD_PX) * 0.75);
        assert_eq!(panes[&Pane(2)].rect.h, (800.0 - HEAD_PX) * 0.25);
        assert!(gutters.is_empty());
    }

    #[test]
    fn dragging_a_gutter_keeps_two_headers_each_side_and_rounds_to_tenths() {
        let tree = row(vec![leaf(0, None), leaf(1, None)], None);
        let (_, gutters) = layout(&tree, 501.0, 300.0, &[]);
        assert_eq!(resized_shares(&gutters[0], 50.0), vec![60.0, 40.0]);
        assert_eq!(resized_shares(&gutters[0], -1000.0), vec![9.6, 90.4]);
    }

    #[test]
    fn drop_positions_use_the_nearest_edge_band_or_swap() {
        assert_eq!(position_at(0.1, 0.5), Position::Left);
        assert_eq!(position_at(0.5, 0.9), Position::Below);
        assert_eq!(position_at(0.5, 0.5), Position::Swap);
    }

    #[test]
    fn moving_a_pane_beside_another_flattens_and_rescales_like_the_dashboard() {
        let tree = row(
            vec![
                leaf(0, Some(50.0)),
                column(vec![leaf(1, None), leaf(2, None)], Some(50.0)),
            ],
            None,
        );
        let moved = move_pane(&tree, 2, 0, Position::Right);
        assert_eq!(
            moved,
            row(
                vec![
                    leaf(0, Some(25.0)),
                    leaf(2, Some(25.0)),
                    leaf(1, Some(50.0))
                ],
                None
            )
        );
        assert_eq!(
            move_pane(&tree, 1, 0, Position::Swap),
            row(
                vec![
                    leaf(1, Some(50.0)),
                    column(vec![leaf(0, None), leaf(2, None)], Some(50.0))
                ],
                None
            )
        );
    }

    fn move_pane(tree: &Node, source: u32, target: u32, position: Position) -> Node {
        super::move_pane(tree, Pane(source), Pane(target), position)
    }

    #[test]
    fn closing_a_pane_returns_a_sibling_and_merges_its_split() {
        let (mut state, root) = State::new("agent");
        let shell = state.split(Position::Right, root, "shell").unwrap();
        assert_eq!(state.close(shell), Some(("shell", root)));
        assert_eq!(state.tree(), &leaf(0, None));
        assert_eq!(state.len(), 1);
    }
}
