use iced::widget::markdown;
use pulldown_cmark::{Event, Options, Parser, Tag};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lines {
    pub start: u32,
    pub end: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Other,
    List,
    Item,
}
#[derive(Debug)]
pub struct Node {
    pub span: Range<usize>,
    pub kind: Kind,
    pub children: Vec<Node>,
}
#[derive(Debug)]
pub struct Group {
    pub items: Range<usize>,
    pub node: Node,
    pub interactive: bool,
    pub lines: Lines,
}
#[derive(Debug)]
pub struct Document {
    source: String,
    line_starts: Vec<usize>,
    content: markdown::Content,
    pub groups: Vec<Group>,
    pub anchors: Vec<Lines>,
}
fn options() -> Options {
    Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS
        | Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
}
fn tree(source: &str) -> Vec<Node> {
    let mut stack: Vec<Node> = Vec::new();
    let mut roots = Vec::new();
    for (event, span) in Parser::new_ext(source, options()).into_offset_iter() {
        let node = match event {
            Event::Start(tag) => {
                stack.push(Node {
                    span,
                    kind: match tag {
                        Tag::List(_) => Kind::List,
                        Tag::Item => Kind::Item,
                        _ => Kind::Other,
                    },
                    children: Vec::new(),
                });
                None
            }
            Event::End(_) => stack.pop(),
            Event::Rule => Some(Node {
                span,
                kind: Kind::Other,
                children: Vec::new(),
            }),
            _ => None,
        };
        if let Some(node) = node {
            if let Some(parent) = stack.last_mut() {
                parent.children.push(node);
            } else {
                roots.push(node);
            }
        }
    }
    roots
}
fn same_shape(left: &markdown::Item, right: &markdown::Item) -> bool {
    if std::mem::discriminant(left) != std::mem::discriminant(right) {
        return false;
    }
    match (left, right) {
        (markdown::Item::List { bullets: a, .. }, markdown::Item::List { bullets: b, .. }) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(a, b)| same_items(bullet_items(a), bullet_items(b)))
        }
        (markdown::Item::Quote(a), markdown::Item::Quote(b)) => same_items(a, b),
        _ => true,
    }
}
fn same_items(left: &[markdown::Item], right: &[markdown::Item]) -> bool {
    left.len() == right.len() && left.iter().zip(right).all(|(a, b)| same_shape(a, b))
}
pub fn bullet_items(bullet: &markdown::Bullet) -> &[markdown::Item] {
    match bullet {
        markdown::Bullet::Point { items } | markdown::Bullet::Task { items, .. } => items,
    }
}
fn choice_marker_line(text: &str) -> bool {
    let Some(body) = text
        .strip_prefix("<!--")
        .and_then(|text| text.strip_suffix("-->"))
        .map(str::trim)
    else {
        return false;
    };
    let Some(attributes) = body.strip_prefix("pm-choice") else {
        return false;
    };
    attributes.chars().next().is_some_and(char::is_whitespace)
        && attributes.split_whitespace().any(|attribute| {
            attribute
                .strip_prefix("id=")
                .is_some_and(|value| !value.trim_matches(['\"', '\'']).is_empty())
        })
}
fn list_shape(node: &Node, bullets: &[markdown::Bullet]) -> bool {
    let nodes: Vec<_> = node
        .children
        .iter()
        .filter(|node| node.kind == Kind::Item)
        .collect();
    nodes.len() == bullets.len()
        && nodes.into_iter().zip(bullets).all(|(node, bullet)| {
            let lists: Vec<_> = node
                .children
                .iter()
                .filter(|node| node.kind == Kind::List)
                .collect();
            let rendered: Vec<_> = bullet_items(bullet)
                .iter()
                .filter_map(|item| {
                    if let markdown::Item::List { bullets, .. } = item {
                        Some(bullets)
                    } else {
                        None
                    }
                })
                .collect();
            lists.len() == rendered.len()
                && lists
                    .into_iter()
                    .zip(rendered)
                    .all(|(node, bullets)| list_shape(node, bullets))
        })
}
impl Document {
    pub fn parse(source: &str) -> Self {
        let content = markdown::Content::parse(source);
        let parser = Parser::new_ext(source, options());
        let definitions = parser
            .reference_definitions()
            .iter()
            .map(|(_, definition)| source[definition.span.clone()].to_owned())
            .collect::<Vec<_>>()
            .join("\n");
        let mut document = Self {
            source: source.into(),
            line_starts: std::iter::once(0)
                .chain(
                    source
                        .bytes()
                        .enumerate()
                        .filter_map(|(index, byte)| (byte == b'\n').then_some(index + 1)),
                )
                .collect(),
            content,
            groups: Vec::new(),
            anchors: Vec::new(),
        };
        let mut offset = 0;
        let mut choice_marker = None;
        for node in tree(source) {
            let fragment = format!("{}\n\n{definitions}", &source[node.span.clone()]);
            let parsed: Vec<_> = markdown::parse(&fragment).collect();
            if parsed.is_empty() {
                let text = source[node.span.clone()].trim();
                choice_marker = if choice_marker_line(text) {
                    Some(document.lines(&node.span).start)
                } else {
                    None
                };
                continue;
            }
            let end = offset + parsed.len();
            if document
                .content
                .items()
                .get(offset..end)
                .is_none_or(|actual| !same_items(actual, &parsed))
            {
                document.groups.clear();
                document.anchors.clear();
                return document;
            }
            let mut lines = document.lines(&node.span);
            let list_matches = node.kind != Kind::List
                || matches!(document.content.items().get(offset..end),Some([markdown::Item::List{bullets,..}]) if list_shape(&node,bullets));
            let interactive = list_matches && !(node.kind == Kind::List && choice_marker.is_some());
            if let Some(marker) = choice_marker.take().filter(|_| !interactive) {
                lines.start = marker;
            }
            let group = Group {
                items: offset..end,
                node,
                interactive,
                lines,
            };
            if interactive && group.node.kind == Kind::List {
                document.list_anchors(&group.node);
            } else {
                document.anchors.push(lines);
            }
            document.groups.push(group);
            offset = end;
        }
        if offset != document.content.items().len() {
            document.groups.clear();
            document.anchors.clear();
        }
        document
    }
    pub fn items(&self) -> &[markdown::Item] {
        self.content.items()
    }
    pub fn lines(&self, span: &Range<usize>) -> Lines {
        let start = self
            .line_starts
            .partition_point(|offset| *offset <= span.start) as u32;
        let body =
            self.source[span.start..span.end.min(self.source.len())].trim_end_matches(['\n', '\r']);
        let last = span.start + body.len().saturating_sub(1);
        let end = self.line_starts.partition_point(|offset| *offset <= last) as u32;
        Lines { start, end }
    }
    fn list_anchors(&mut self, node: &Node) {
        for item in node.children.iter().filter(|node| node.kind == Kind::Item) {
            let line = self.lines(&item.span).start;
            self.anchors.push(Lines {
                start: line,
                end: line,
            });
            for child in item.children.iter().filter(|node| node.kind == Kind::List) {
                self.list_anchors(child);
            }
        }
    }
    pub fn owner(&self, line: u32) -> Option<Lines> {
        self.anchors
            .iter()
            .find(|range| range.start <= line && line <= range.end)
            .or_else(|| self.anchors.iter().rev().find(|range| range.start <= line))
            .or_else(|| self.anchors.first())
            .copied()
    }
    pub fn comment_range(&self, line: u32) -> Option<Lines> {
        let range = self.anchors.iter().find(|range| range.start == line)?;
        self.groups
            .iter()
            .any(|group| group.interactive && group.lines.start <= line && line <= group.lines.end)
            .then_some(*range)
    }
    pub fn excerpt(&self, range: Lines) -> String {
        self.source
            .split('\n')
            .skip(range.start.saturating_sub(1) as usize)
            .take((range.end - range.start + 1) as usize)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_ranges_keep_fences_and_tables_whole_and_lists_per_item() {
        let source="# Title\r\n\r\nFirst 日本語\r\ncontinued.\r\n\r\n- outer\r\n  - inner\r\n- last\r\n\r\n```rust\r\nfn main() {}\r\n```\r\n\r\n| A | B |\r\n| --- | --- |\r\n| one | two |\r\n";
        let document = Document::parse(source);
        assert_eq!(
            document.anchors,
            vec![
                Lines { start: 1, end: 1 },
                Lines { start: 3, end: 4 },
                Lines { start: 6, end: 6 },
                Lines { start: 7, end: 7 },
                Lines { start: 8, end: 8 },
                Lines { start: 10, end: 12 },
                Lines { start: 14, end: 16 }
            ]
        );
        assert_eq!(
            document.excerpt(Lines { start: 10, end: 12 }),
            "```rust\r\nfn main() {}\r\n```\r"
        );
        assert_eq!(document.owner(5), Some(Lines { start: 3, end: 4 }));
        assert_eq!(document.owner(0), Some(Lines { start: 1, end: 1 }));
        assert_eq!(document.owner(40), Some(Lines { start: 14, end: 16 }));
    }
    #[test]
    fn full_document_reference_links_survive_block_anchoring() {
        let document = Document::parse(
            "# Title\n\nRead [the guide][guide].\n\n- [first][guide]\n- last\n\n[guide]: /guide\n",
        );
        assert_eq!(
            document.anchors,
            vec![
                Lines { start: 1, end: 1 },
                Lines { start: 3, end: 3 },
                Lines { start: 5, end: 5 },
                Lines { start: 6, end: 6 }
            ]
        );
        let markdown::Item::Paragraph(text) = &document.items()[1] else {
            panic!()
        };
        assert!(text
            .spans(markdown::Style::from(iced::Theme::Dark))
            .iter()
            .any(|span| span.link.as_deref() == Some("/guide")));
        let marked = Document::parse("<!-- pm-choice id=route -->\n- [ ] First\n- [ ] Second\n");
        assert_eq!(marked.anchors, vec![Lines { start: 1, end: 3 }]);
        assert!(marked.comment_range(1).is_none());
        let unmarked = Document::parse("<!-- ordinary pm-choice discussion -->\n- first\n- second");
        assert!(unmarked.comment_range(3).is_some());
        let ordinary = Document::parse("- [ ] First\n- [ ] Second");
        assert_eq!(ordinary.comment_range(2), Some(Lines { start: 2, end: 2 }));
    }
}
