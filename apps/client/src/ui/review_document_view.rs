use super::{
    design,
    review_document::{Document, Kind, Lines, Node},
    review_preview::DocumentViewer,
    shell::txt,
    state::Action,
};
use crate::{App, Message};
use iced::{
    widget::{column, container, markdown, row},
    Element, Fill,
};

/// The block's 10px bottom margin outweighs a card's 6px top margin when
/// they collapse, and cards collapse to 10px between each other too.
const CARD_TOP: f32 = 10.0;
const CARD_GAP: f32 = 10.0;

pub fn inline(app: &App) -> bool {
    super::review_preview::enabled(app)
        && !app.ui.review.busy
        && !app.ui.review.preview.busy
        && !app.ui.review.file.is_empty()
        && !super::review_viewer::viewed(&app.ui.review.detail, &app.ui.review.file)
        && app
            .ui
            .review
            .preview
            .content
            .as_ref()
            .is_some_and(|document| !document.groups.is_empty())
}
/// The file a rendered document belongs to and how a click on it anchors.
#[derive(Debug, Clone, Copy)]
pub struct Owner<'a> {
    pub path: &'a str,
    pub snapshot: Option<u64>,
    pub stacked: bool,
}
impl Owner<'_> {
    fn press(&self, app: &App, line: u32) -> Message {
        let reader = &app.ui.review;
        Message::Ui(Action::ReviewComment(if self.stacked {
            super::review_comments::Edit::PreviewAt {
                path: self.path.to_owned(),
                line,
            }
        } else {
            super::review_comments::Edit::Preview {
                review: reader.id.unwrap_or_default(),
                generation: reader.generation,
                line,
            }
        }))
    }
    fn key(&self, app: &App, line: u32) -> (u64, u64, u32) {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.path.hash(&mut hasher);
        let reader = &app.ui.review;
        (
            reader.id.unwrap_or_default(),
            reader.generation ^ hasher.finish(),
            line,
        )
    }
}
pub fn view_for<'a>(
    app: &'a App,
    document: &'a Document,
    settings: markdown::Settings,
    owner: Owner<'_>,
) -> Element<'a, Message> {
    // The dashboard's first-child margin reset misses the block wrappers, so the first block keeps its top margin.
    let leading = iced::Padding::default().top(settings.spacing.0);
    if document.groups.is_empty() {
        return container(markdown::view_with(
            document.items(),
            settings,
            &DocumentViewer(app.ui.design),
        ))
        .padding(leading)
        .into();
    }
    let mut body = column![].spacing(settings.spacing.0);
    for group in &document.groups {
        let items = &document.items()[group.items.clone()];
        if group.interactive && group.node.kind == Kind::List {
            if let [markdown::Item::List { start, bullets }] = items {
                if let Some(list) =
                    list(app, document, &group.node, *start, bullets, settings, owner)
                {
                    body = body.push(list);
                    continue;
                }
            }
        }
        let content = markdown::view_with(items, settings, &DocumentViewer(app.ui.design));
        body = body.push(region(
            app,
            document,
            group.lines,
            group.interactive,
            content,
            owner,
        ));
    }
    for thread in app.ui.review.detail["threads"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|thread| thread["path"].as_str() == Some(owner.path))
        .filter(|thread| document.owner(thread_line(thread)).is_none())
    {
        body = body.push(super::review_comments::prose_thread_card(app, thread));
    }
    container(body).padding(leading).into()
}
fn thread_line(thread: &serde_json::Value) -> u32 {
    thread["current_line"]
        .as_u64()
        .or_else(|| thread["line"].as_u64())
        .and_then(|line| u32::try_from(line).ok())
        .unwrap_or_default()
}

