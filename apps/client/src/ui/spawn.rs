use super::{
    design,
    shell::{plain, txt},
    state::{Action, Request},
};
use crate::{App, Message};
use iced::{
    widget::{column, row, text_editor},
    Element,
};
use pm_protocol::domain::{AgentKind, ClientMsg, PermissionMode};

#[derive(Debug, Clone, Copy)]
pub enum Field {
    Project,
    Host,
    Agent,
    Profile,
    Role,
    Permission,
    Title,
    Directory,
}
/// A chip in the spawn sentence, each with its own menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chip {
    Role,
    Project,
    Host,
    Agent,
}
#[derive(Default)]
pub struct Draft {
    /// Whether the draft shows as the full dialog rather than the ＋ popover.
    pub dialog: bool,
    pub chip_menu: Option<Chip>,
    pub bucket: u64,
    pub project: u64,
    pub host: u64,
    pub agent: String,
    pub profile: u64,
    pub supervisor: bool,
    pub restrict_items_api: bool,
    pub permission: String,
    pub title: String,
    pub directory: String,
    pub prompt: text_editor::Content,
    pub pending: Option<u64>,
    pub harness_pending: Option<u64>,
    install_offer: Option<(Box<ClientMsg>, String)>,
    installing: bool,
    install_poll: Option<Box<ClientMsg>>,
    install_output: String,
    pub error: String,
    pub advanced: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: String,
}
impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}
fn choice(id: impl ToString, label: impl Into<String>) -> Choice {
    Choice {
        id: id.to_string(),
        label: label.into(),
    }
}
/// A full-width `select` in the global control style.
fn select<'a>(
    d: design::Design,
    choices: Vec<Choice>,
    id: &str,
    field: Field,
) -> Element<'a, Message> {
    select_with_placeholder(d, choices, id, field, "")
}

fn select_with_placeholder<'a>(
    d: design::Design,
    choices: Vec<Choice>,
    id: &str,
    field: Field,
    placeholder: &str,
) -> Element<'a, Message> {
    select_colored(d, choices, id, field, placeholder, "bright")
}

fn select_colored<'a>(
    d: design::Design,
    choices: Vec<Choice>,
    id: &str,
    field: Field,
    placeholder: &str,
    text: &str,
) -> Element<'a, Message> {
    /// Chromium lays a 13px select out with a `normal` line of 19px.
    const SELECT_LINE: f32 = 19.0;
    let selected = choices.iter().find(|c| c.id == id).cloned();
    let list = super::select::pick_list(choices, selected, move |c| {
        Message::Ui(Action::SpawnField(field, c.id))
    })
    .font(d.font())
    .text_size(d.px("base-font-size"))
    .text_line_height(iced::widget::text::LineHeight::Absolute(SELECT_LINE.into()))
    .padding(design::inside_border(design::FIELD_PADDING, 1.0))
    .width(iced::Fill)
    .placeholder(placeholder)
    .handle(iced::widget::pick_list::Handle::None)
    .style({
        let text = text.to_string();
        move |theme, status| {
            let mut style = design::field_select(theme, status);
            style.text_color = design::Design::of(theme).color(&text);
            style
        }
    })
    .menu_style(design::menu);
    iced::widget::stack![
        list,
        iced::widget::container(super::kit::native_glyph(
            d,
            super::kit::NativeGlyph::Chevron
        ))
        .width(iced::Fill)
        .height(iced::Fill)
        .align_x(iced::alignment::Horizontal::Right)
        .align_y(iced::Center)
        .padding(iced::Padding {
            right: super::kit::CHEVRON_INSET,
            ..Default::default()
        }),
    ]
    .into()
}

impl App {
    pub fn prepare_spawn(&mut self, bucket_id: u64) {
        let project = self.default_spawn_project(bucket_id, true);
        let host = self.project_default_host(project, bucket_id);
        self.ui.spawn = Draft {
            bucket: bucket_id,
            project,
            host,
            directory: self.default_spawn_cwd(project, host),
            supervisor: true,
            permission: "inherit".into(),
            ..Default::default()
        };
        self.check_spawn_host();
    }

    /// Opens the full spawn dialog for a bucket, as a bucket menu's "new
    /// session…" and spawn links do: a Worker in the bucket's remembered project.
    pub fn prepare_spawn_dialog(&mut self, bucket_id: u64) {
        let project = self.default_spawn_project(bucket_id, false);
        let host = self.project_default_host(project, bucket_id);
        self.ui.spawn = Draft {
            dialog: true,
            bucket: bucket_id,
            project,
            host,
            directory: self.default_spawn_cwd(project, host),
            permission: "inherit".into(),
            ..Default::default()
        };
        self.check_spawn_host();
    }

    /// The project last spawned into for this role in this bucket, else the
    /// bucket's first project by name.
    fn default_spawn_project(&self, bucket_id: u64, supervisor: bool) -> u64 {
        let mut in_bucket: Vec<_> = self
            .projects
            .values()
            .filter(|project| project.bucket_id == bucket_id)
            .collect();
        in_bucket.sort_by(|a, b| locale_order(&a.name, &b.name).then(a.id.cmp(&b.id)));
        let remembered = remembered_projects(supervisor)
            .get(&bucket_id.to_string())
            .and_then(|id| id.parse::<u64>().ok());
        remembered
            .filter(|id| in_bucket.iter().any(|project| project.id == *id))
            .or_else(|| in_bucket.first().map(|project| project.id))
            .unwrap_or_default()
    }

    /// The project's path on `host`, which the working directory starts at.
    fn default_spawn_cwd(&self, project: u64, host: u64) -> String {
        let Some(project) = self.projects.get(&project) else {
            return String::new();
        };
        if host == 0 {
            return project.path.clone();
        }
        project
            .worker_paths
            .iter()
            .find(|mapping| mapping.worker_id == host)
            .map_or_else(|| project.path.clone(), |mapping| mapping.path.clone())
    }

    fn project_default_host(&self, project: u64, bucket_id: u64) -> u64 {
        self.projects
            .get(&project)
            .and_then(|project| project.worker_id)
            .or_else(|| {
                self.buckets
                    .get(&bucket_id)
                    .map(|bucket| bucket.default_worker_id)
            })
            .unwrap_or_default()
    }

    pub fn check_spawn_host(&mut self) {
        self.ui.pages.remove("spawn-host");
        self.ui.latest.remove("spawn-host");
        self.ui.fields.remove("page-error:spawn-host");
        self.ui.spawn.error.clear();
        let draft = &self.ui.spawn;
        if draft.project == 0 {
            return;
        }
        let path = format!(
            "api/project-host?project={}&worker={}",
            draft.project, draft.host
        );
        self.api(Request::Page("spawn-host".into()), "GET", &path, None);
    }
    pub fn spawn_field(&mut self, field: Field, value: String) {
        if !matches!(field, Field::Title | Field::Directory) {
            self.ui.spawn.chip_menu = None;
        }
        match field {
            Field::Project => {
                if let Ok(id) = value.parse() {
                    self.ui.spawn.project = id;
                    if let Some(p) = self.projects.get(&id) {
                        self.ui.spawn.host = p
                            .worker_id
                            .or_else(|| self.buckets.get(&p.bucket_id).map(|b| b.default_worker_id))
                            .unwrap_or_default();
                        self.ui.spawn.directory = self.default_spawn_cwd(id, self.ui.spawn.host);
                    }
                }
            }
            Field::Host => {
                self.ui.spawn.host = value.parse().unwrap_or_default();
                self.ui.spawn.directory =
                    self.default_spawn_cwd(self.ui.spawn.project, self.ui.spawn.host);
            }
            Field::Agent => self.ui.spawn.agent = value,
            Field::Profile => self.ui.spawn.profile = value.parse().unwrap_or_default(),
            Field::Role if self.ui.spawn.dialog => {
                self.ui.spawn.supervisor = value == "supervisor";
                if self.ui.spawn.supervisor {
                    self.ui.spawn.restrict_items_api = false;
                }
            }
            Field::Role => {
                let supervisor = value == "supervisor";
                self.ui.spawn.supervisor = supervisor;
                let bucket = self.ui.spawn.bucket;
                let project = self.default_spawn_project(bucket, supervisor);
                if project != self.ui.spawn.project {
                    self.ui.spawn.project = project;
                    self.ui.spawn.host = self.project_default_host(project, bucket);
                    self.ui.spawn.directory = self.default_spawn_cwd(project, self.ui.spawn.host);
                    self.check_spawn_host();
                }
            }
            Field::Permission => self.ui.spawn.permission = value,
            Field::Title => self.ui.spawn.title = value,
            Field::Directory => self.ui.spawn.directory = value,
        }
        if matches!(field, Field::Project | Field::Host) {
            self.check_spawn_host();
        }
    }
    fn project_path_blocker(&self) -> Option<&str> {
        let host = self.ui.pages.get("spawn-host")?;
        let status = host["status"].as_str()?;
        (!matches!(status, "ready" | "path-unchecked")).then(|| {
            host["detail"]
                .as_str()
                .filter(|detail| !detail.is_empty())
                .unwrap_or("This host is not ready")
        })
    }

