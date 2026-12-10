use super::{
    catalog,
    design::{self, Design},
    spawn,
    state::{Action, Request},
};
use crate::{App, Message};
use iced::{
    advanced::{
        layout, mouse, overlay, renderer,
        widget::{self, tree, Operation, Tree},
        Clipboard, Layout, Shell, Widget,
    },
    widget::overlay::menu,
    Element, Event, Length, Rectangle, Size, Theme,
};
use serde::Deserialize;
use std::{collections::HashMap, fmt};

const DEBOUNCE_MS: u64 = 160;
const MAX_SUGGESTIONS: usize = 40;
const MAX_CACHED_TARGETS: usize = 32;
const MENU_HEIGHT: f32 = 220.0;
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub enum Target {
    CatalogPath,
    CatalogWorker(u64),
    Spawn,
}
impl Target {
    fn id(self) -> widget::Id {
        let name: String = match self {
            Self::CatalogPath => "catalog-directory".into(),
            Self::CatalogWorker(id) => format!("worker-directory-{id}"),
            Self::Spawn => "spawn-directory".into(),
        };
        name.into()
    }
}
#[derive(Debug, Clone)]
pub enum Edit {
    Focus(Target, u64, String),
    Change(Target, u64, String),
    Fetch(Target, u64),
    Pick(Target, u64, String),
    Close(Target),
}
#[derive(Clone, Deserialize)]
struct Entry {
    name: String,
    path: String,
}
impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "▸ {}", self.name)
    }
}
struct Draft {
    worker: u64,
    parent: String,
    version: u64,
    entries: Vec<Entry>,
}
#[derive(Default)]
pub struct Directories {
    active: Option<Target>,
    drafts: HashMap<Target, Draft>,
    serial: u64,
}
impl Directories {
    pub fn clear(&mut self) {
        self.active = None;
        self.drafts.clear();
        self.serial += 1;
    }
}
pub fn listing_path(input: &str) -> &str {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.ends_with('/') {
        return trimmed;
    }
    match trimmed.rfind('/') {
        Some(0) => "/",
        Some(index) => &trimmed[..index],
        None => trimmed,
    }
}
fn segment(input: &str) -> &str {
    input.rsplit('/').next().unwrap_or(input)
}
impl App {
    pub fn directory_edit(&mut self, edit: Edit) -> iced::Task<Message> {
        match edit {
            Edit::Close(target) => {
                if self.ui.directories.active == Some(target) {
                    self.ui.directories.active = None;
                }
            }
            Edit::Fetch(target, version) => {
                if let Some(draft) = self
                    .ui
                    .directories
                    .drafts
                    .get(&target)
                    .filter(|d| d.version == version)
                {
                    let mut query = url::form_urlencoded::Serializer::new(String::new());
                    query.append_pair("path", &draft.parent);
                    if draft.worker != 0 {
                        query.append_pair("worker", &draft.worker.to_string());
                    }
                    self.api(
                        Request::Directory(target, version),
                        "GET",
                        &format!("api/fs?{}", query.finish()),
                        None,
                    );
                }
            }
            Edit::Focus(target, worker, value) => {
                return self.directory_query(target, worker, value)
            }
            Edit::Pick(target, worker, path) => {
                let task = self.directory_edit(Edit::Change(
                    target,
                    worker,
                    format!("{}/", path.trim_end_matches('/')),
                ));
                return iced::Task::batch([
                    task,
                    super::controls::focus(target.id(), self.ui.overlay.is_some()),
                    iced::widget::operation::move_cursor_to_end(target.id()),
                ]);
            }
            Edit::Change(target, worker, value) => {
                match target {
                    Target::CatalogPath => {
                        self.catalog_edit(catalog::Edit::Field(catalog::Field::Path, value.clone()))
                    }
                    Target::CatalogWorker(id) => self.catalog_edit(catalog::Edit::Field(
                        catalog::Field::WorkerPath(id),
                        value.clone(),
                    )),
                    Target::Spawn => self.spawn_field(spawn::Field::Directory, value.clone()),
                }
                return self.directory_query(target, worker, value);
            }
        }
        iced::Task::none()
    }
    fn directory_query(
        &mut self,
        target: Target,
        worker: u64,
        value: String,
    ) -> iced::Task<Message> {
        self.ui.directories.active = Some(target);
        let parent = listing_path(&value).to_owned();
        if self
            .ui
            .directories
            .drafts
            .get(&target)
            .is_some_and(|d| d.worker == worker && d.parent == parent)
        {
            return iced::Task::none();
        }
        if self.ui.directories.drafts.len() >= MAX_CACHED_TARGETS
            && !self.ui.directories.drafts.contains_key(&target)
        {
            if let Some(old) = self
                .ui
                .directories
                .drafts
                .iter()
                .min_by_key(|(_, draft)| draft.version)
                .map(|(key, _)| *key)
            {
                self.ui.directories.drafts.remove(&old);
            }
        }
        self.ui.directories.serial += 1;
        let version = self.ui.directories.serial;
        self.ui.directories.drafts.insert(
            target,
            Draft {
                worker,
                parent,
                version,
                entries: vec![],
            },
        );
        iced::Task::perform(
            async move {
                #[cfg(not(target_arch = "wasm32"))]
                tokio::time::sleep(std::time::Duration::from_millis(DEBOUNCE_MS)).await;
                #[cfg(target_arch = "wasm32")]
                gloo_timers::future::TimeoutFuture::new(DEBOUNCE_MS as u32).await;
                Message::Ui(Action::Directory(Edit::Fetch(target, version)))
            },
            |message| message,
        )
    }
    pub fn directory_result(
        &mut self,
        target: Target,
        version: u64,
        value: Option<&serde_json::Value>,
    ) {
        if let Some(draft) = self
            .ui
            .directories
            .drafts
            .get_mut(&target)
            .filter(|d| d.version == version)
        {
            if let Some(entries) = value
                .and_then(|v| v.get("entries"))
                .and_then(|v| serde_json::from_value(v.clone()).ok())
            {
                draft.entries = entries;
            } else {
                self.ui.directories.drafts.remove(&target);
            }
        }
    }
}
pub fn view(
    app: &App,
    target: Target,
    worker: u64,
    value: &str,
    placeholder: &str,
) -> Element<'static, Message> {
    let d = app.ui.design;
    let query = segment(value).to_lowercase();
    let choices = app
        .ui
        .directories
        .drafts
        .get(&target)
        .filter(|draft| draft.worker == worker && draft.parent == listing_path(value))
        .map(|draft| {
            draft
                .entries
                .iter()
                .filter(|e| e.name.to_lowercase().starts_with(&query))
                .take(MAX_SUGGESTIONS)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let submit = match target {
        Target::Spawn => Action::SpawnSubmit,
        _ => Action::Catalog(catalog::Edit::Save),
    };
    let input = super::controls::input(placeholder, value)
        .id(target.id())
        .font(d.font())
        .size(d.px("base-font-size"))
        .line_height(iced::widget::text::LineHeight::Relative(design::FIELD_LINE))
        .padding(design::inside_border(design::FIELD_PADDING, 1.0))
        .style(design::field_input)
        .on_input(move |value| Message::Ui(Action::Directory(Edit::Change(target, worker, value))))
        .on_submit(Message::Ui(submit));
    let style: Box<dyn Fn(&Theme) -> menu::Style> = Box::new(move |theme| {
        let mut style = design::menu(theme);
        style.background = d.color("panel-2").into();
        style.selected_background = d.color("blue").into();
        style.selected_text_color = d.color("accent-ink");
        style.border.radius = d.px("radius-box").into();
        style
    });
    Element::new(Suggestions {
        input: input.into(),
        target,
        worker,
        value: value.into(),
        choices,
        active: app.ui.directories.active == Some(target),
        design: d,
        menu_style: style,
    })
}
struct Suggestions<'a> {
    input: Element<'a, Message>,
    target: Target,
    worker: u64,
    value: String,
    choices: Vec<Entry>,
    active: bool,
    design: Design,
    menu_style: Box<dyn Fn(&Theme) -> menu::Style + 'a>,
}
struct State {
    menu: menu::State,
    hovered: Option<usize>,
    focused: bool,
    announce: bool,
}
struct Probe {
    id: widget::Id,
    focused: bool,
}
impl Operation for Probe {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn focusable(
        &mut self,
        id: Option<&widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn widget::operation::focusable::Focusable,
    ) {
        if id == Some(&self.id) {
            self.focused = state.is_focused();
        }
    }
}
impl Widget<Message, Theme, iced::Renderer> for Suggestions<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State {
            menu: menu::State::new(),
            hovered: None,
            focused: false,
            announce: false,
        })
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.input)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.input));
        let state = tree.state.downcast_mut::<State>();
        if state.hovered.is_some_and(|i| i >= self.choices.len()) {
            state.hovered = None;
        }
    }
    fn size(&self) -> Size<Length> {
        self.input.as_widget().size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.input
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
        self.input
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
        let mut probe = Probe {
            id: self.target.id(),
            focused: false,
        };
        self.input
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, &mut probe);
        let state = tree.state.downcast_mut::<State>();
        if probe.focused && !state.focused {
            state.announce = true;
        }
        state.focused = probe.focused;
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
        let state = tree.state.downcast_mut::<State>();
        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        ) {
            if cursor.is_over(layout.bounds()) {
                shell.publish(Message::FocusControl(self.target.id()));
                state.focused = true;
                state.announce = true;
            } else {
                state.focused = false;
                shell.publish(Message::Ui(Action::Directory(Edit::Close(self.target))));
            }
        }
        if state.announce
            && matches!(
                event,
                Event::Window(iced::window::Event::RedrawRequested(_))
            )
        {
            state.announce = false;
            shell.publish(Message::Ui(Action::Directory(Edit::Focus(
                self.target,
                self.worker,
                self.value.clone(),
            ))));
        }
        if self.active && state.focused && !self.choices.is_empty() {
            if let Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(key),
                ..
            }) = event
            {
                use iced::keyboard::key::Named;
                match key {
                    Named::ArrowDown => {
                        state.hovered = Some(
                            state
                                .hovered
                                .map(|i| (i + 1) % self.choices.len())
                                .unwrap_or(0),
                        );
                    }
                    Named::ArrowUp => {
                        state.hovered = Some(
                            state
                                .hovered
                                .filter(|i| *i > 0)
                                .map(|i| i - 1)
                                .unwrap_or(self.choices.len() - 1),
                        );
                    }
                    Named::Enter if state.hovered.is_some() => {
                        let entry = &self.choices[state.hovered.unwrap()];
                        shell.publish(Message::Ui(Action::Directory(Edit::Pick(
                            self.target,
                            self.worker,
                            entry.path.clone(),
                        ))));
                        state.hovered = None;
                    }
                    Named::Escape => {
                        shell.publish(Message::Ui(Action::Directory(Edit::Close(self.target))));
                    }
                    _ => {
                        self.input.as_widget_mut().update(
                            &mut tree.children[0],
                            event,
                            layout,
                            cursor,
                            renderer,
                            clipboard,
                            shell,
                            viewport,
                        );
                        return;
                    }
                }
                shell.capture_event();
                shell.request_redraw();
                return;
            }
        }
        self.input.as_widget_mut().update(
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
        self.input.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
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
        self.input.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }
    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut Tree,
        layout: Layout<'a>,
        _renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: iced::Vector,
    ) -> Option<overlay::Element<'a, Message, Theme, iced::Renderer>> {
        let state = tree.state.downcast_mut::<State>();
        if !self.active || !state.focused || self.choices.is_empty() {
            return None;
        }
        let target = self.target;
        let worker = self.worker;
        let bounds = layout.bounds();
        Some(
            menu::Menu::new(
                &mut state.menu,
                &self.choices,
                &mut state.hovered,
                move |entry| Message::Ui(Action::Directory(Edit::Pick(target, worker, entry.path))),
                None,
                &self.menu_style,
            )
            .width(bounds.width)
            .padding([4, 12])
            .font(self.design.font())
            .text_size(self.design.px("base-font-size"))
            .text_line_height(iced::widget::text::LineHeight::Relative(1.5))
            .overlay(
                layout.position() + translation + iced::Vector::new(0.0, 2.0),
                *viewport,
                bounds.height,
                Length::Fixed(
                    (self.choices.len() as f32 * (self.design.px("base-font-size") * 1.5 + 8.0))
                        .min(MENU_HEIGHT),
                ),
            ),
        )
    }
}
#[cfg(test)]
mod tests {
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn directory_responses_from_an_older_host_or_parent_are_ignored() {
        let (mut app, _) = crate::App::boot();
        let target = super::Target::CatalogPath;
        let _ = app.directory_query(target, 1, "/first/".into());
        let stale = app.ui.directories.drafts[&target].version;
        let _ = app.directory_query(target, 2, "/second/".into());
        let current = app.ui.directories.drafts[&target].version;
        app.directory_result(
            target,
            stale,
            Some(&serde_json::json!({"entries":[{"name":"old","path":"/first/old"}]})),
        );
        assert!(app.ui.directories.drafts[&target].entries.is_empty());
        app.directory_result(
            target,
            current,
            Some(&serde_json::json!({"entries":[{"name":"new","path":"/second/new"}]})),
        );
        assert_eq!(
            app.ui.directories.drafts[&target].entries[0].path,
            "/second/new"
        );
        app.ui.directories.clear();
        let _ = app.directory_query(target, 2, "/second/".into());
        assert!(app.ui.directories.drafts[&target].version > current);
        app.directory_result(
            target,
            current,
            Some(&serde_json::json!({"entries":[{"name":"stale","path":"/second/stale"}]})),
        );
        assert!(app.ui.directories.drafts[&target].entries.is_empty());
    }
    #[test]
    fn completion_lists_the_parent_and_filters_only_the_final_segment() {
        assert_eq!(super::listing_path(" /work/proj "), "/work");
        assert_eq!(super::listing_path("/work/"), "/work/");
        assert_eq!(super::listing_path("/"), "/");
        assert_eq!(super::listing_path("folder"), "folder");
        assert_eq!(super::segment("/work/日本"), "日本");
        assert_eq!(super::segment("/work/"), "");
    }
}