fn list<'a>(
    app: &'a App,
    document: &'a Document,
    node: &Node,
    start: Option<u64>,
    bullets: &'a [markdown::Bullet],
    settings: markdown::Settings,
    owner: Owner<'_>,
) -> Option<Element<'a, Message>> {
    let nodes: Vec<_> = node
        .children
        .iter()
        .filter(|node| node.kind == Kind::Item)
        .collect();
    if nodes.len() != bullets.len() {
        return None;
    }
    let mut body = column![].spacing(3);
    for (index, (bullet, node)) in bullets.iter().zip(nodes).enumerate() {
        let items = super::review_document::bullet_items(bullet);
        let nested_nodes: Vec<_> = node
            .children
            .iter()
            .filter(|node| node.kind == Kind::List)
            .collect();
        let nested_items: Vec<_> = items
            .iter()
            .filter_map(|item| {
                if let markdown::Item::List { start, bullets } = item {
                    Some((*start, bullets))
                } else {
                    None
                }
            })
            .collect();
        if nested_items.len() != nested_nodes.len() {
            return None;
        }
        let content = markdown::view_with(
            items
                .iter()
                .filter(|item| !matches!(item, markdown::Item::List { .. })),
            settings,
            &DocumentViewer(app.ui.design),
        );
        let line = document.lines(&node.span).start;
        let mut item = column![region(
            app,
            document,
            Lines {
                start: line,
                end: line
            },
            true,
            content,
            owner
        )]
        .spacing(3)
        .width(Fill);
        for (node, (start, bullets)) in nested_nodes.into_iter().zip(nested_items) {
            item = item.push(list(app, document, node, start, bullets, settings, owner)?);
        }
        let marker = match bullet {
            markdown::Bullet::Task { done, .. } => {
                if *done {
                    "☑".into()
                } else {
                    "☐".into()
                }
            }
            _ => start
                .map(|start| format!("{}.", start + index as u64))
                .unwrap_or_else(|| "•".into()),
        };
        body = body.push(
            row![
                txt(app.ui.design, marker, 14.0)
                    .font(design::system_ui())
                    .width(16),
                item
            ]
            .spacing(6)
            .align_y(iced::Top),
        );
    }
    Some(
        container(body)
            .padding(iced::Padding::default().left(6))
            .width(Fill)
            .into(),
    )
}
fn region<'a>(
    app: &'a App,
    document: &Document,
    range: Lines,
    interactive: bool,
    content: Element<'a, Message>,
    owner: Owner<'_>,
) -> Element<'a, Message> {
    let reader = &app.ui.review;
    let press = (interactive
        && reader.detail["review"]["state"].as_str() != Some("finished")
        && owner.snapshot.is_some())
    .then(|| owner.press(app, range.start));
    let threads: Vec<&'a serde_json::Value> = reader.detail["threads"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|thread| thread["path"].as_str() == Some(owner.path))
        .filter(|thread| {
            document
                .owner(thread_line(thread))
                .is_some_and(|block| block.start == range.start)
        })
        .collect();
    let mut body = column![super::anchor_area::view(
        container(content).width(Fill).into(),
        press,
        app.ui.design,
        owner.key(app, range.start),
        threads.len(),
    )]
    .spacing(CARD_TOP)
    .width(Fill);
    let composer = app
        .review_composer_line_for(owner.path)
        .and_then(|line| document.owner(line))
        .filter(|block| block.start == range.start)
        .and_then(|_| super::review_comments::block_composer(app, owner.path));
    if composer.is_some() || !threads.is_empty() {
        let cards = composer.into_iter().chain(
            threads
                .into_iter()
                .map(|thread| super::review_comments::prose_thread_card(app, thread)),
        );
        body = body.push(column(cards).spacing(CARD_GAP).width(Fill));
    }
    body.into()
}

pub const SCROLL_ID: &str = "review-document-scroll";
pub fn reveal_composer() -> iced::Task<Message> {
    super::scroll_reveal::reveal(SCROLL_ID, super::review_comments::COMPOSER_CARD_ID)
}
pub fn focus_composer() -> iced::Task<Message> {
    iced::Task::batch([
        super::controls::focus(
            iced::advanced::widget::Id::new(super::review_comments::COMPOSER_ID),
            false,
        ),
        reveal_composer(),
    ])
}