    fn spawn_blocker(&self) -> Option<String> {
        self.project_path_blocker().map(str::to_owned).or_else(|| {
            if self.ui.spawn.project == 0 {
                return None;
            }
            super::session_status::worker_unavailable(&self.data.workers, self.ui.spawn.host)
        })
    }

    pub fn submit_spawn(&mut self) {
        let d = &self.ui.spawn;
        if d.pending.is_some()
            || d.harness_pending.is_some()
            || d.install_offer.is_some()
            || d.installing
            || !self
                .projects
                .get(&d.project)
                .is_some_and(|project| project.bucket_id == d.bucket)
        {
            return;
        }
        if let Some(reason) = self.spawn_blocker() {
            self.ui.spawn.error = reason;
            return;
        }
        let agent = match d.agent.as_str() {
            "claude" => Some(AgentKind::ClaudeCode),
            "codex" => Some(AgentKind::Codex),
            "gemini" => Some(AgentKind::Gemini),
            "opencode" => Some(AgentKind::OpenCode),
            "antigravity" => Some(AgentKind::Antigravity),
            "grok" => Some(AgentKind::Grok),
            _ => None,
        };
        let permission_mode = match d.permission.as_str() {
            "default" => PermissionMode::Default,
            "auto" => PermissionMode::Auto,
            "bypass" => PermissionMode::Bypass,
            _ => PermissionMode::Inherit,
        };
        let fit = self
            .focused_slot()
            .and_then(|slot| *slot.fit.lock().unwrap());
        let command = ClientMsg::SpawnSession {
            project_id: d.project,
            agent,
            task_title: d.title.trim().into(),
            task_prompt: d.prompt.text(),
            cwd: d.directory.trim().into(),
            permission_mode,
            worker_id: Some(d.host),
            items_api: d.supervisor || !d.restrict_items_api,
            supervisor_api: d.supervisor,
            model_profile_id: (d.profile != 0).then_some(d.profile),
            host: String::new(),
            initial_cols: fit.map(|f| f.cols),
            initial_rows: fit.map(|f| f.rows),
        };
        self.ui.spawn.error.clear();
        self.request_spawn_harness(command, false, true);
    }

    fn request_spawn_harness(&mut self, command: ClientMsg, install: bool, offer_install: bool) {
        let ClientMsg::SpawnSession {
            project_id,
            worker_id,
            agent,
            ..
        } = &command
        else {
            return;
        };
        let mut body =
            serde_json::json!({"project": project_id, "worker": worker_id, "install": install});
        if let Some(agent) = agent {
            body["agent"] = serde_json::json!(agent.as_str());
        }
        self.ui.spawn.installing = !offer_install;
        self.ui.spawn.harness_pending = Some(self.ui.next_request);
        self.api(
            Request::SpawnHarness(Box::new(command), offer_install),
            "POST",
            "api/harness",
            Some(body),
        );
    }

    pub fn install_spawn_agent(&mut self) {
        if matches!(self.ui.overlay, Some(super::state::Overlay::Spawn(_))) {
            if let Some((command, _)) = self.ui.spawn.install_offer.take() {
                self.request_spawn_harness(*command, true, false);
            }
        }
    }

    pub fn cancel_spawn_preflight(&mut self) {
        self.ui.spawn.harness_pending = None;
        self.ui.spawn.installing = false;
        self.ui.spawn.install_offer = None;
        self.ui.spawn.install_poll = None;
        self.ui.spawn.install_output.clear();
    }

    pub fn poll_spawn_install(&mut self) {
        if let Some(command) = self.ui.spawn.install_poll.take() {
            if matches!(self.ui.overlay, Some(super::state::Overlay::Spawn(_))) {
                self.request_spawn_harness(*command, false, false);
            }
        }
    }

    pub fn spawn_harness_result(
        &mut self,
        id: u64,
        mut command: ClientMsg,
        offer_install: bool,
        result: Result<&serde_json::Value, &String>,
    ) {
        if self.ui.spawn.harness_pending != Some(id) {
            return;
        }
        self.ui.spawn.harness_pending = None;
        self.ui.spawn.installing = false;
        if !matches!(self.ui.overlay, Some(super::state::Overlay::Spawn(_))) {
            return;
        }
        let reply = match result {
            Ok(reply) => reply,
            Err(error) => {
                self.ui.spawn.error = error.clone();
                return;
            }
        };
        let Some(resolved) = reply["agent"].as_str().and_then(AgentKind::parse) else {
            self.ui.spawn.error = "The agent CLI check returned an invalid response.".into();
            return;
        };
        if let ClientMsg::SpawnSession { agent, .. } = &mut command {
            *agent = Some(resolved);
        }
        let status = &reply["status"];
        self.ui.spawn.install_output = status["output"].as_str().unwrap_or_default().to_owned();
        match status["state"].as_str() {
            Some("ready" | "unsupported") => {
                self.ui.spawn.pending = Some(self.backend.command(command));
            }
            Some("missing" | "failed") if offer_install => {
                self.ui.spawn.install_offer = Some((
                    Box::new(command),
                    status["command"].as_str().unwrap_or_default().to_owned(),
                ));
            }
            Some("installing") => {
                self.ui.spawn.installing = true;
                self.ui.spawn.install_poll = Some(Box::new(command));
            }
            _ => {
                self.ui.spawn.error = status["error"]
                    .as_str()
                    .filter(|error| !error.is_empty())
                    .unwrap_or("The agent CLI is still unavailable.")
                    .into()
            }
        }
    }

    pub fn spawn_result(&mut self, seq: u64, result: &Result<Option<u64>, String>) {
        if self.ui.spawn.pending != Some(seq) {
            return;
        }
        self.ui.spawn.pending = None;
        match result {
            Ok(Some(id)) => {
                let draft = &self.ui.spawn;
                remember_project(draft.supervisor, draft.bucket, draft.project);
                if matches!(self.ui.overlay, Some(super::state::Overlay::Spawn(_))) {
                    self.ui.overlay = None;
                }
                self.ui.pending_session_selection = Some(*id);
            }
            Ok(None) => self.ui.spawn.error = "The controller did not return a session".into(),
            Err(error) => self.ui.spawn.error = error.clone(),
        }
    }
}
/// Orders names the way `localeCompare` does for plain names: letters
/// compare without regard to case, and case only breaks a tie.
fn locale_order(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| b.cmp(a))
}

