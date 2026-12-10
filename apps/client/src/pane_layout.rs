use crate::pane_tree::{Axis, Position, State, Tree};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum View {
    Terminal(u64),
    Page(String),
    Browser(String),
    Ended(String),
    Collapsed(String),
    /// A placed pane whose content the controller has not described yet.
    Pending(String),
}

impl View {
    pub fn terminal(&self) -> Option<u64> {
        match self {
            Self::Terminal(id) => Some(*id),
            _ => None,
        }
    }

    pub fn pane_id(&self) -> Option<&str> {
        match self {
            Self::Page(id)
            | Self::Browser(id)
            | Self::Ended(id)
            | Self::Collapsed(id)
            | Self::Pending(id) => Some(id),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct Layout {
    #[serde(default)]
    rev: u64,
    #[serde(default)]
    unplaced: Vec<String>,
    tree: Node,
    #[serde(default)]
    tabs: HashMap<String, Node>,
    #[serde(default)]
    panes: HashMap<String, Pane>,
}

#[derive(Deserialize)]
struct Pane {
    #[serde(default)]
    title: String,
    #[serde(default)]
    kind: String,
    page_token: Option<String>,
    #[serde(default)]
    version: u64,
    exit_code: Option<i32>,
    terminal_id: Option<u64>,
    user_input: Option<bool>,
    #[serde(default)]
    collapsed: bool,
    titled: Option<bool>,
}

/// What a pane header shows about one placed pane.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub title: String,
    pub kind: String,
    pub titled: bool,
    pub user_input: bool,
    pub exit_code: Option<i32>,
    pub terminal_id: Option<u64>,
    pub collapsed: bool,
}

pub fn meta(saved: &str, id: &str) -> Option<Meta> {
    let layout: Layout = serde_json::from_str(saved).ok()?;
    let pane = layout.panes.get(id)?;
    Some(Meta {
        title: if pane.title.is_empty() {
            id.to_owned()
        } else {
            pane.title.clone()
        },
        kind: pane.kind.clone(),
        titled: pane.titled != Some(false),
        user_input: pane.user_input == Some(true),
        exit_code: pane.exit_code,
        terminal_id: pane.terminal_id,
        collapsed: pane.collapsed,
    })
}

#[derive(Deserialize)]
struct Node {
    pane: Option<String>,
    row: Option<Vec<Node>>,
    column: Option<Vec<Node>>,
    size: Option<f32>,
}

impl Node {
    fn to_tree<T>(&self, leaf: &mut dyn FnMut(&str) -> Option<T>) -> Option<Tree<T>> {
        let size = self
            .size
            .filter(|size| size.is_finite() && *size > 0.0 && *size <= 100.0);
        match (&self.pane, &self.row, &self.column) {
            (Some(pane), None, None) => Some(Tree::Leaf(leaf(pane)?, size)),
            (None, Some(items), None) => Some(Tree::Split(
                Axis::Row,
                items
                    .iter()
                    .map(|item| item.to_tree(leaf))
                    .collect::<Option<_>>()?,
                size,
            )),
            (None, None, Some(items)) => Some(Tree::Split(
                Axis::Column,
                items
                    .iter()
                    .map(|item| item.to_tree(leaf))
                    .collect::<Option<_>>()?,
                size,
            )),
            _ => None,
        }
    }
}

fn tree_json(tree: &Tree<String>) -> Value {
    let (mut value, size) = match tree {
        Tree::Leaf(name, size) => (json!({ "pane": name }), size),
        Tree::Split(axis, items, size) => {
            let key = match axis {
                Axis::Row => "row",
                Axis::Column => "column",
            };
            (
                json!({ key: items.iter().map(tree_json).collect::<Vec<_>>() }),
                size,
            )
        }
    };
    if let Some(size) = size {
        value["size"] = json!((f64::from(*size) * 10.0).round() / 10.0);
    }
    value
}

/// The dashboard's name for a new shell pane: the first unused `shell-N`.
pub fn next_shell_id(saved: Option<&str>) -> String {
    next_id(saved, "shell")
}

/// The name for a pane showing a share: the first unused `share-N`.
pub fn next_share_id(saved: Option<&str>) -> String {
    next_id(saved, "share")
}

fn next_id(saved: Option<&str>, prefix: &str) -> String {
    let taken: HashSet<String> = saved
        .and_then(|saved| serde_json::from_str::<Layout>(saved).ok())
        .map(|layout| layout.panes.into_keys().collect())
        .unwrap_or_default();
    (1..)
        .map(|n| format!("{prefix}-{n}"))
        .find(|id| !taken.contains(id))
        .unwrap()
}

/// The request body that adds pane `id` along one whole side of the
/// session's main layout.
pub fn open_beside_all(saved: Option<&str>, id: &str, position: Position) -> Option<Value> {
    let saved: Layout =
        serde_json::from_str(saved.unwrap_or(r#"{"rev":0,"tree":{"pane":"agent"},"panes":{}}"#))
            .ok()?;
    let state = State::from_tree(saved.tree.to_tree(&mut |name| Some(name.to_owned()))?);
    let current = tree_json(&state.map(&|name: &String| Some(name.clone()))?);
    let added = json!({ "pane": id });
    let layout = match position {
        Position::Right => json!({ "row": [current, added] }),
        Position::Left => json!({ "row": [added, current] }),
        Position::Below => json!({ "column": [current, added] }),
        Position::Above => json!({ "column": [added, current] }),
        Position::Swap => return None,
    };
    Some(json!({ "id": id, "base_rev": saved.rev, "layout": layout }))
}

fn root_name(tab: Option<u64>) -> &'static str {
    if tab.is_some() {
        "tab"
    } else {
        "agent"
    }
}

fn scoped(mut body: Value, tab: Option<u64>) -> Value {
    if let Some(tab) = tab {
        body["tab"] = json!(tab.to_string());
    }
    body
}

/// The pane a new shell opens beside: a live terminal, or a saved pane by
/// name when it has no terminal, such as an ended program or a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellTarget {
    Terminal(u64),
    Pane(String),
}

pub fn open_shell(
    saved: Option<&str>,
    target: &ShellTarget,
    agent: u64,
    id: &str,
    position: Position,
    tab: Option<u64>,
) -> Option<Value> {
    let saved: Layout =
        serde_json::from_str(saved.unwrap_or(r#"{"rev":0,"tree":{"pane":"agent"},"panes":{}}"#))
            .ok()?;
    let root = root_name(tab);
    let target = match target {
        ShellTarget::Pane(name) => name.clone(),
        ShellTarget::Terminal(terminal) if *terminal == agent => root.to_owned(),
        ShellTarget::Terminal(terminal) => saved
            .panes
            .iter()
            .find_map(|(name, pane)| (pane.terminal_id == Some(*terminal)).then(|| name.clone()))?,
    };
    let fallback = Node {
        pane: Some(root.to_owned()),
        row: None,
        column: None,
        size: None,
    };
    let tree = match tab {
        Some(tab) => saved.tabs.get(&tab.to_string()).unwrap_or(&fallback),
        None => &saved.tree,
    };
    let mut state = State::from_tree(tree.to_tree(&mut |name| Some(name.to_owned()))?);
    let target = state
        .iter()
        .find_map(|(pane, name)| (*name == target).then_some(pane))?;
    state.split(position, target, id.to_owned())?;
    let layout = tree_json(&state.map(&|name: &String| Some(name.clone()))?);
    Some(scoped(
        json!({"id": id, "base_rev": saved.rev, "layout": layout}),
        tab,
    ))
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct OutputKey {
    pub session: u64,
    pub pane: String,
    pub terminal: u64,
    pub version: u64,
    pub exit_code: i32,
}

pub fn ended_output(saved: &str, session: u64, id: &str) -> Option<OutputKey> {
    let layout: Layout = serde_json::from_str(saved).ok()?;
    let pane = layout.panes.get(id)?;
    Some(OutputKey {
        session,
        pane: id.into(),
        terminal: pane.terminal_id?,
        version: pane.version,
        exit_code: pane.exit_code?,
    })
}

pub fn page(saved: &str, id: &str) -> Option<(String, Option<String>)> {
    let mut layout: Layout = serde_json::from_str(saved).ok()?;
    let pane = layout.panes.remove(id)?;
    let path = pane
        .page_token
        .filter(|token| {
            !token.is_empty()
                && token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .map(|token| format!("pane-pages/{token}/?v={}", pane.version));
    let title = if pane.title.is_empty() {
        id.to_string()
    } else {
        pane.title
    };
    Some((title, path))
}

#[cfg(any(test, target_arch = "wasm32", target_os = "macos", target_os = "linux"))]
pub fn page_reload_path(path: &str, revision: u64) -> String {
    format!("{path}.{revision}")
}

pub fn input_locked_terminals(saved: &str) -> HashSet<u64> {
    serde_json::from_str::<Layout>(saved)
        .map(|layout| {
            layout
                .panes
                .into_values()
                .filter(|pane| pane.user_input == Some(false))
                .filter_map(|pane| pane.terminal_id)
                .collect()
        })
        .unwrap_or_default()
}

pub fn hidden_panes(saved: &str) -> Vec<(String, String)> {
    let Ok(layout) = serde_json::from_str::<Layout>(saved) else {
        return Vec::new();
    };
    layout
        .unplaced
        .into_iter()
        .filter_map(|id| {
            let pane = layout.panes.get(&id)?;
            let title = if pane.title.is_empty() {
                id.clone()
            } else {
                pane.title.clone()
            };
            Some((id, title))
        })
        .collect()
}

pub fn pane_for_terminal(saved: &str, terminal: u64) -> Option<String> {
    serde_json::from_str::<Layout>(saved)
        .ok()?
        .panes
        .into_iter()
        .find_map(|(id, pane)| (pane.terminal_id == Some(terminal)).then_some(id))
}

pub fn pane_terminals(saved: &str) -> HashSet<u64> {
    serde_json::from_str::<Layout>(saved)
        .map(|layout| {
            layout
                .panes
                .into_values()
                .filter_map(|pane| pane.terminal_id)
                .collect()
        })
        .unwrap_or_default()
}

pub fn terminal_for_pane(saved: &str, pane: &str) -> Option<u64> {
    serde_json::from_str::<Layout>(saved)
        .ok()?
        .panes
        .get(pane)?
        .terminal_id
}

pub fn references_terminal(json: &str, terminal: u64) -> bool {
    serde_json::from_str::<Layout>(json).is_ok_and(|layout| {
        layout
            .panes
            .values()
            .any(|pane| pane.terminal_id == Some(terminal))
    })
}

/// The saved tree with every placed pane's view. A terminal pane whose
/// terminal has not arrived keeps its place and shows as starting.
pub fn restore(json: &str, agent: u64, tab: Option<u64>) -> Option<Tree<View>> {
    let mut layout: Layout = serde_json::from_str(json).ok()?;
    let tree = match tab {
        Some(tab) => layout.tabs.remove(&tab.to_string())?,
        None => layout.tree,
    };
    let root = root_name(tab);
    let mut seen = HashSet::new();
    let tree = tree.to_tree(&mut |name| {
        let view = if name == root {
            View::Terminal(agent)
        } else {
            layout
                .panes
                .get(name)
                .and_then(|pane| pane.view(name))
                .unwrap_or_else(|| View::Pending(name.into()))
        };
        seen.insert(view.clone()).then_some(view)
    })?;
    seen.contains(&View::Terminal(agent)).then_some(tree)
}

/// The revision-checked save body for the arrangement in `grid`.
pub fn edit(saved: &str, agent: u64, grid: &State<View>, tab: Option<u64>) -> Option<Value> {
    let layout: Layout = serde_json::from_str(saved).ok()?;
    let root = root_name(tab);
    let mut names: HashMap<View, String> = HashMap::new();
    names.insert(View::Terminal(agent), root.to_owned());
    for (name, pane) in &layout.panes {
        names.insert(
            pane.view(name)
                .unwrap_or_else(|| View::Pending(name.clone())),
            name.clone(),
        );
    }
    let tree = grid.map(&|view: &View| names.get(view).cloned())?;
    let saved_tree = match tab {
        Some(tab) => layout.tabs.get(&tab.to_string())?,
        None => &layout.tree,
    };
    let mut saved_names = Vec::new();
    collect(saved_tree, &mut saved_names)?;
    let mut placed = Vec::new();
    collect_tree(&tree, &mut placed);
    saved_names.sort();
    placed.sort();
    if saved_names != placed {
        return None;
    }
    Some(scoped(
        json!({"base_rev": layout.rev, "layout": tree_json(&tree)}),
        tab,
    ))
}

fn collect(node: &Node, out: &mut Vec<String>) -> Option<()> {
    match (&node.pane, &node.row, &node.column) {
        (Some(pane), None, None) => out.push(pane.clone()),
        (None, Some(children), None) | (None, None, Some(children)) => {
            for child in children {
                collect(child, out)?;
            }
        }
        _ => return None,
    }
    Some(())
}

fn collect_tree(tree: &Tree<String>, out: &mut Vec<String>) {
    match tree {
        Tree::Leaf(name, _) => out.push(name.clone()),
        Tree::Split(_, items, _) => items.iter().for_each(|item| collect_tree(item, out)),
    }
}

impl Pane {
    fn view(&self, id: &str) -> Option<View> {
        if self.collapsed {
            return Some(View::Collapsed(id.into()));
        }
        match self.kind.as_str() {
            "page" => Some(View::Page(id.into())),
            "browser" => Some(View::Browser(id.into())),
            _ if self.exit_code.is_some() => Some(View::Ended(id.into())),
            _ => self.terminal_id.map(View::Terminal),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(saved: &str, agent: u64, tab: Option<u64>) -> State<View> {
        State::from_tree(restore(saved, agent, tab).unwrap())
    }

    #[test]
    fn a_share_opens_along_a_whole_side_of_the_layout() {
        let saved = r#"{"rev":4,"tree":{"column":[{"pane":"agent"},{"pane":"share-1"}]},"panes":{"share-1":{"kind":"page"}}}"#;
        assert_eq!(next_share_id(Some(saved)), "share-2");
        let right = open_beside_all(Some(saved), "share-2", Position::Right).unwrap();
        assert_eq!(right["base_rev"], 4);
        assert_eq!(right["layout"]["row"][1], json!({ "pane": "share-2" }));
        assert!(right["layout"]["row"][0]["column"].is_array());
        let below = open_beside_all(None, "share-1", Position::Below).unwrap();
        assert_eq!(
            below["layout"],
            json!({ "column": [{ "pane": "agent" }, { "pane": "share-1" }] })
        );
    }

    #[test]
    fn a_shell_opens_beside_a_saved_pane_that_has_no_terminal() {
        let saved = r#"{"rev":4,"tree":{"column":[{"pane":"agent","size":70},{"pane":"build","size":30}]},"panes":{"build":{"exit_code":3}}}"#;
        let opened = open_shell(
            Some(saved),
            &ShellTarget::Pane("build".into()),
            6,
            "shell-1",
            Position::Right,
            None,
        )
        .unwrap();
        assert_eq!(
            opened["layout"]["column"][1],
            json!({"row":[{"pane":"build","size":50.0},{"pane":"shell-1","size":50.0}],"size":30.0})
        );
    }

    #[test]
    fn a_shell_above_a_row_child_splits_that_child_as_the_dashboard_does() {
        let saved = r#"{"rev":9,"tree":{"row":[{"pane":"agent","size":60},{"pane":"shell","size":40}]},"panes":{"shell":{"terminal_id":8}}}"#;
        let opened = open_shell(
            Some(saved),
            &ShellTarget::Terminal(8),
            6,
            "inserted",
            Position::Above,
            None,
        )
        .unwrap();
        assert_eq!(opened["base_rev"], 9);
        assert_eq!(
            opened["layout"]["row"][0],
            json!({"pane":"agent","size":60.0})
        );
        assert_eq!(
            opened["layout"]["row"][1],
            json!({"column":[{"pane":"inserted","size":50.0},{"pane":"shell","size":50.0}],"size":40.0})
        );
    }

    #[test]
    fn a_shell_beside_a_child_of_the_same_axis_halves_that_child() {
        let saved = r#"{"rev":4,"tree":{"row":[{"pane":"agent","size":70},{"pane":"docs","size":30}]},"panes":{"docs":{}}}"#;
        assert_eq!(
            open_shell(
                Some(saved),
                &ShellTarget::Terminal(6),
                6,
                "shell-1",
                Position::Right,
                None
            )
            .unwrap(),
            json!({
                "base_rev":4, "id":"shell-1",
                "layout":{"row":[{"pane":"agent","size":35.0},{"pane":"shell-1","size":35.0},{"pane":"docs","size":30.0}]}
            })
        );
    }

    #[test]
    fn new_shells_take_the_first_unused_dashboard_name() {
        assert_eq!(next_shell_id(None), "shell-1");
        let saved = r#"{"tree":{"pane":"agent"},"panes":{"shell-1":{},"shell-3":{}}}"#;
        assert_eq!(next_shell_id(Some(saved)), "shell-2");
    }

    #[test]
    fn local_reload_changes_the_page_version_without_changing_the_capability_path() {
        let path = "pane-pages/page_abc/?v=4";
        assert_eq!(page_reload_path(path, 0), "pane-pages/page_abc/?v=4.0");
        assert_eq!(page_reload_path(path, 1), "pane-pages/page_abc/?v=4.1");
    }

    #[test]
    fn collapsed_pane_retains_identity_without_activating_its_terminal() {
        let saved = r#"{"rev":7,"tree":{"row":[{"pane":"agent"},{"pane":"shell"}]},"panes":{"shell":{"terminal_id":12,"collapsed":true}}}"#;
        let state = grid(saved, 6, None);
        assert_eq!(state.len(), 2);
        assert!(state
            .iter()
            .any(|(_, view)| view == &View::Collapsed("shell".into())));
        assert!(!state.iter().any(|(_, view)| view.terminal() == Some(12)));
        assert!(edit(saved, 6, &state, None).is_some());
        let expanded = grid(&saved.replace("true", "false"), 6, None);
        assert!(expanded.iter().any(|(_, view)| view.terminal() == Some(12)));
    }

    #[test]
    fn exited_program_keeps_its_pane_when_the_terminal_is_gone() {
        let saved = r#"{"tree":{"column":[{"pane":"agent"},{"pane":"log"}]},"panes":{"log":{"kind":"program","terminal_id":12,"version":4,"exit_code":23}}}"#;
        let state = grid(saved, 6, None);
        assert!(state
            .iter()
            .any(|(_, view)| view == &View::Ended("log".into())));
        assert!(edit(saved, 6, &state, None).is_some());
        let key = ended_output(saved, 1, "log").unwrap();
        assert_eq!((key.terminal, key.version, key.exit_code), (12, 4, 23));
        assert_ne!(
            ended_output(&saved.replace(r#""version":4"#, r#""version":5"#), 1, "log"),
            Some(key)
        );
    }

    #[test]
    fn mixed_layout_keeps_content_leaves_and_can_save_without_losing_them() {
        let saved = r#"{"rev":3,"tree":{"row":[{"pane":"agent"},{"pane":"docs"},{"pane":"web"}]},"panes":{"docs":{"kind":"page","page_token":"page_abc","version":4},"web":{"kind":"browser"}}}"#;
        let state = grid(saved, 6, None);
        assert_eq!(state.len(), 3);
        assert!(state
            .iter()
            .any(|(_, view)| *view == View::Browser("web".into())));
        let body = edit(saved, 6, &state, None).unwrap();
        assert_eq!(
            body["layout"],
            json!({"row":[{"pane":"agent"},{"pane":"docs"},{"pane":"web"}]})
        );
        assert_eq!(
            page(saved, "docs").unwrap().1.as_deref(),
            Some("pane-pages/page_abc/?v=4")
        );
        assert!(page(&saved.replace("page_abc", "../escape"), "docs")
            .unwrap()
            .1
            .is_none());
    }

    #[test]
    fn shell_tab_uses_its_own_root_and_revision() {
        let saved = r#"{"rev":9,"tree":{"pane":"agent"},"tabs":{"31":{"column":[{"pane":"tab"},{"pane":"nested"}]}},"panes":{"nested":{"terminal_id":32}}}"#;
        let state = grid(saved, 31, Some(31));
        let payload = edit(saved, 31, &state, Some(31)).unwrap();
        assert_eq!(payload["tab"], "31");
        assert_eq!(payload["base_rev"], 9);
        assert_eq!(payload["layout"]["column"][0]["pane"], "tab");
        assert!(edit(saved, 31, &state, None).is_none());
        let opens = open_shell(
            None,
            &ShellTarget::Terminal(31),
            31,
            "new",
            Position::Right,
            Some(31),
        )
        .unwrap();
        assert_eq!(opens["tab"], "31");
        assert_eq!(
            opens["layout"],
            json!({"row":[{"pane":"tab","size":50.0},{"pane":"new","size":50.0}]})
        );
    }

    #[test]
    fn hidden_tray_uses_controller_order_and_keeps_pane_identity() {
        let saved = r#"{"tree":{"pane":"agent"},"unplaced":["missing","docs","shell"],"panes":{"shell":{"terminal_id":42,"title":"Build shell"},"docs":{}}}"#;
        assert_eq!(
            hidden_panes(saved),
            vec![
                ("docs".into(), "docs".into()),
                ("shell".into(), "Build shell".into())
            ]
        );
        assert_eq!(pane_for_terminal(saved, 42).as_deref(), Some("shell"));
        assert!(pane_for_terminal(saved, 6).is_none());
    }

    #[test]
    fn revision_checked_edits_keep_every_saved_leaf() {
        let saved = r#"{"rev":12,"tree":{"row":[{"pane":"agent"},{"pane":"shell"}]},"panes":{"shell":{"terminal_id":42}}}"#;
        let mut state = grid(saved, 6, None);
        state.resize(&[], &[75.0, 25.0]);
        assert_eq!(
            edit(saved, 6, &state, None).unwrap(),
            json!({"base_rev":12,"layout":{"row":[{"pane":"agent","size":75.0},{"pane":"shell","size":25.0}]}})
        );
        assert!(edit(saved, 6, &State::new(View::Terminal(6)).0, None).is_none());
        let mixed = saved.replace(r#"{"pane":"shell"}"#, r#"{"pane":"shell"},{"pane":"page"}"#);
        assert!(edit(&mixed, 6, &state, None).is_none());
    }

    #[test]
    fn every_placed_pane_keeps_its_share_even_before_its_terminal_arrives() {
        let saved = r#"{"tree":{"row":[{"pane":"agent","size":30},{"pane":"page","size":20},{"pane":"shell","size":50}]},"panes":{"page":{"terminal_id":99},"shell":{"terminal_id":42}}}"#;
        assert_eq!(
            restore(saved, 6, None).unwrap(),
            Tree::Split(
                Axis::Row,
                vec![
                    Tree::Leaf(View::Terminal(6), Some(30.0)),
                    Tree::Leaf(View::Terminal(99), Some(20.0)),
                    Tree::Leaf(View::Terminal(42), Some(50.0)),
                ],
                None
            )
        );
        assert_eq!(
            restore(
                r#"{"tree":{"row":[{"pane":"agent"},{"pane":"gone"}]},"panes":{}}"#,
                6,
                None
            )
            .unwrap(),
            Tree::Split(
                Axis::Row,
                vec![
                    Tree::Leaf(View::Terminal(6), None),
                    Tree::Leaf(View::Pending("gone".into()), None)
                ],
                None
            )
        );
    }
}