const SUPERVISOR_PROJECTS: (&str, &str) = (
    "client-supervisor-spawn-projects",
    "pm.supervisorSpawnProjects",
);
const WORKER_PROJECTS: (&str, &str) = ("client-worker-spawn-projects", "pm.workerSpawnProjects");

fn remembered_projects(supervisor: bool) -> std::collections::HashMap<String, String> {
    let (file, key) = if supervisor {
        SUPERVISOR_PROJECTS
    } else {
        WORKER_PROJECTS
    };
    super::local_preferences::read(file, key)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn remember_project(supervisor: bool, bucket: u64, project: u64) {
    let (file, key) = if supervisor {
        SUPERVISOR_PROJECTS
    } else {
        WORKER_PROJECTS
    };
    let mut map = remembered_projects(supervisor);
    map.insert(bucket.to_string(), project.to_string());
    if let Ok(raw) = serde_json::to_string(&map) {
        super::local_preferences::write(file, key, &raw);
    }
}

/// `.spawn-pop`: the card a bucket's ＋ opens.
pub const POPOVER_WIDTH: f32 = 440.0;
/// `SPAWN_POPOVER_MARGIN`: how far the card keeps from the window edges.
pub const POPOVER_MARGIN: f32 = 12.0;
const POPOVER_GAP: f32 = 4.0;
const POPOVER_PADDING: [f32; 4] = [12.0, 30.0, 12.0, 14.0];
const CLOSE_SIZE: f32 = 22.0;
const CLOSE_INSET: f32 = 6.0;
const SENTENCE_SIZE: f32 = 12.5;
const SENTENCE_LINE: f32 = 2.1;
const CHIP_PADDING: [f32; 2] = [1.0, 7.0];
const CHIP_CARET_SIZE: f32 = 10.0;
const RADIO_DOT_SIZE: f32 = 10.0;
const FOLD_SIZE: f32 = 11.5;
const ACTIONS_GAP: f32 = 10.0;
const NOTE_SIZE: f32 = 11.0;
const KBD_OPACITY: f32 = 0.7;
const MORE_GAP: f32 = 10.0;
const PROMPT_ROWS: f32 = 3.0;
const MORE_MARGIN: f32 = 12.0;
const FIELD_GAP: f32 = 4.0;
/// Collapsed and expanded heights used to decide whether the card fits below its trigger.
const COLLAPSED_HEIGHT: f32 = 121.0;
const EXPANDED_HEIGHT: f32 = 460.0;

/// The card's window origin for a trigger, as `spawnPopoverPosition` places it.
pub fn position(trigger: iced::Rectangle, size: iced::Size, viewport: iced::Size) -> iced::Point {
    let mut left = trigger.x;
    if left + size.width > viewport.width - POPOVER_MARGIN {
        left = (viewport.width - size.width - POPOVER_MARGIN).max(POPOVER_MARGIN);
    }
    left = left.max(POPOVER_MARGIN);
    let mut top = trigger.y + trigger.height + POPOVER_GAP;
    if top + size.height > viewport.height - POPOVER_MARGIN {
        let above = trigger.y - size.height - POPOVER_GAP;
        top = if above >= POPOVER_MARGIN {
            above
        } else {
            (viewport.height - size.height - POPOVER_MARGIN).max(POPOVER_MARGIN)
        };
    }
    iced::Point::new(left, top)
}

/// The probe key of the ＋ that opens a bucket's card.
pub fn trigger_key(bucket: u64) -> String {
    format!("spawn-trigger-{bucket}")
}

/// Where the open card sits, from its trigger when one has been laid out.
pub fn placement(app: &App) -> iced::Point {
    let width = POPOVER_WIDTH.min(app.ui.viewport.width - 2.0 * POPOVER_MARGIN);
    let height = if app.ui.spawn.advanced {
        EXPANDED_HEIGHT
    } else {
        COLLAPSED_HEIGHT
    };
    let trigger =
        super::probe::bounds(&trigger_key(app.ui.spawn.bucket)).unwrap_or(iced::Rectangle::new(
            iced::Point::new(design::RAIL_WIDTH, design::TOPBAR_HEIGHT),
            iced::Size::new(0.0, 0.0),
        ));
    position(
        trigger,
        iced::Size::new(width, height),
        iced::Size::new(app.ui.viewport.width, app.ui.viewport.height),
    )
}

fn agent_choice(kind: Option<AgentKind>) -> &'static str {
    match kind {
        Some(AgentKind::Codex) => "codex",
        Some(AgentKind::Gemini) => "gemini",
        Some(AgentKind::OpenCode) => "opencode",
        Some(AgentKind::Antigravity) => "antigravity",
        Some(AgentKind::Grok) => "grok",
        _ => "claude",
    }
}

/// The adapters a spawn can pick, by select value and label.
const AGENTS: [(&str, &str); 6] = [
    ("claude", "Claude"),
    ("codex", "Codex"),
    ("gemini", "Gemini"),
    ("opencode", "OpenCode"),
    ("antigravity", "Antigravity"),
    ("grok", "Grok Build"),
];

fn agent_label(value: &str) -> &'static str {
    AGENTS
        .iter()
        .find(|(id, _)| *id == value)
        .map_or(AGENTS[0].1, |(_, label)| label)
}

/// The agent the project, then the bucket, picks when the spawn does not.
fn inherited_agent(app: &App) -> (&'static str, &'static str) {
    let project = app.projects.get(&app.ui.spawn.project);
    let bucket = project
        .and_then(|project| app.buckets.get(&project.bucket_id))
        .or_else(|| app.buckets.get(&app.ui.spawn.bucket));
    if let Some(agent) = project.and_then(|project| project.default_agent) {
        (agent_choice(Some(agent)), "project")
    } else if let Some(agent) = bucket.and_then(|bucket| bucket.default_agent) {
        (agent_choice(Some(agent)), "bucket")
    } else {
        ("claude", "fallback")
    }
}

fn chip_style(
    d: design::Design,
) -> impl Fn(&iced::Theme, iced::widget::button::Status) -> iced::widget::button::Style {
    move |_, status| {
        let hovered = matches!(
            status,
            iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
        );
        iced::widget::button::Style {
            background: Some(d.color("panel").into()),
            text_color: d.color("text"),
            border: iced::Border {
                color: if hovered {
                    d.color("blue")
                } else {
                    d.color("line")
                },
                width: 1.0,
                radius: d.px("radius-chip").into(),
            },
            ..Default::default()
        }
    }
}

fn spawn_slot<'a>(
    d: design::Design,
    label: &str,
    control: Element<'a, Message>,
) -> Element<'a, Message> {
    column![
        txt(d, d.label(label), 11.0).color(d.color("muted")),
        control,
    ]
    .spacing(4)
    .width(iced::Fill)
    .into()
}

fn chip<'a>(
    app: &App,
    key: Chip,
    label: String,
    options: Vec<(String, bool, Message)>,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let line = iced::widget::text::LineHeight::Absolute((SENTENCE_SIZE * SENTENCE_LINE).into());
    let face = row![
        txt(d, label, SENTENCE_SIZE)
            .font(d.font())
            .line_height(line)
            .width(iced::Fill),
        txt(d, "▾", CHIP_CARET_SIZE)
            .color(d.color("muted"))
            .line_height(line),
    ]
    .spacing(8)
    .align_y(iced::Center)
    .width(iced::Fill);
    // Plain buttons are skipped by focus, which left the profile select first.
    let trigger = super::controls::button(face)
        .width(iced::Fill)
        .padding(design::inside_border(CHIP_PADDING, 1.0))
        .style(chip_style(d))
        .on_press(Message::Ui(Action::SpawnChip(key)));
    let open = app.ui.spawn.chip_menu == Some(key);
    let menu = open.then(|| {
        let width = super::popover::MENU_MIN_WIDTH;
        let items = column(
            options
                .into_iter()
                .map(|(label, active, message)| radio_item(d, label, active, message)),
        )
        .spacing(1);
        super::popover::frame(d, width, items)
    });
    super::anchored::anchored(
        iced::widget::container(trigger).width(iced::Fill),
        menu,
        super::anchored::Placement::BelowStart,
        POPOVER_GAP,
    )
    .margin(POPOVER_MARGIN)
    .on_press_outside(Message::Ui(Action::DismissSpawnChip))
    .into()
}

/// `.popover-item.popover-radio` inside the sentence, whose 2.1 line height
/// the menu inherits.
fn radio_item<'a>(
    d: design::Design,
    label: String,
    active: bool,
    message: Message,
) -> Element<'a, Message> {
    let line = iced::widget::text::LineHeight::Relative(SENTENCE_LINE);
    iced::widget::button(
        row![
            txt(d, if active { "●" } else { "○" }, RADIO_DOT_SIZE)
                .width(RADIO_DOT_SIZE)
                .line_height(line)
                .color(d.color(if active { "blue" } else { "muted" })),
            txt(d, label, 12.0)
                .line_height(line)
                .width(iced::Fill)
                .style(move |theme: &iced::Theme| {
                    iced::widget::text::Style {
                        color: active.then(|| design::Design::of(theme).color("bright")),
                    }
                }),
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .padding([6, 8])
    .width(iced::Fill)
    .style(move |theme, status| super::popover::item_style(theme, status, false))
    .on_press(message)
    .into()
}

fn field_label<'a>(d: design::Design, label: &str) -> Element<'a, Message> {
    txt(d, d.label(label), NOTE_SIZE)
        .font(d.font())
        .color(d.color("muted"))
        .into()
}

fn field<'a>(
    d: design::Design,
    label: &str,
    control: impl Into<Element<'a, Message>>,
) -> iced::widget::Column<'a, Message> {
    column![field_label(d, label), control.into()].spacing(FIELD_GAP)
}

pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let draft = &app.ui.spawn;
    let set = |field: Field, value: String| Message::Ui(Action::SpawnField(field, value));
    let project = app.projects.get(&draft.project);
    let bucket = app.buckets.get(&draft.bucket);
    let mut projects: Vec<_> = app
        .projects
        .values()
        .filter(|p| p.bucket_id == draft.bucket)
        .collect();
    projects.sort_by(|a, b| locale_order(&a.name, &b.name).then(a.id.cmp(&b.id)));
    let has_projects = !projects.is_empty();
    let allowed = project
        .filter(|p| !p.allowed_worker_ids.is_empty())
        .map(|p| &p.allowed_worker_ids)
        .or_else(|| {
            bucket
                .map(|b| &b.allowed_worker_ids)
                .filter(|ids| !ids.is_empty())
        });
    let mut workers: Vec<_> = app
        .data
        .workers
        .values()
        .filter(|w| allowed.is_none_or(|ids| ids.contains(&w.id)))
        .collect();
    workers.sort_by_key(|w| w.id);
    let host_label = match app.data.workers.get(&draft.host) {
        Some(worker) => worker.name.clone(),
        None if draft.host == 0 => "local (disabled)".into(),
        None => format!("worker {} (unavailable)", draft.host),
    };
    let (inherited, source) = inherited_agent(app);
    let effective = if draft.agent.is_empty() {
        inherited
    } else {
        draft.agent.as_str()
    };
    let role = chip(
        app,
        Chip::Role,
        if draft.supervisor {
            "supervisor"
        } else {
            "worker"
        }
        .into(),
        vec![
            (
                "worker".into(),
                !draft.supervisor,
                set(Field::Role, "worker".into()),
            ),
            (
                "supervisor".into(),
                draft.supervisor,
                set(Field::Role, "supervisor".into()),
            ),
        ],
    );
    let project_chip = chip(
        app,
        Chip::Project,
        project.map_or_else(|| "project".into(), |p| p.name.clone()),
        projects
            .iter()
            .map(|p| {
                (
                    p.name.clone(),
                    p.id == draft.project,
                    set(Field::Project, p.id.to_string()),
                )
            })
            .collect(),
    );
    let host_chip = chip(
        app,
        Chip::Host,
        host_label,
        workers
            .iter()
            .map(|w| {
                let name = if w.id == 0 {
                    format!("{} (local)", w.name)
                } else {
                    w.name.clone()
                };
                let offline = if w.online { "" } else { " — offline" };
                (
                    format!("{name}{offline}"),
                    w.id == draft.host,
                    set(Field::Host, w.id.to_string()),
                )
            })
            .collect(),
    );
    let mut agent_options = vec![(
        format!("{} — {source} default", agent_label(inherited)),
        draft.agent.is_empty(),
        set(Field::Agent, String::new()),
    )];
    agent_options.extend(AGENTS.iter().map(|(id, label)| {
        (
            (*label).to_owned(),
            draft.agent == *id,
            set(Field::Agent, (*id).to_owned()),
        )
    }));
    let agent_chip = chip(
        app,
        Chip::Agent,
        agent_label(effective).into(),
        agent_options,
    );
    let form = column![
        txt(d, "New session", 13.0)
            .font(d.weight(iced::font::Weight::Semibold))
            .color(d.color("bright")),
        row![
            spawn_slot(d, "Role", role),
            spawn_slot(d, "Project", project_chip)
        ]
        .spacing(12),
        row![
            spawn_slot(d, "Worker", host_chip),
            spawn_slot(d, "Agent", agent_chip)
        ]
        .spacing(12),
        profile_field(app),
    ]
    .spacing(10);
    let mut body = column![form];
    let note = |text: String, color: &str| -> Element<'_, Message> {
        iced::widget::container(txt(d, text, NOTE_SIZE).color(d.color(color)))
            .padding(iced::Padding {
                top: 6.0,
                ..Default::default()
            })
            .into()
    };
    if !has_projects {
        body = body.push(
            iced::widget::container(
                txt(d, "no projects yet — create one under Settings first", 12.0)
                    .color(d.color("muted")),
            )
            .padding([4, 0]),
        );
    }
    let blocker = app.spawn_blocker();
    if app.data.workers.is_empty() {
        body = body.push(note(
            "no workers registered; local worker is disabled for this daemon".into(),
            "red",
        ));
    } else if let Some(reason) = &blocker {
        body = body.push(note(reason.clone(), "red"));
    }
    if let Some((command, install)) = &draft.install_offer {
        let description = match command.as_ref() {
            ClientMsg::SpawnSession {
                agent: Some(agent),
                worker_id: Some(worker),
                ..
            } => format!(
                "Install {} on the selected worker ({}), then start this session?",
                agent.as_str(),
                worker
            ),
            _ => "Install the agent CLI before starting this session?".into(),
        };
        body = body.push(
            column![
                txt(d, description, 12.0),
                txt(d, install.clone(), 11.0).font(design::MONO),
                row![
                    plain(d, "Cancel", Action::SpawnCancelInstall),
                    super::forms::action(app, "Install", Action::SpawnInstall, false),
                ]
                .spacing(8),
            ]
            .spacing(8)
            .padding(iced::Padding {
                top: 8.0,
                ..Default::default()
            }),
        );
    } else if draft.installing {
        body = body.push(
            column![
                txt(d, "Installing agent CLI…", 12.0),
                super::scroll_fade::fade(
                    &app.ui.scroll_fade,
                    "spawn-install-output",
                    iced::widget::scrollable(
                        txt(d, &draft.install_output, 11.0).font(design::MONO)
                    ),
                )
                .height(120),
            ]
            .spacing(8)
            .padding(iced::Padding {
                top: 8.0,
                ..Default::default()
            }),
        );
    }
    if !draft.error.is_empty() {
        body = body.push(note(draft.error.clone(), "red"));
    }
    let busy = draft.pending.is_some() || draft.harness_pending.is_some() || draft.installing;
    let fold = iced::widget::button(
        txt(
            d,
            if draft.advanced {
                "▴ fewer options"
            } else {
                "▾ permissions and directory"
            },
            FOLD_SIZE,
        )
        .line_height(iced::widget::text::LineHeight::Absolute(
            (FOLD_SIZE * 1.5).into(),
        )),
    )
    .padding(0)
    .style(|theme, status| {
        let d = design::Design::of(theme);
        let hovered = matches!(
            status,
            iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
        );
        iced::widget::button::Style {
            text_color: d.color(if hovered { "bright" } else { "muted" }),
            ..Default::default()
        }
    })
    .on_press(Message::Ui(Action::SpawnAdvanced));
    body = body.push(
        row![
            fold,
            iced::widget::space::horizontal(),
            spawn_button(
                app,
                busy,
                has_projects && blocker.is_none() && draft.install_offer.is_none()
            )
        ]
        .spacing(ACTIONS_GAP)
        .align_y(iced::Center)
        .padding(iced::Padding {
            top: ACTIONS_GAP,
            ..Default::default()
        }),
    );
    if draft.advanced {
        body = body.push(more(app));
    }
    let close = iced::widget::button(
        iced::widget::container(
            txt(d, "✕", 12.0).line_height(iced::widget::text::LineHeight::Relative(1.0)),
        )
        .center(iced::Fill),
    )
    .width(CLOSE_SIZE)
    .height(CLOSE_SIZE)
    .padding(0)
    .style(|theme, status| {
        let d = design::Design::of(theme);
        let hovered = matches!(
            status,
            iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
        );
        iced::widget::button::Style {
            background: hovered.then(|| d.color("panel").into()),
            text_color: d.color(if hovered { "bright" } else { "muted" }),
            border: iced::Border {
                radius: d.px("radius-btn").into(),
                ..Default::default()
            },
            ..Default::default()
        }
    })
    .on_press(Message::Ui(Action::CloseOverlay));
    let [top, right, bottom, left] = POPOVER_PADDING;
    let width = POPOVER_WIDTH.min(app.ui.viewport.width - 2.0 * POPOVER_MARGIN);
    iced::widget::container(iced::widget::stack![
        iced::widget::container(body)
            .padding(iced::Padding {
                top,
                right,
                bottom,
                left
            })
            .width(iced::Fill),
        iced::widget::container(close)
            .width(iced::Fill)
            .align_x(iced::alignment::Horizontal::Right)
            .padding(CLOSE_INSET),
    ])
    .width(width)
    .padding(1)
    .style(move |_| iced::widget::container::Style {
        background: Some(d.color("panel-2").into()),
        border: iced::Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-menu").into(),
        },
        shadow: d.shadow("shadow-md"),
        text_color: Some(d.color("text")),
        ..Default::default()
    })
    .into()
}

/// `.btn.btn-primary` reading "spawn ⏎".
fn spawn_button<'a>(app: &App, busy: bool, enabled: bool) -> Element<'a, Message> {
    use iced::widget::{rich_text, text::Span};
    let d = app.ui.design;
    let size = d.px("btn-size");
    let font = d.btn_primary_font();
    let mut spans =
        vec![
            Span::<'static, ()>::new(d.btn_label(if busy { "spawning…" } else { "spawn" }))
                .font(font),
        ];
    if !busy {
        spans.push(Span::new(" ⏎").font(font).color(iced::Color {
            a: KBD_OPACITY,
            ..d.color("blue")
        }));
    }
    iced::widget::button(
        rich_text(spans)
            .size(size)
            .line_height(iced::widget::text::LineHeight::Absolute(
                (size * 1.5).into(),
            ))
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding(design::inside_border(d.padding("btn-pad"), 1.0))
    .style(design::btn_primary)
    .on_press_maybe((!busy && enabled).then_some(Message::Ui(Action::SpawnSubmit)))
    .into()
}

/// `.spawn-pop-more`: the fields behind "permissions and directory".
fn more(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let draft = &app.ui.spawn;
    let mut fields = column![permission_field(app)].spacing(MORE_GAP);
    fields = fields
        .push(directory_field(app))
        .push(title_field(app))
        .push(field(
            d,
            "starting prompt (optional)",
            prompt_editor(
                d,
                &draft.prompt,
                "rarely needed — you brief the agent in its terminal",
                PROMPT_ROWS,
            ),
        ));
    if !draft.supervisor {
        fields = fields.push(
            super::controls::checkbox(!draft.restrict_items_api)
                .label("Items API — let this Worker file and update board items")
                .text_size(12)
                .on_toggle(|enabled| Message::Ui(Action::SpawnItemsApi(enabled))),
        );
    }
    let divider = iced::widget::container(iced::widget::space::horizontal())
        .width(iced::Fill)
        .height(1)
        .style(move |_| iced::widget::container::Style {
            background: Some(d.color("line").into()),
            ..Default::default()
        });
    column![divider, fields]
        .spacing(MORE_MARGIN)
        .padding(iced::Padding {
            top: MORE_MARGIN,
            ..Default::default()
        })
        .into()
}

/// The permission mode select with its effective-mode note and bypass warning.
fn permission_field(app: &App) -> iced::widget::Column<'_, Message> {
    let d = app.ui.design;
    let draft = &app.ui.spawn;
    let permissions = vec![
        choice("inherit", "inherit (project default)"),
        choice("default", "default"),
        choice("auto", "auto"),
        choice("bypass", "bypass (dangerous)"),
    ];
    let mut permission = field(
        d,
        "permission mode",
        select(d, permissions, &draft.permission, Field::Permission),
    );
    if draft.permission == "inherit" {
        if let Some(project) = app.projects.get(&draft.project) {
            let bucket = app.buckets.get(&project.bucket_id);
            let effective = [
                project.permission_mode,
                bucket.map_or(PermissionMode::Inherit, |b| b.permission_mode),
            ]
            .into_iter()
            .find(|mode| *mode != PermissionMode::Inherit)
            .unwrap_or(PermissionMode::Default);
            let (label, bypass) = match effective {
                PermissionMode::Auto => ("auto", false),
                PermissionMode::Bypass => ("bypass", true),
                _ => ("default", false),
            };
            use iced::widget::{rich_text, text::Span};
            let mut value = Span::<'static, ()>::new(label);
            if bypass {
                value = value
                    .color(d.color("red"))
                    .font(d.weight(iced::font::Weight::Semibold));
            }
            permission = permission.push(
                rich_text([Span::new("effective: "), value])
                    .size(NOTE_SIZE)
                    .line_height(iced::widget::text::LineHeight::Relative(1.5))
                    .font(d.font())
                    .color(d.color("muted")),
            );
        }
    }
    if draft.permission == "bypass" {
        permission = permission.push(
            txt(
                d,
                "bypass skips every permission check for this session",
                NOTE_SIZE,
            )
            .color(d.color("red")),
        );
    }
    permission
}

fn profile_field(app: &App) -> iced::widget::Column<'_, Message> {
    let d = app.ui.design;
    let mut profiles = vec![choice(0, "N/A (harness default)")];
    let mut models: Vec<_> = app.data.models.values().collect();
    models.sort_by(|a, b| locale_order(&a.name, &b.name));
    profiles.extend(models.into_iter().map(|m| choice(m.id, &m.name)));
    let mut column = field(
        d,
        "Model profile",
        select(
            d,
            profiles,
            &app.ui.spawn.profile.to_string(),
            Field::Profile,
        ),
    );
    if let Some(reason) = profile_rejection(app) {
        column = column.push(txt(d, reason, NOTE_SIZE).color(d.color("red")));
    }
    column
}

fn profile_rejection(app: &App) -> Option<String> {
    let draft = &app.ui.spawn;
    let project = app.projects.get(&draft.project);
    let bucket = project
        .and_then(|project| app.buckets.get(&project.bucket_id))
        .or_else(|| app.buckets.get(&draft.bucket));
    let id = if draft.profile != 0 {
        Some(draft.profile)
    } else {
        project
            .and_then(|project| project.model_profile_id)
            .or(bucket.and_then(|bucket| bucket.model_profile_id))
    }?;
    let profile = app.data.models.get(&id)?;
    let agent_id = if draft.agent.is_empty() {
        inherited_agent(app).0
    } else {
        draft.agent.as_str()
    };
    let agent = match agent_id {
        "codex" => pm_protocol::domain::AgentKind::Codex,
        "gemini" => pm_protocol::domain::AgentKind::Gemini,
        "opencode" => pm_protocol::domain::AgentKind::OpenCode,
        "antigravity" => pm_protocol::domain::AgentKind::Antigravity,
        "grok" => pm_protocol::domain::AgentKind::Grok,
        _ => pm_protocol::domain::AgentKind::ClaudeCode,
    };
    let spoken = app
        .data
        .agent_dialects
        .iter()
        .find(|entry| entry.agent == agent)
        .map(|entry| entry.dialects.as_slice())
        .unwrap_or(&[]);
    if spoken.is_empty()
        || spoken.iter().any(|dialect| {
            profile
                .endpoints
                .iter()
                .any(|endpoint| endpoint.dialect == *dialect)
        })
    {
        return None;
    }
    Some(format!("{} cannot use this profile", agent_label(agent_id)))
}

fn directory_field(app: &App) -> iced::widget::Column<'_, Message> {
    let draft = &app.ui.spawn;
    field(
        app.ui.design,
        "working directory",
        super::directories::view(
            app,
            super::directories::Target::Spawn,
            draft.host,
            &draft.directory,
            "/home/you/src/project",
        ),
    )
}

fn title_field(app: &App) -> iced::widget::Column<'_, Message> {
    let d = app.ui.design;
    field(
        d,
        "title (optional)",
        super::controls::input("what this session is for", &app.ui.spawn.title)
            .font(d.font())
            .size(d.px("base-font-size"))
            .line_height(iced::widget::text::LineHeight::Relative(design::FIELD_LINE))
            .padding(design::inside_border(design::FIELD_PADDING, 1.0))
            .style(design::field_input)
            .on_input(|s| Message::Ui(Action::SpawnField(Field::Title, s))),
    )
}

/// A `textarea` of `rows` lines in the global control style, with its resize grip.
fn prompt_editor<'a>(
    d: design::Design,
    content: &'a text_editor::Content,
    placeholder: &'a str,
    rows: f32,
) -> Element<'a, Message> {
    iced::widget::stack![
        super::field_ring::field_ring(
            text_editor(content)
                .id(PROMPT_ID)
                .placeholder(placeholder)
                .font(d.font())
                .size(d.px("base-font-size"))
                .line_height(iced::widget::text::LineHeight::Relative(design::FIELD_LINE))
                .height(
                    rows * d.px("base-font-size") * design::FIELD_LINE
                        + 2.0 * (design::FIELD_PADDING[0] + 1.0)
                )
                .padding(design::inside_border(design::FIELD_PADDING, 1.0))
                .style(design::field_editor)
                .on_action(|action| Message::Ui(Action::SpawnPrompt(action)))
        ),
        iced::widget::container(super::kit::native_glyph(d, super::kit::NativeGlyph::Grip))
            .width(iced::Fill)
            .height(iced::Fill)
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::alignment::Vertical::Bottom)
            .padding(super::kit::GRIP_INSET),
    ]
    .into()
}

const DIALOG_PROMPT_ROWS: f32 = 6.0;
/// The prompt the spawn dialog focuses when it opens.
pub const PROMPT_ID: &str = "spawn-prompt";
const DIALOG_TEXT_SIZE: f32 = 13.0;

/// The `SpawnDialog` modal: every spawn field at once, with cancel and spawn.
pub fn dialog(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let draft = &app.ui.spawn;
    let viewport = iced::Size::new(app.ui.viewport.width, app.ui.viewport.height);
    let bucket = app.buckets.get(&draft.bucket);
    let mut projects: Vec<_> = app
        .projects
        .values()
        .filter(|p| p.bucket_id == draft.bucket)
        .collect();
    projects.sort_by(|a, b| locale_order(&a.name, &b.name).then(a.id.cmp(&b.id)));
    let has_projects = !projects.is_empty();
    let project = app.projects.get(&draft.project);
    let note = |text: String| -> Element<'_, Message> {
        txt(d, text, NOTE_SIZE).color(d.color("muted")).into()
    };
    let warn = |text: String| -> Element<'_, Message> {
        txt(d, text, NOTE_SIZE).color(d.color("red")).into()
    };
    let mut fields: Vec<Element<'_, Message>> = vec![super::modal::title(
        d,
        &format!(
            "new session in {}",
            bucket.map_or("bucket", |b| b.name.as_str())
        ),
    )];
    if !has_projects {
        fields.push(
            txt(
                d,
                "no projects yet — create one under Settings first",
                DIALOG_TEXT_SIZE,
            )
            .color(d.color("muted"))
            .into(),
        );
    }
    if app.data.workers.is_empty() {
        fields.push(warn(
            "no workers registered; local worker is disabled for this daemon".into(),
        ));
    }
    let project_choices = projects.iter().map(|p| choice(p.id, &p.name)).collect();
    fields.push(
        field(
            d,
            "project",
            select_with_placeholder(
                d,
                project_choices,
                &draft.project.to_string(),
                Field::Project,
                "pick a project…",
            ),
        )
        .into(),
    );
    let allowed = project
        .filter(|p| !p.allowed_worker_ids.is_empty())
        .map(|p| &p.allowed_worker_ids)
        .or_else(|| {
            bucket
                .map(|b| &b.allowed_worker_ids)
                .filter(|ids| !ids.is_empty())
        });
    let mut workers: Vec<_> = app
        .data
        .workers
        .values()
        .filter(|w| allowed.is_none_or(|ids| ids.contains(&w.id)))
        .collect();
    workers.sort_by_key(|w| w.id);
    let selected_worker = app.data.workers.get(&draft.host);
    if workers.len() > 1 || selected_worker.is_none() {
        let mut hosts: Vec<Choice> = Vec::new();
        if selected_worker.is_none() {
            hosts.push(choice(
                draft.host,
                if draft.host == 0 {
                    "local (disabled)".to_owned()
                } else {
                    format!("worker {} (unavailable)", draft.host)
                },
            ));
        }
        hosts.extend(workers.iter().map(|w| {
            let name = if w.id == 0 {
                format!("{} (local)", w.name)
            } else {
                w.name.clone()
            };
            let offline = if w.online { "" } else { " — offline" };
            choice(w.id, format!("{name}{offline}"))
        }));
        fields.push(
            field(
                d,
                "worker",
                select(d, hosts, &draft.host.to_string(), Field::Host),
            )
            .into(),
        );
    }
    let blocker = app.spawn_blocker();
    if let Some(reason) = blocker.as_ref().filter(|_| !app.data.workers.is_empty()) {
        fields.push(warn(reason.clone()));
    }
    fields.push(directory_field(app).into());
    let (inherited, source) = inherited_agent(app);
    let mut agents = vec![choice(
        "",
        format!("{} — {source} default", agent_label(inherited)),
    )];
    agents.extend(AGENTS.iter().map(|(id, label)| choice(id, *label)));
    let effective = if draft.agent.is_empty() {
        format!("Effective: {} · {source} default", agent_label(inherited))
    } else {
        format!(
            "Effective: {} · this spawn override",
            agent_label(&draft.agent)
        )
    };
    fields.push(
        field(d, "agent", select(d, agents, &draft.agent, Field::Agent))
            .push(note(effective))
            .into(),
    );
    fields.push(profile_field(app).into());
    let roles = vec![
        choice("worker", "Worker — execute tasks in this project"),
        choice(
            "supervisor",
            "Supervisor — manage this bucket and spawn Workers",
        ),
    ];
    let mut role = field(
        d,
        "role",
        select(
            d,
            roles,
            if draft.supervisor {
                "supervisor"
            } else {
                "worker"
            },
            Field::Role,
        ),
    );
    if draft.supervisor {
        role = role.push(note(
            "bucket-level authority; launches here using this project's worker, cwd, and permissions"
                .into(),
        ));
    }
    fields.push(role.into());
    fields.push(permission_field(app).into());
    fields.push(title_field(app).into());
    let (prompt_label, prompt_placeholder) = if draft.supervisor {
        (
            "mission (optional)",
            "what this supervisor should drive — leave blank to brief it in its terminal",
        )
    } else {
        (
            "prompt (optional)",
            "the task to hand the agent — leave blank to start the agent and type in its terminal",
        )
    };
    fields.push(
        field(
            d,
            prompt_label,
            prompt_editor(d, &draft.prompt, prompt_placeholder, DIALOG_PROMPT_ROWS),
        )
        .into(),
    );
    if !draft.supervisor {
        let disclosure = iced::widget::button(
            row![
                super::kit::native_glyph(
                    d,
                    if draft.advanced {
                        super::kit::NativeGlyph::DisclosureOpen
                    } else {
                        super::kit::NativeGlyph::DisclosureClosed
                    }
                ),
                txt(d, "advanced restrictions", DIALOG_TEXT_SIZE),
            ]
            .spacing(super::kit::DISCLOSURE_GAP)
            .align_y(iced::Center),
        )
        .padding(0)
        .style(|theme, _| iced::widget::button::Style {
            text_color: design::Design::of(theme).color("text"),
            ..Default::default()
        })
        .on_press(Message::Ui(Action::SpawnAdvanced));
        let mut restrictions = column![disclosure].spacing(4);
        if draft.advanced {
            restrictions = restrictions.push(
                super::controls::checkbox(!draft.restrict_items_api)
                    .label("Items API — let this Worker file and update board items")
                    .text_size(DIALOG_TEXT_SIZE)
                    .on_toggle(|enabled| Message::Ui(Action::SpawnItemsApi(enabled))),
            );
        }
        fields.push(restrictions.into());
    }
    if let Some(panel) = install_panel(app) {
        fields.push(panel);
    }
    if !draft.error.is_empty() {
        fields.push(warn(draft.error.clone()));
    }
    let busy = draft.pending.is_some() || draft.harness_pending.is_some() || draft.installing;
    let enabled = has_projects && blocker.is_none() && draft.install_offer.is_none();
    let actions = vec![
        super::shell::btn(d, "cancel", Some(Message::Ui(Action::CloseOverlay)), false),
        super::shell::btn(
            d,
            if busy { "spawning…" } else { "spawn" },
            (!busy && enabled).then_some(Message::Ui(Action::SpawnSubmit)),
            true,
        ),
    ];
    super::modal::frame(d, viewport, fields, actions)
}

fn install_panel(app: &App) -> Option<Element<'_, Message>> {
    let d = app.ui.design;
    let draft = &app.ui.spawn;
    if let Some((command, install)) = &draft.install_offer {
        let description = match command.as_ref() {
            ClientMsg::SpawnSession {
                agent: Some(agent),
                worker_id: Some(worker),
                ..
            } => format!(
                "Install {} on the selected worker ({}), then start this session?",
                agent.as_str(),
                worker
            ),
            _ => "Install the agent CLI before starting this session?".into(),
        };
        return Some(
            column![
                txt(d, description, 12.0),
                txt(d, install.clone(), 11.0).font(design::MONO),
                row![
                    plain(d, "Cancel", Action::SpawnCancelInstall),
                    super::forms::action(app, "Install", Action::SpawnInstall, false),
                ]
                .spacing(8),
            ]
            .spacing(8)
            .into(),
        );
    }
    draft.installing.then(|| {
        column![
            txt(d, "Installing agent CLI…", 12.0),
            super::scroll_fade::fade(
                &app.ui.scroll_fade,
                "spawn-install-panel",
                iced::widget::scrollable(txt(d, &draft.install_output, 11.0).font(design::MONO)),
            )
            .height(120),
        ]
        .spacing(8)
        .into()
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_press_outside_a_chip_menu_closes_it_and_leaves_the_card_open() {
        use super::super::state::{Action, Overlay};
        use super::Chip;
        let mut app = crate::App::boot().0;
        app.ui.overlay = Some(Overlay::Spawn(7));
        app.ui.spawn.chip_menu = Some(Chip::Role);
        let _ = app.ui_update(Action::DismissSpawnChip);
        assert!(app.ui.spawn.chip_menu.is_none());
        assert!(matches!(app.ui.overlay, Some(Overlay::Spawn(7))));
    }

    #[test]
    fn missing_agent_waits_for_confirmation_before_requesting_install() {
        use super::super::state::{Action, Overlay, Request};
        use pm_protocol::domain::{AgentKind, ClientMsg, PermissionMode};
        let mut app = crate::App::boot().0;
        app.ui.overlay = Some(Overlay::Spawn(7));
        app.ui.spawn.harness_pending = Some(5);
        let command = ClientMsg::SpawnSession {
            project_id: 1,
            worker_id: Some(2),
            agent: None,
            task_title: String::new(),
            task_prompt: String::new(),
            cwd: String::new(),
            permission_mode: PermissionMode::Inherit,
            items_api: false,
            supervisor_api: false,
            model_profile_id: None,
            host: String::new(),
            initial_cols: None,
            initial_rows: None,
        };
        app.spawn_harness_result(
            5,
            command,
            true,
            Ok(&serde_json::json!({
                "agent":"codex", "status":{"state":"missing","command":"fixture install"}
            })),
        );
        assert!(app.ui.requests.is_empty());
        assert!(matches!(
            app.ui.spawn.install_offer.as_ref().map(|(c, _)| c.as_ref()),
            Some(ClientMsg::SpawnSession {
                agent: Some(AgentKind::Codex),
                worker_id: Some(2),
                ..
            })
        ));
        let previous = app.ui.spawn.install_offer.clone();
        let _ = app.ui_update(Action::SpawnCancelInstall);
        assert!(app.ui.spawn.install_offer.is_none());
        assert!(matches!(app.ui.overlay, Some(Overlay::Spawn(7))));
        assert!(app.ui.requests.is_empty());
        app.ui.spawn.install_offer = previous;
        app.install_spawn_agent();
        assert!(app.ui.spawn.install_offer.is_none());
        let id = app.ui.spawn.harness_pending.unwrap();
        let Some(Request::SpawnHarness(command, false)) = app.ui.requests.remove(&id) else {
            panic!("expected tracked install request");
        };
        app.spawn_harness_result(
            id,
            *command,
            false,
            Ok(&serde_json::json!({
                "agent":"codex", "status":{"state":"installing"}
            })),
        );
        assert!(app.ui.spawn.installing);
        app.poll_spawn_install();
        let poll_id = app.ui.spawn.harness_pending.unwrap();
        assert_ne!(id, poll_id);
        let Some(Request::SpawnHarness(command, false)) = app.ui.requests.remove(&poll_id) else {
            panic!("expected tracked status poll");
        };
        let _ = app.ui_update(Action::CloseOverlay);
        app.spawn_harness_result(
            poll_id,
            *command,
            false,
            Ok(&serde_json::json!({
                "agent":"codex", "status":{"state":"ready"}
            })),
        );
        assert!(app.ui.spawn.pending.is_none());
        assert!(!app.ui.spawn.installing);
    }

    #[test]
    fn spawn_preflight_preserves_worker_api_restriction_and_supervisor_access() {
        use super::super::state::{Action, Request};
        use pm_protocol::domain::{ClientMsg, PermissionMode, Project};
        let mut app = crate::App::boot().0;
        app.projects.insert(
            1,
            Project {
                id: 1,
                bucket_id: 1,
                name: String::new(),
                path: String::new(),
                permission_mode: PermissionMode::Default,
                default_agent: None,
                model_profile_id: None,
                worker_id: None,
                allowed_worker_ids: vec![],
                worker_paths: vec![],
            },
        );
        app.ui.spawn.bucket = 1;
        app.ui.spawn.project = 1;
        app.ui
            .pages
            .insert("spawn-host".into(), serde_json::json!({"status":"ready"}));
        app.data.workers.insert(
            0,
            pm_protocol::domain::Worker {
                id: 0,
                name: "local".into(),
                hostname: String::new(),
                platform: String::new(),
                online: true,
                default_project_root: String::new(),
                last_seen_at_unix_ms: None,
                pm_version: String::new(),
                runtime: String::new(),
                container: String::new(),
                connect_mode: pm_protocol::domain::ConnectMode::Accept,
                endpoint: String::new(),
            },
        );
        for (supervisor, enabled, expected) in [
            (false, true, true),
            (false, false, false),
            (true, false, true),
        ] {
            app.ui.spawn.supervisor = supervisor;
            let _ = app.ui_update(Action::SpawnItemsApi(enabled));
            app.submit_spawn();
            let request = app.ui.spawn.harness_pending.unwrap();
            let Some(Request::SpawnHarness(command, _)) = app.ui.requests.remove(&request) else {
                panic!("expected spawn preflight request");
            };
            assert!(matches!(*command, ClientMsg::SpawnSession {
                items_api, supervisor_api, ..
            } if items_api == expected && supervisor_api == supervisor));
            app.cancel_spawn_preflight();
        }
    }

    #[test]
    fn unavailable_worker_blocks_spawn_until_project_path_check_arrives() {
        let mut app = crate::App::boot().0;
        app.ui.spawn.project = 7;
        app.ui.spawn.host = 42;
        assert_eq!(
            app.spawn_blocker().as_deref(),
            Some("worker 42 is not registered")
        );
        app.ui.pages.insert(
            "spawn-host".into(),
            serde_json::json!({
                "status":"path-missing", "detail":"Project path missing"
            }),
        );
        assert_eq!(app.spawn_blocker().as_deref(), Some("Project path missing"));
    }

    #[test]
    fn reopening_spawn_preserves_the_submitted_request_and_draft() {
        use super::super::state::{Action, Overlay};
        let mut app = crate::App::boot().0;
        app.ui.spawn.bucket = 7;
        app.ui.spawn.pending = Some(10);
        app.ui.spawn.title = "submitted".into();
        app.ui.overlay = Some(Overlay::Spawn(7));
        let _ = app.ui_update(Action::CloseOverlay);
        let _ = app.ui_update(Action::Overlay(Overlay::Spawn(8)));
        assert!(matches!(app.ui.overlay, Some(Overlay::Spawn(7))));
        assert_eq!(app.ui.spawn.title, "submitted");
        assert_eq!(app.ui.spawn.pending, Some(10));
        app.spawn_result(10, &Ok(Some(11)));
        assert_eq!(app.ui.pending_session_selection, Some(11));
        assert!(app.ui.overlay.is_none());
    }

    #[test]
    fn changing_hosts_invalidates_old_readiness_and_ignores_late_responses() {
        use std::sync::Arc;
        let mut app = crate::App::boot().0;
        app.ui.spawn.project = 7;
        app.check_spawn_host();
        let first = app.ui.latest["spawn-host"];
        app.ui.pages.insert(
            "spawn-host".into(),
            serde_json::json!({"status":"host-offline", "detail":"Offline"}),
        );
        assert_eq!(app.project_path_blocker(), Some("Offline"));
        app.spawn_field(super::Field::Host, "5".into());
        let second = app.ui.latest["spawn-host"];
        assert_ne!(first, second);
        assert_eq!(app.project_path_blocker(), None);
        app.api_result(
            first,
            Ok(Arc::new(serde_json::json!({"status":"host-offline"}))),
        );
        assert_eq!(app.project_path_blocker(), None);
        app.api_result(
            second,
            Ok(Arc::new(serde_json::json!({"status":"path-missing"}))),
        );
        assert_eq!(app.project_path_blocker(), Some("This host is not ready"));
    }

    #[test]
    fn the_plus_popover_defaults_to_a_supervisor_and_the_dialog_to_a_worker() {
        use pm_protocol::domain::{PermissionMode, Project};
        let mut app = crate::App::boot().0;
        for (id, name) in [(1, "beta"), (2, "Alpha")] {
            app.projects.insert(
                id,
                Project {
                    id,
                    bucket_id: 9,
                    name: name.into(),
                    path: format!("/work/{name}"),
                    permission_mode: PermissionMode::Inherit,
                    default_agent: None,
                    model_profile_id: None,
                    worker_id: None,
                    allowed_worker_ids: vec![],
                    worker_paths: vec![],
                },
            );
        }
        app.prepare_spawn(9);
        assert!(app.ui.spawn.supervisor && !app.ui.spawn.dialog);
        assert_eq!(app.ui.spawn.directory, "/work/Alpha");
        app.prepare_spawn_dialog(9);
        assert!(!app.ui.spawn.supervisor && app.ui.spawn.dialog);
        app.spawn_field(super::Field::Project, "1".into());
        assert_eq!(app.ui.spawn.directory, "/work/beta");
        app.spawn_field(super::Field::Role, "supervisor".into());
        assert_eq!(
            app.ui.spawn.project, 1,
            "the dialog keeps its project when the role changes"
        );
    }

    #[test]
    fn names_order_like_locale_compare() {
        use std::cmp::Ordering;
        assert_eq!(super::locale_order("alpha", "Default"), Ordering::Less);
        assert_eq!(super::locale_order("beta", "Alpha"), Ordering::Greater);
        assert_eq!(super::locale_order("a", "A"), Ordering::Less);
    }

    #[test]
    fn the_card_opens_below_its_trigger_and_flips_or_clamps_inside_the_window() {
        use iced::{Point, Rectangle, Size};
        let viewport = Size::new(1280.0, 800.0);
        let card = Size::new(440.0, 121.0);
        let plus = Rectangle::new(Point::new(245.0, 48.25), Size::new(22.0, 22.0));
        assert_eq!(
            super::position(plus, card, viewport),
            Point::new(245.0, 74.25)
        );
        let right = Rectangle::new(Point::new(1200.0, 48.0), Size::new(22.0, 22.0));
        assert_eq!(
            super::position(right, card, viewport).x,
            1280.0 - 440.0 - 12.0
        );
        let low = Rectangle::new(Point::new(245.0, 760.0), Size::new(22.0, 22.0));
        assert_eq!(super::position(low, card, viewport).y, 760.0 - 121.0 - 4.0);
    }

    #[test]
    fn opening_an_empty_bucket_clears_the_previous_spawn_draft() {
        let mut app = crate::App::boot().0;
        app.ui.spawn.project = 7;
        app.ui.spawn.title = "other bucket".into();
        app.ui
            .pages
            .insert("spawn-host".into(), serde_json::json!({"status":"ready"}));
        app.prepare_spawn(42);
        assert_eq!(app.ui.spawn.bucket, 42);
        assert_eq!(app.ui.spawn.project, 0);
        assert!(app.ui.spawn.title.is_empty());
        assert!(!app.ui.pages.contains_key("spawn-host"));
    }
}
