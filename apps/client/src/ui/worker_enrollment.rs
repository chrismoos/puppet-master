//! The Workers page's `AddWorkerDialog` and `ReenrollForm`: a `.set-modal`
//! holding a `.ui-form-card` whose questions sit beside the command they mint.

use super::{
    controls::button,
    design::{self, Design},
    kit,
    shell::txt,
    state::{Action, Overlay, Request},
};
use crate::{App, Message};
use iced::widget::{column, container, row, space, Column};
use iced::{Border, Color, Element, Fill, Length};
use std::collections::BTreeSet;

/// How long a Copy button reads "Copied".
pub const COPIED_RESET_MS: i64 = 1_500;

const LOCAL: &str = "local";
const REMOTE: &str = "remote";
const DIAL: &str = "dial";
const ACCEPT: &str = "accept";
const MACHINE: &str = "machine";
const LINUX: &str = "linux";
const MACOS: &str = "macos";
const LOCATION_ORDER: [&str; 2] = [LOCAL, REMOTE];
const PLATFORM_ORDER: [&str; 2] = [LINUX, MACOS];
const WORKER_TYPE_ORDER: [&str; 5] = [MACHINE, "docker", "podman", "incus", "lima"];
const SANDBOX_RUNTIMES: [&str; 3] = ["docker", "podman", "incus"];
const CONTROLLER_SCHEMES: [&str; 4] = ["http", "https", "ws", "wss"];
const LOOPBACK_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];
const DIRECTIONS: [(&str, &str, &str); 2] = [
    (
        DIAL,
        "Worker → Controller",
        "Most common. Use this when the worker can reach the controller directly, such as over the same private network.",
    ),
    (
        ACCEPT,
        "Controller → Worker",
        "Good for cloud instances, where the controller connects to the worker.",
    ),
];

/// `.modal.set-modal` width.
const DIALOG_WIDTH: f32 = 940.0;
/// `@media (max-width: 900px)` stacks `.set-page .ui-cols` into one column.
const COLUMNS_BREAKPOINT: f32 = 900.0;
/// `@media (max-width: 760px)` wraps the card header.
const HEADER_WRAP_BREAKPOINT: f32 = 760.0;
const BACKDROP_EDGE: f32 = 16.0;
const HEADER_PADDING: [f32; 2] = [12.0, 16.0];
const HEADER_GAP: f32 = 10.0;
const HEADER_WRAP_GAP: f32 = 2.0;
const TITLE_SIZE: f32 = 13.0;
const BODY_PADDING: f32 = 16.0;
const COLUMN_GAP: f32 = 24.0;
const FOOTER_PADDING: [f32; 2] = [10.0, 16.0];
const FOOTER_GAP: f32 = 8.0;
const LINE: f32 = 1.5;
const LABEL_SIZE: f32 = 12.0;
const HINT_SIZE: f32 = 12.0;
const HINT_CHARS: f32 = 68.0;
const FIELD_GAP: f32 = 5.0;
const FIELD_SPACING: f32 = 14.0;
const ERROR_MARGIN: f32 = 14.0;
const SEG_PADDING: f32 = 2.0;
const SEG_GAP: f32 = 2.0;
const SEG_BUTTON_HEIGHT: f32 = 24.0;
const SEG_BUTTON_SIDE: f32 = 10.0;
const SEG_TEXT_SIZE: f32 = 12.0;
const CHOICE_GAP: f32 = 6.0;
const CHOICE_PADDING: [f32; 2] = [9.0, 12.0];
const CHOICE_INNER_GAP: f32 = 10.0;
const CHOICE_DETAIL_SIZE: f32 = 12.0;
/// Chromium's 13px radio, set 3px down to sit on the title's first line.
const RADIO_SIZE: f32 = 13.0;
const RADIO_DOT: f32 = 7.0;
const RADIO_TOP: f32 = 3.0;
const CMD_PADDING: [f32; 2] = [10.0, 12.0];
const CMD_GAP: f32 = 10.0;
/// `.ui-cmd + .ui-cmd` adds 1px to the field's 5px gap.
const CMD_STACK_GAP: f32 = 1.0;
const CODE_SIZE: f32 = 12.0;
const EMPTY_PADDING: f32 = 22.0;
const EMPTY_GAP: f32 = 4.0;
const EMPTY_NOTE_CHARS: f32 = 62.0;
const FIELDSET_TOP: f32 = 16.0;
const LEGEND_SIZE: f32 = 11.0;
const DETAILS_TOP: f32 = 8.0;
const BUCKET_LIST_MAX: f32 = 200.0;
const CHECK_ROW_HEIGHT: f32 = 33.0;
const CHECK_PADDING: [f32; 2] = [7.0, 4.0];
const CHECK_GAP: f32 = 8.0;
const CHECK_SIZE: f32 = 13.0;

/// What holds a worker: the machine itself, a container runtime, or a VM.
struct WorkerType {
    id: &'static str,
    label: &'static str,
    guest_host: Option<&'static str>,
    linux_only: bool,
    local_only: bool,
    install_macos: Option<&'static str>,
    install_linux: Option<&'static str>,
}

const WORKER_TYPES: [WorkerType; 5] = [
    WorkerType {
        id: MACHINE,
        label: "Directly on the machine",
        guest_host: None,
        linux_only: false,
        local_only: false,
        install_macos: None,
        install_linux: None,
    },
    WorkerType {
        id: "docker",
        label: "Docker container",
        guest_host: Some("host.docker.internal"),
        linux_only: false,
        local_only: false,
        install_macos: Some("brew install --cask docker && open -a Docker"),
        install_linux: Some("sudo apt install docker.io"),
    },
    WorkerType {
        id: "podman",
        label: "Podman container",
        guest_host: Some("host.containers.internal"),
        linux_only: false,
        local_only: false,
        install_macos: Some("brew install podman && podman machine init && podman machine start"),
        install_linux: Some("sudo apt install podman"),
    },
    WorkerType {
        id: "incus",
        label: "Incus container",
        guest_host: None,
        linux_only: true,
        local_only: false,
        install_macos: None,
        install_linux: Some("sudo apt install incus"),
    },
    WorkerType {
        id: "lima",
        label: "Lima VM",
        guest_host: Some("host.lima.internal"),
        linux_only: false,
        local_only: true,
        install_macos: Some("brew install lima"),
        install_linux: Some("sudo apt install lima"),
    },
];

fn worker_type(id: &str) -> &'static WorkerType {
    WORKER_TYPES
        .iter()
        .find(|kind| kind.id == id)
        .unwrap_or(&WORKER_TYPES[0])
}

fn runs_on(id: &str, platform: &str) -> bool {
    !worker_type(id).linux_only || platform == LINUX
}

fn offered_at(id: &str, local: bool) -> bool {
    !worker_type(id).local_only || local
}

/// A type its platform cannot run, or its location does not offer, falls
/// back to the machine itself so the command is one that machine can run.
fn resolve_type(id: &str, platform: &str, local: bool) -> &'static str {
    if runs_on(id, platform) && offered_at(id, local) {
        worker_type(id).id
    } else {
        MACHINE
    }
}

/// What a machine needs before the command works: pm, then the runtime.
fn install_steps(id: &str, platform: &str, pm_install: &str) -> Vec<String> {
    let kind = worker_type(id);
    let runtime = if platform == MACOS {
        kind.install_macos
    } else {
        kind.install_linux
    };
    (!pm_install.is_empty())
        .then(|| pm_install.to_owned())
        .into_iter()
        .chain(runtime.map(str::to_owned))
        .collect()
}

fn platform_label(platform: &str) -> &'static str {
    if platform == MACOS {
        "macOS"
    } else {
        "Linux"
    }
}

#[derive(Default)]
pub struct Draft {
    pub version: u64,
    pub target: Option<u64>,
    pub buckets: BTreeSet<u64>,
    pub result: Option<serde_json::Value>,
    pub error: String,
    pub busy: bool,
    pub minted_name: String,
    /// Whether a dismissal was refused because a command is on screen.
    pub refused: bool,
    pub buckets_open: bool,
    pub copied: Option<(String, i64)>,
    choice: Option<Choice>,
    pending: Option<Choice>,
}
impl Draft {
    pub fn finish(&mut self, value: serde_json::Value) {
        self.busy = false;
        self.result = Some(value);
        self.choice = self.pending.take();
    }
    pub fn fail(&mut self, error: String) {
        self.busy = false;
        self.error = error;
        self.result = None;
        self.choice = None;
        self.pending = None;
    }
}
struct Choice {
    name: String,
    runtime: String,
    platform: String,
    address: String,
    accept: bool,
}
#[derive(Debug, Clone)]
pub enum Edit {
    Open(Option<u64>),
    Bucket(u64, bool),
    ToggleBuckets,
    Copy(String, String),
    Submit,
    Done,
}
fn field<'a>(app: &'a App, key: &str, default: &'a str) -> &'a str {
    app.ui
        .fields
        .get(&format!("enroll:{key}"))
        .map(String::as_str)
        .unwrap_or(default)
}
fn set(key: &str, value: &str) -> Message {
    Message::Ui(Action::Field(format!("enroll:{key}"), value.to_owned()))
}
pub fn normalize_fields(app: &mut App) {
    if field(app, "location", LOCAL) == LOCAL {
        app.ui.fields.insert("enroll:direction".into(), DIAL.into());
    }
}
fn runtime_seed(value: &str) -> &str {
    if SANDBOX_RUNTIMES.contains(&value) {
        value
    } else {
        MACHINE
    }
}
fn platform_seed(value: &str) -> &str {
    if value == MACOS {
        MACOS
    } else {
        LINUX
    }
}
fn shell(value: &str) -> String {
    if !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        value.into()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}
fn endpoint(value: &str) -> Option<String> {
    let value = value.trim();
    let (host, port) = value.rsplit_once(':')?;
    if host.is_empty()
        || value.contains('/')
        || value.chars().any(char::is_whitespace)
        || port.parse::<u16>().ok()? == 0
    {
        return None;
    }
    Some(value.into())
}
/// The address to put in the command, corrected to `wss`, or `None` when
/// `input` is not an absolute URL.
fn normalize_controller_url(input: &str) -> Option<String> {
    let mut url = url::Url::parse(input.trim().trim_end_matches('/')).ok()?;
    if !CONTROLLER_SCHEMES.contains(&url.scheme()) {
        return None;
    }
    url.set_scheme("wss").ok()?;
    Some(url.origin().ascii_serialization())
}
/// Where a worker dials this controller: the worker plane's port on `base`,
/// over `wss`, under a guest's name for the controller's machine if it has one.
fn controller_origin(base: &str, port: Option<u16>, guest: Option<&str>) -> String {
    let Ok(mut url) = url::Url::parse(base) else {
        return base.to_owned();
    };
    if let Some(guest) = guest {
        let _ = url.set_host(Some(guest));
    }
    let _ = url.set_scheme("wss");
    let _ = url.set_port(port);
    url.origin().ascii_serialization()
}
/// The host of a controller URL when it resolves only on the controller's machine.
fn loopback_host(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let host = url.host_str()?;
    LOOPBACK_HOSTS.contains(&host).then(|| host.to_owned())
}
/// `Date.prototype.toLocaleString()` in the en-US form the dashboard shows.
fn locale_string<Tz: chrono::TimeZone>(ms: i64, zone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|at| {
            at.with_timezone(zone)
                .format("%-m/%-d/%Y, %-I:%M:%S %p")
                .to_string()
        })
        .unwrap_or_default()
}
fn command(name: &str, holder: &str, address: &str, token: &str, accept: bool) -> String {
    let mut prefix = String::new();
    if SANDBOX_RUNTIMES.contains(&holder) {
        prefix.push_str(&format!(" --sandbox --runtime {holder}"));
    }
    let name = name.trim();
    if !name.is_empty() {
        prefix.push_str(&format!(" --name {}", shell(name)));
    }
    format!(
        "pm worker{prefix} --{} {address} --token {token}",
        if accept { "listen" } else { "controller" },
    )
}
fn regeneration_target<'a>(
    draft: &Draft,
    name: &str,
    workers: impl Iterator<Item = &'a pm_protocol::domain::Worker>,
) -> Option<u64> {
    draft.target.or_else(|| {
        if draft.result.is_none() || draft.minted_name != name {
            return None;
        }
        workers
            .filter(|worker| {
                worker.id != 0 && worker.name == name && worker.last_seen_at_unix_ms.is_none()
            })
            .map(|worker| worker.id)
            .next()
    })
}
impl App {
    pub fn enrollment_edit(&mut self, edit: Edit) {
        match edit {
            Edit::Open(target) => {
                if target == Some(0)
                    || target.is_some_and(|id| !self.data.workers.contains_key(&id))
                {
                    return;
                }
                self.ui.fields.retain(|key, _| !key.starts_with("enroll:"));
                self.ui.next_request += 1;
                self.ui.enrollment = Draft {
                    version: self.ui.next_request,
                    target,
                    ..Default::default()
                };
                let controller_platform = self.controller_platform().to_owned();
                if let Some(worker) = target.and_then(|id| self.data.workers.get(&id)) {
                    let platform = if worker.platform.is_empty() {
                        controller_platform
                    } else {
                        worker.platform.clone()
                    };
                    for (key, value) in [
                        ("name", worker.name.clone()),
                        (
                            "direction",
                            if worker.connect_mode == pm_protocol::domain::ConnectMode::Accept {
                                ACCEPT.into()
                            } else {
                                DIAL.into()
                            },
                        ),
                        ("endpoint", worker.endpoint.clone()),
                        ("runtime", runtime_seed(&worker.runtime).into()),
                        ("location", REMOTE.into()),
                        ("platform", platform_seed(&platform).into()),
                    ] {
                        self.ui.fields.insert(format!("enroll:{key}"), value);
                    }
                }
                self.ui.overlay = Some(Overlay::WorkerEnroll);
            }
            Edit::Bucket(id, selected) => {
                if selected {
                    self.ui.enrollment.buckets.insert(id);
                } else {
                    self.ui.enrollment.buckets.remove(&id);
                }
            }
            Edit::ToggleBuckets => {
                self.ui.enrollment.buckets_open = !self.ui.enrollment.buckets_open;
            }
            Edit::Copy(key, _) => {
                self.ui.enrollment.copied = Some((key, super::state::now()));
            }
            Edit::Done => {
                self.ui.enrollment.result = None;
                let _ = self.ui_update(Action::CloseOverlay);
            }
            Edit::Submit => {
                if self.ui.enrollment.busy
                    || !matches!(self.ui.overlay, Some(Overlay::WorkerEnroll))
                {
                    return;
                }
                self.ui.enrollment.error.clear();
                let name = field(self, "name", "").trim().to_string();
                if name.is_empty() {
                    self.ui.enrollment.error =
                        "a Worker needs a name: it names the Worker on its own machine".into();
                    return;
                }
                let accept = field(self, "location", LOCAL) == REMOTE
                    && field(self, "direction", DIAL) == ACCEPT;
                let address = endpoint(field(self, "endpoint", ""));
                if accept && address.is_none() {
                    self.ui.enrollment.error = if self.ui.enrollment.target.is_some() {
                        "a Worker the controller dials needs a host:port to dial"
                    } else {
                        "a Worker the controller dials needs an address to dial, as host:port"
                    }
                    .into();
                    return;
                }
                let target =
                    regeneration_target(&self.ui.enrollment, &name, self.data.workers.values());
                let mut body = if target.is_some() {
                    serde_json::json!({})
                } else {
                    serde_json::json!({"label":name})
                };
                if accept || target.is_some() {
                    body["connect_mode"] = serde_json::json!(if accept { ACCEPT } else { DIAL });
                    body["endpoint"] = serde_json::json!(if accept {
                        address.unwrap_or_default()
                    } else {
                        String::new()
                    });
                }
                if !self.ui.enrollment.buckets.is_empty() && target.is_none() {
                    body["bucket_ids"] = serde_json::json!(self.ui.enrollment.buckets);
                }
                let path = target
                    .map(|id| format!("api/workers/{id}/reenroll"))
                    .unwrap_or_else(|| "api/workers/enroll".into());
                let choice = match self.capture_enrollment_choice() {
                    Ok(choice) => choice,
                    Err(error) => {
                        self.ui.enrollment.error = error;
                        return;
                    }
                };
                self.ui.enrollment.minted_name = name;
                self.ui.enrollment.pending = Some(choice);
                self.ui.enrollment.busy = true;
                self.api(
                    Request::Enrollment(self.ui.enrollment.version),
                    "POST",
                    &path,
                    Some(body),
                );
            }
        }
    }
    fn enrollment_command(&self) -> Result<String, String> {
        let token = self
            .ui
            .enrollment
            .result
            .as_ref()
            .and_then(|value| value.get("token"))
            .and_then(serde_json::Value::as_str)
            .ok_or("Controller returned no enrollment token")?;
        let choice = self
            .ui
            .enrollment
            .choice
            .as_ref()
            .ok_or("Generate an enrollment command first")?;
        Ok(command(
            &choice.name,
            &choice.runtime,
            &choice.address,
            token,
            choice.accept,
        ))
    }
    fn controller_platform(&self) -> &str {
        platform_seed(
            self.data
                .build
                .get("platform")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default(),
        )
    }
    fn enrollment_platform(&self) -> &str {
        platform_seed(field(self, "platform", self.controller_platform()))
    }
    /// The public URL the daemon was configured with, or the address this client reached it at.
    fn controller_base(&self) -> String {
        self.data
            .build
            .get("publicUrl")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .and_then(|value| url::Url::parse(value).ok())
            .map(|url| url.origin().ascii_serialization())
            .unwrap_or_else(|| self.address.clone())
    }
    fn host_plane_port(&self) -> Option<u16> {
        self.data
            .build
            .get("hostPlanePort")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u16::try_from(value).ok())
    }
    fn own_controller_address(&self) -> String {
        controller_origin(&self.controller_base(), self.host_plane_port(), None)
    }
    fn capture_enrollment_choice(&self) -> Result<Choice, String> {
        let local = field(self, "location", LOCAL) == LOCAL;
        let accept = !local && field(self, "direction", DIAL) == ACCEPT;
        let platform = self.enrollment_platform();
        let holder = resolve_type(field(self, "runtime", MACHINE), platform, local);
        let address = if accept {
            endpoint(field(self, "endpoint", "")).ok_or("Invalid Worker address")?
        } else if local {
            controller_origin(
                &self.controller_base(),
                self.host_plane_port(),
                worker_type(holder).guest_host,
            )
        } else {
            normalize_controller_url(field(self, "controller", ""))
                .unwrap_or_else(|| self.own_controller_address())
        };
        Ok(Choice {
            name: field(self, "name", "").trim().into(),
            runtime: holder.into(),
            platform: platform.into(),
            address,
            accept,
        })
    }
}

fn label<'a>(d: Design, text: impl Into<String>) -> Element<'a, Message> {
    txt(d, text.into(), LABEL_SIZE)
        .line_height(iced::widget::text::LineHeight::Relative(LINE))
        .color(d.color("text"))
        .into()
}
fn hint_tone<'a>(d: Design, text: impl Into<String>, tone: &str) -> Element<'a, Message> {
    container(
        txt(d, text.into(), HINT_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(LINE))
            .color(d.color(tone)),
    )
    .max_width(d.ch(HINT_SIZE) * HINT_CHARS)
    .into()
}
/// `.ui-hint`.
fn hint<'a>(d: Design, text: impl Into<String>) -> Element<'a, Message> {
    hint_tone(d, text, "muted")
}
/// `.ui-hint.set-hint-warn`.
fn warn<'a>(d: Design, text: impl Into<String>) -> Element<'a, Message> {
    hint_tone(d, text, "amber")
}
/// `.ui-field`: its parts 5px apart.
fn ui_field<'a>(parts: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    Column::with_children(parts).spacing(FIELD_GAP).into()
}
fn rule<'a>(d: Design) -> Element<'a, Message> {
    container(space::horizontal())
        .width(Fill)
        .height(1)
        .style(move |_| d.surface("line-soft"))
        .into()
}
fn above<'a>(element: Element<'a, Message>, gap: f32) -> Element<'a, Message> {
    container(element)
        .width(Fill)
        .padding(iced::Padding {
            top: gap,
            ..Default::default()
        })
        .into()
}
fn base_size(d: Design) -> f32 {
    d.px("base-font-size")
}

/// `.ui-seg`: pressed buttons inside a 2px-padded track.
fn seg<'a>(d: Design, items: Vec<(&'static str, Message, bool)>) -> Element<'a, Message> {
    let mut buttons = row![].spacing(SEG_GAP);
    for (text, message, pressed) in items {
        buttons = buttons.push(
            button(
                container(txt(d, text, SEG_TEXT_SIZE).wrapping(iced::widget::text::Wrapping::None))
                    .center_y(Fill),
            )
            .height(SEG_BUTTON_HEIGHT)
            .padding([0.0, SEG_BUTTON_SIDE])
            .style(move |_, status| {
                let hot = matches!(
                    status,
                    iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
                );
                iced::widget::button::Style {
                    background: pressed.then(|| d.color("panel-2").into()),
                    text_color: d.color(if pressed || hot { "bright" } else { "muted" }),
                    border: Border {
                        color: if pressed {
                            d.color("line-strong")
                        } else {
                            Color::TRANSPARENT
                        },
                        width: 1.0,
                        radius: d.px("radius-btn").into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(message),
        );
    }
    container(buttons)
        .padding(SEG_PADDING + 1.0)
        .style(move |_| container::Style {
            background: Some(d.color("panel-3").into()),
            border: Border {
                color: d.color("line"),
                width: 1.0,
                radius: d.px("radius-seg").into(),
            },
            ..Default::default()
        })
        .into()
}

/// Chromium's radio in the dashboard's `accent-color: var(--blue)`.
fn radio<'a>(d: Design, checked: bool) -> Element<'a, Message> {
    let (ring, fill) = match (checked, d.dark) {
        (true, false) => (d.color("blue"), Color::WHITE),
        (true, true) => (d.color("blue"), Color::from_rgb8(0x3b, 0x3b, 0x3b)),
        (false, false) => (Color::from_rgb8(0x76, 0x76, 0x76), Color::WHITE),
        (false, true) => (
            Color::from_rgb8(0x85, 0x85, 0x85),
            Color::from_rgb8(0x3b, 0x3b, 0x3b),
        ),
    };
    let dot: Element<'a, Message> = if checked {
        container(space::horizontal())
            .width(RADIO_DOT)
            .height(RADIO_DOT)
            .style(move |_| container::Style {
                background: Some(d.color("blue").into()),
                border: Border {
                    radius: (RADIO_DOT / 2.0).into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .into()
    } else {
        space::horizontal().width(0).into()
    };
    container(
        container(dot)
            .center(RADIO_SIZE)
            .style(move |_| container::Style {
                background: Some(fill.into()),
                border: Border {
                    color: ring,
                    width: 1.0,
                    radius: (RADIO_SIZE / 2.0).into(),
                },
                ..Default::default()
            }),
    )
    .padding(iced::Padding {
        top: RADIO_TOP,
        ..Default::default()
    })
    .into()
}

/// `DirectionChoice`: a `.ui-choice` radio card per side that can connect.
fn direction_choice<'a>(d: Design, selected: &str) -> Element<'a, Message> {
    let mut cards = Column::new().spacing(CHOICE_GAP);
    for (value, title, detail) in DIRECTIONS {
        let checked = selected == value;
        let text = column![
            txt(d, title, base_size(d))
                .font(d.weight(iced::font::Weight::Semibold))
                .color(d.color("bright")),
            txt(d, detail, CHOICE_DETAIL_SIZE).color(d.color("muted")),
        ]
        .width(Fill);
        cards = cards.push(
            button(
                row![radio(d, checked), text]
                    .spacing(CHOICE_INNER_GAP)
                    .align_y(iced::alignment::Vertical::Top),
            )
            .width(Fill)
            .padding(design::inside_border(CHOICE_PADDING, 1.0))
            .style(move |_, status| {
                let hot = matches!(
                    status,
                    iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
                );
                let (line, fill) = if checked {
                    ("blue", "selected-tint")
                } else if hot {
                    ("line-strong", "panel-3")
                } else {
                    ("line", "panel-3")
                };
                iced::widget::button::Style {
                    background: Some(d.color(fill).into()),
                    text_color: d.color("text"),
                    border: Border {
                        color: d.color(line),
                        width: 1.0,
                        radius: d.px("radius-block").into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(set("direction", value)),
        );
    }
    cards.into()
}

fn text_input<'a>(
    app: &'a App,
    key: &'static str,
    default: &str,
    placeholder: &str,
    width: f32,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let value = field(app, key, default);
    kit::sized(
        kit::input(d, placeholder, value, false, move |value| {
            Message::Ui(Action::Field(format!("enroll:{key}"), value))
        }),
        width,
    )
}

/// `WorkerTypeChoice`: a `.ui-select.ui-w-sm` of what can hold the worker there.
fn worker_type_select<'a>(
    d: Design,
    selected: &str,
    platform: &str,
    local: bool,
) -> Element<'a, Message> {
    let choices: Vec<super::spawn::Choice> = WORKER_TYPE_ORDER
        .into_iter()
        .filter(|id| offered_at(id, local))
        .map(|id| super::spawn::Choice {
            id: id.into(),
            label: if runs_on(id, platform) {
                worker_type(id).label.into()
            } else {
                format!(
                    "{} (not on {})",
                    worker_type(id).label,
                    platform_label(platform)
                )
            },
        })
        .collect();
    let current = choices.iter().find(|choice| choice.id == selected).cloned();
    container(kit::native_select(
        super::select::pick_list(choices, current, |choice| set("runtime", &choice.id))
            .width(Fill)
            .font(d.font())
            .text_size(base_size(d))
            .text_line_height(iced::widget::text::LineHeight::Relative(LINE))
            .padding(design::inside_border(d.control_padding(), 1.0))
            .style(|theme, status| {
                let mut style = design::select(theme, status);
                style.text_color = Design::of(theme).color("bright");
                style
            })
            .menu_style(design::menu),
        d,
    ))
    .width(kit::FIELD_SMALL)
    .into()
}

/// The fields a worker that dials the controller is asked.
fn dial_out_fields<'a>(app: &'a App, subject: &str, local: bool) -> Vec<Element<'a, Message>> {
    let d = app.ui.design;
    let platform = app.enrollment_platform();
    let kind = worker_type(resolve_type(
        field(app, "runtime", MACHINE),
        platform,
        local,
    ));
    let mut fields = vec![
        ui_field(vec![
            label(d, "Worker's operating system"),
            row![seg(
                d,
                PLATFORM_ORDER
                    .into_iter()
                    .map(|id| (platform_label(id), set("platform", id), platform == id))
                    .collect(),
            )]
            .into(),
            hint(
                d,
                "It decides what can run there and what to install first, not the command, which is the same on both.",
            ),
        ]),
    ];
    let mut holder = vec![
        label(d, "Where it runs"),
        worker_type_select(d, kind.id, platform, local),
        hint(d, format!("What holds {subject} on its machine.")),
    ];
    if SANDBOX_RUNTIMES.contains(&kind.id) {
        holder.push(hint(
            d,
            format!(
                "The command launches a {} container and runs the worker inside it.",
                kind.id
            ),
        ));
    }
    if let Some(guest) = kind.guest_host.filter(|_| local) {
        holder.push(hint(
            d,
            format!("Connects to this controller through {guest}."),
        ));
    }
    fields.push(ui_field(holder));
    if !local {
        let own = app.own_controller_address();
        let url = field(app, "controller", &own).to_owned();
        let dialed = normalize_controller_url(&url);
        let mut parts = vec![
            label(d, "Controller URL"),
            text_input(app, "controller", &own, &own, kit::FIELD_MEDIUM),
            hint(
                d,
                "How that machine reaches this controller's worker plane, which is a separate listener from this web UI. Edit it if the machine uses a different address, such as a tailnet or LAN IP.",
            ),
        ];
        if dialed.is_none() {
            parts.push(warn(
                d,
                format!("Not a full URL with a scheme, so the command uses {own} instead."),
            ));
        }
        if let Some(host) = loopback_host(dialed.as_deref().unwrap_or(&own)) {
            parts.push(warn(
                d,
                format!(
                    "{host} reaches the controller only from its own machine, so a remote worker needs an address it can route to."
                ),
            ));
        }
        fields.push(ui_field(parts));
    }
    fields
}

/// `.catalog-fieldset.set-worker-buckets`: optional bucket access for a new worker.
fn bucket_access(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let draft = &app.ui.enrollment;
    let locked = draft.busy || draft.result.is_some();
    let mut fieldset = column![
        txt(d, "Bucket Access", LEGEND_SIZE).color(d.color("slate")),
        above(
            hint(
                d,
                "Selecting a bucket lets all projects within it use this worker. For finer control, leave this empty and add the worker to specific buckets or projects afterward.",
            ),
            FIELD_GAP,
        ),
    ];
    if app.buckets.is_empty() {
        return fieldset
            .push(hint(
                d,
                "No buckets yet. You can configure access after creating one.",
            ))
            .into();
    }
    let summary = if draft.buckets.is_empty() {
        "Select buckets (optional)".to_owned()
    } else {
        format!("{} selected", draft.buckets.len())
    };
    let disclosure = button(
        row![
            kit::native_glyph(
                d,
                if draft.buckets_open {
                    kit::NativeGlyph::DisclosureOpen
                } else {
                    kit::NativeGlyph::DisclosureClosed
                }
            ),
            txt(d, summary, base_size(d)),
        ]
        .spacing(kit::DISCLOSURE_GAP)
        .align_y(iced::Center),
    )
    .padding(0)
    .style(move |_, _| iced::widget::button::Style {
        text_color: d.color("text"),
        ..Default::default()
    })
    .on_press(Message::Ui(Action::Enrollment(Edit::ToggleBuckets)));
    fieldset = fieldset.push(above(disclosure.into(), DETAILS_TOP));
    if draft.buckets_open {
        let mut rows = Column::new();
        for bucket in app.buckets.values() {
            let id = bucket.id;
            let mut check = super::controls::checkbox(draft.buckets.contains(&id)).size(CHECK_SIZE);
            if !locked {
                check = check
                    .on_toggle(move |on| Message::Ui(Action::Enrollment(Edit::Bucket(id, on))));
            }
            rows = rows.push(rule(d)).push(
                container(
                    row![
                        check,
                        txt(d, bucket.name.clone(), base_size(d)).color(d.color("text"))
                    ]
                    .spacing(CHECK_GAP)
                    .align_y(iced::Center),
                )
                .height(CHECK_ROW_HEIGHT)
                .width(Fill)
                .align_y(iced::Center)
                .padding(CHECK_PADDING),
            );
        }
        let style = kit::list_style(d);
        let list = container(
            iced::widget::scrollable(rows)
                .height(Length::Shrink)
                .direction(iced::widget::scrollable::Direction::Vertical(
                    iced::widget::scrollable::Scrollbar::new()
                        .width(0)
                        .scroller_width(0),
                )),
        )
        .padding(style.border.width)
        .max_height(BUCKET_LIST_MAX)
        .width(Fill)
        .clip(true)
        .style(move |_| style);
        fieldset = fieldset.push(above(list.into(), DETAILS_TOP));
    }
    fieldset.into()
}

/// `CommandLine`: a `.ui-cmd` box with its Copy button.
fn command_line<'a>(app: &App, key: &str, text: String) -> Element<'a, Message> {
    let d = app.ui.design;
    let copied = app
        .ui
        .enrollment
        .copied
        .as_ref()
        .is_some_and(|(copied, at)| copied == key && app.ui.now < at + COPIED_RESET_MS);
    let code = iced::widget::rich_text([
        iced::widget::text::Span::<'static, ()>::new("$ ").color(d.color("dim")),
        iced::widget::text::Span::new(text.clone()).color(d.color("bright")),
    ])
    .size(CODE_SIZE)
    .font(design::MONO)
    .line_height(iced::widget::text::LineHeight::Relative(LINE))
    .wrapping(iced::widget::text::Wrapping::Glyph)
    .width(Fill);
    container(
        row![
            code,
            super::shell::btn(
                d,
                if copied { "Copied" } else { "Copy" },
                Some(Message::Ui(Action::Enrollment(Edit::Copy(
                    key.to_owned(),
                    text
                )))),
                false,
            )
        ]
        .spacing(CMD_GAP)
        .align_y(iced::alignment::Vertical::Top),
    )
    .padding(design::inside_border(CMD_PADDING, 1.0))
    .width(Fill)
    .style(move |_| container::Style {
        background: Some(d.color("panel-3").into()),
        border: Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-block").into(),
        },
        ..Default::default()
    })
    .into()
}

/// `InstallFirst`: what that machine needs before the command works.
fn install_first<'a>(app: &App, steps: Vec<String>) -> Option<Element<'a, Message>> {
    if steps.is_empty() {
        return None;
    }
    let d = app.ui.design;
    let many = steps.len() > 1;
    let mut parts = vec![label(
        d,
        if many {
            "Nothing installed on that machine yet?"
        } else {
            "No pm on that machine yet?"
        },
    )];
    let mut commands = Column::new().spacing(CMD_STACK_GAP);
    for (index, step) in steps.into_iter().enumerate() {
        commands = commands.push(command_line(app, &format!("install-{index}"), step));
    }
    parts.push(commands.into());
    parts.push(hint(
        d,
        format!(
            "Run {} first. The token above stays valid until it expires.",
            if many { "these" } else { "it" }
        ),
    ));
    Some(ui_field(parts))
}

/// `.ui-empty.set-cmd-placeholder`: where the command appears once generated.
fn placeholder<'a>(d: Design, note: String, fill: bool) -> Element<'a, Message> {
    let size = base_size(d);
    let body = column![
        txt(d, "The command appears here", size)
            .font(d.weight(iced::font::Weight::Semibold))
            .color(d.color("bright")),
        container(txt(d, note, size).color(d.color("muted")))
            .max_width(d.ch(size) * EMPTY_NOTE_CHARS),
    ]
    .spacing(EMPTY_GAP);
    let radius = if d.value("radius-card").is_empty() {
        6.0
    } else {
        d.px("radius-card")
    };
    let mut boxed = container(body).padding(EMPTY_PADDING).width(Fill);
    if fill {
        boxed = boxed.height(Fill).align_y(iced::Center);
    }
    super::dashed::dashed(boxed, d.color("line-strong"), 1.0)
        .radius(radius)
        .into()
}

/// The right column: the minted command, or where it will appear.
fn result_column<'a>(app: &'a App, fill: bool) -> Element<'a, Message> {
    let d = app.ui.design;
    let draft = &app.ui.enrollment;
    let target = draft
        .target
        .and_then(|id| app.data.workers.get(&id))
        .map(|worker| (worker.name.as_str(), worker.endpoint.as_str()));
    let (Some(result), Some(choice)) = (draft.result.as_ref(), draft.choice.as_ref()) else {
        let note = match target {
            Some((name, _)) => format!(
                "It carries a one-time token and rotates {name}'s credential, so it is generated when you ask for it and shown once."
            ),
            None => "It carries a one-time token, so it is generated when you ask for it and shown once.".into(),
        };
        return placeholder(d, note, fill);
    };
    let expires = result
        .get("expiresAtUnixMs")
        .and_then(serde_json::Value::as_i64)
        .map(|ms| locale_string(ms, &chrono::Local))
        .unwrap_or_default();
    let mut parts = vec![label(
        d,
        match target {
            Some((name, _)) => format!("Run this on {name} to finish re-enrolling"),
            None => "Run this on the worker".into(),
        },
    )];
    match app.enrollment_command() {
        Ok(text) => parts.push(command_line(app, "enroll", text)),
        Err(error) => parts.push(hint_tone(d, error, "red")),
    }
    match target {
        Some((name, current)) => {
            parts.push(hint(
                d,
                format!(
                    "Shown once. This rotates {name}'s credential and pinned key in place, which is how an existing Worker moves onto mutual TLS. The Worker keeps its id, so its bucket allowlists, project overrides, per-Worker paths, and session history all survive, unlike removing and re-adding it. The token expires {expires}."
                ),
            ));
            if choice.accept && choice.address != current {
                parts.push(hint(
                    d,
                    format!(
                        "This Worker still reads as {} until it completes the command above, because that is where the controller can reach it today. Abandoning a re-enrollment therefore leaves a working Worker working.",
                        if current.is_empty() { "not dialed" } else { current }
                    ),
                ));
            }
        }
        None => parts.push(hint(
            d,
            format!("Shown once. Works for a single enrollment and expires {expires}."),
        )),
    }
    let pm_install = app
        .data
        .build
        .get("installCommand")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let steps = install_steps(
        if choice.accept {
            MACHINE
        } else {
            &choice.runtime
        },
        &choice.platform,
        pm_install,
    );
    let mut stack = column![ui_field(parts)];
    if let Some(install) = install_first(app, steps) {
        stack = stack.push(above(install, FIELD_SPACING));
    }
    stack.into()
}

/// The left column: where the worker is, how it connects, and its name.
fn question_column(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let draft = &app.ui.enrollment;
    let reenrolling = draft.target.and_then(|id| app.data.workers.get(&id));
    let local = field(app, "location", LOCAL) == LOCAL;
    let direction = field(app, "direction", DIAL);
    let accept = !local && direction == ACCEPT;
    let mut fields: Vec<Element<'_, Message>> = vec![ui_field(vec![
        label(d, "Location"),
        row![seg(
            d,
            LOCATION_ORDER
                .into_iter()
                .map(|id| {
                    (
                        if id == LOCAL { "Local" } else { "Remote" },
                        set("location", id),
                        (id == LOCAL) == local,
                    )
                })
                .collect(),
        )]
        .into(),
        hint(
            d,
            if local {
                "On the same machine as the controller. A container or VM there reaches the controller through its runtime's name for that machine."
            } else {
                "On another machine. The command dials the controller's own address, whatever holds the worker, unless the controller dials it."
            },
        ),
    ])];
    if !local {
        fields.push(ui_field(vec![
            label(d, "Which side opens the connection?"),
            direction_choice(d, direction),
        ]));
    }
    let subject = reenrolling.map_or("the worker", |worker| worker.name.as_str());
    match (accept, reenrolling) {
        (true, Some(worker)) => fields.push(ui_field(vec![
            label(d, "Address the controller dials"),
            text_input(app, "endpoint", "", "dmz-box.internal:7678", kit::FIELD_MEDIUM),
            hint(
                d,
                format!(
                    "The host:port this controller reaches {} at. Edit it to move the Worker to a new address.",
                    worker.name
                ),
            ),
        ])),
        (true, None) => {
            let typed = field(app, "endpoint", "");
            let mut parts = vec![
                label(d, "Worker address"),
                text_input(app, "endpoint", "", "10.0.0.5:7677", kit::FIELD_MEDIUM),
                hint(
                    d,
                    "The host:port the controller dials to reach this worker, and the address the worker listens on.",
                ),
            ];
            if !typed.trim().is_empty() && endpoint(typed).is_none() {
                parts.push(warn(d, "Not a host:port address."));
            }
            fields.push(ui_field(parts));
        }
        (false, _) => fields.extend(dial_out_fields(app, subject, local)),
    }
    if reenrolling.is_none() {
        fields.push(ui_field(vec![
            label(d, "Name"),
            text_input(app, "name", "", "build-box", kit::FIELD_SMALL),
            hint(
                d,
                "Its name on its own machine, and the name of its container.",
            ),
        ]));
    }
    let mut column = Column::new().width(Fill);
    if !draft.error.is_empty() {
        column = column.push(
            container(
                txt(d, draft.error.clone(), base_size(d))
                    .line_height(iced::widget::text::LineHeight::Relative(LINE))
                    .color(d.color("red")),
            )
            .padding(iced::Padding {
                bottom: ERROR_MARGIN,
                ..Default::default()
            }),
        );
    }
    for (index, field) in fields.into_iter().enumerate() {
        column = column.push(if index == 0 {
            field
        } else {
            above(field, FIELD_SPACING)
        });
    }
    if reenrolling.is_none() {
        column = column.push(above(bucket_access(app), FIELDSET_TOP));
    }
    column.into()
}

/// The `SettingsDialog` holding the add or re-enroll form, near the top of the window.
pub fn dialog(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let draft = &app.ui.enrollment;
    let viewport = app.ui.viewport;
    let reenrolling = draft.target.and_then(|id| app.data.workers.get(&id));
    let (title, subtitle) = match reenrolling {
        Some(worker) => (
            format!("Re-enroll {}", worker.name),
            format!(
                "The machine that redeems this command becomes {}, keeping its project paths and history.",
                worker.name
            ),
        ),
        None => (
            "Add a worker".to_owned(),
            "Answer a few questions, then run one command on that machine.".to_owned(),
        ),
    };
    let title = txt(d, title, TITLE_SIZE)
        .font(d.weight(iced::font::Weight::Semibold))
        .line_height(iced::widget::text::LineHeight::Relative(LINE))
        .color(d.color("bright"));
    let head: Element<'_, Message> = if viewport.width <= HEADER_WRAP_BREAKPOINT {
        column![title, hint(d, subtitle)]
            .spacing(HEADER_WRAP_GAP)
            .into()
    } else {
        row![title, hint(d, subtitle)]
            .spacing(HEADER_GAP)
            .align_y(iced::Center)
            .into()
    };
    let header = container(head).padding(HEADER_PADDING).width(Fill);

    let one_column = viewport.width <= COLUMNS_BREAKPOINT;
    let columns: Element<'_, Message> = if one_column {
        column![question_column(app), result_column(app, false)]
            .spacing(COLUMN_GAP)
            .into()
    } else {
        row![
            container(question_column(app)).width(Fill),
            container(result_column(app, true)).width(Fill).height(Fill),
        ]
        .spacing(COLUMN_GAP)
        .height(Length::Shrink)
        .into()
    };
    let minted = draft.result.is_some();
    let regenerates = match reenrolling {
        Some(_) => minted,
        None => regeneration_target(
            draft,
            field(app, "name", "").trim(),
            app.data.workers.values(),
        )
        .is_some(),
    };
    let mut footer = row![
        super::shell::btn_lg(
            d,
            if regenerates {
                "Generate new command"
            } else {
                "Generate command"
            },
            (!draft.busy).then_some(Message::Ui(Action::Enrollment(Edit::Submit))),
            true,
        ),
        super::shell::btn_quiet_lg(
            d,
            if minted { "Done" } else { "Cancel" },
            Some(Message::Ui(Action::Enrollment(Edit::Done))),
        ),
        space::horizontal(),
    ]
    .spacing(FOOTER_GAP)
    .align_y(iced::Center);
    if draft.refused && minted {
        footer = footer.push(warn(
            d,
            "This command is shown only once. Copy it, then choose Done.",
        ));
    } else if let (None, Some(choice)) = (reenrolling, draft.choice.as_ref().filter(|_| minted)) {
        footer = footer.push(hint(
            d,
            format!(
                "{} appears in the list as Pending until the command runs.",
                choice.name
            ),
        ));
    }
    let radius = if d.value("radius-card").is_empty() {
        6.0
    } else {
        d.px("radius-card")
    };
    let footer = container(footer)
        .padding(FOOTER_PADDING)
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(d.color_or("card-foot-bg", "panel-3").into()),
            border: Border {
                radius: iced::border::Radius::default()
                    .bottom_left(radius - 1.0)
                    .bottom_right(radius - 1.0),
                ..Default::default()
            },
            ..Default::default()
        });

    let top = super::modal::top_inset(viewport.height);
    let width = DIALOG_WIDTH.min(viewport.width - 2.0 * BACKDROP_EDGE);
    let max_height = (viewport.height - top - BACKDROP_EDGE).max(0.0);
    let header_height = HEADER_PADDING[0] * 2.0 + TITLE_SIZE * LINE;
    let footer_height = FOOTER_PADDING[0] * 2.0 + d.px("control-h");
    let chrome = header_height + footer_height + 2.0 * 2.0;
    let body = container(
        super::scroll_fade::fade(
            &app.ui.scroll_fade,
            "overlay-worker-enrollment",
            iced::widget::scrollable(container(columns).padding(BODY_PADDING).width(Fill)),
        )
        .height(Length::Shrink),
    )
    .max_height((max_height - chrome).max(0.0));
    let card = container(column![header, rule(d), body, rule(d), footer])
        .width(width)
        .max_height(max_height)
        .padding(1)
        .clip(true)
        .id(super::controls::MODAL_SCOPE)
        .style(move |_| container::Style {
            background: Some(d.color("panel").into()),
            border: Border {
                color: d.color("line"),
                width: 1.0,
                radius: d.px("radius-box").into(),
            },
            shadow: d.shadow("shadow-lg"),
            text_color: Some(d.color("text")),
            ..Default::default()
        });
    container(card)
        .width(Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .padding(iced::Padding {
            top,
            right: BACKDROP_EDGE,
            bottom: BACKDROP_EDGE,
            left: BACKDROP_EDGE,
        })
        .into()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn minted_command_keeps_the_submitted_connection_when_fields_change() {
        let (mut app, _) = App::boot();
        app.enrollment_edit(Edit::Open(None));
        app.ui.fields.insert("enroll:name".into(), "Fixture".into());
        app.ui
            .fields
            .insert("enroll:location".into(), REMOTE.into());
        app.ui
            .fields
            .insert("enroll:direction".into(), ACCEPT.into());
        app.ui
            .fields
            .insert("enroll:endpoint".into(), "127.0.0.1:7677".into());
        app.enrollment_edit(Edit::Submit);
        app.api_result(
            app.ui.next_request - 1,
            Ok(std::sync::Arc::new(
                serde_json::json!({"token":"fixture-only"}),
            )),
        );
        let original = app.enrollment_command().unwrap();
        app.ui
            .fields
            .insert("enroll:endpoint".into(), "127.0.0.1:8888".into());
        app.ui.fields.insert("enroll:name".into(), "Changed".into());
        assert_eq!(app.enrollment_command().unwrap(), original);
        assert!(original.contains("127.0.0.1:7677"));
        app.enrollment_edit(Edit::Submit);
        assert_eq!(app.enrollment_command().unwrap(), original);
        app.api_result(
            app.ui.next_request - 1,
            Ok(std::sync::Arc::new(
                serde_json::json!({"token":"replacement-fixture"}),
            )),
        );
        let next = app.enrollment_command().unwrap();
        assert!(next.contains("127.0.0.1:8888"));
        assert!(next.contains("Changed"));
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_shown_command_refuses_dismissal_until_done() {
        let (mut app, _) = App::boot();
        app.enrollment_edit(Edit::Open(None));
        app.ui.fields.insert("enroll:name".into(), "Fixture".into());
        app.address = "http://127.0.0.1:55983".into();
        app.enrollment_edit(Edit::Submit);
        app.api_result(
            app.ui.next_request - 1,
            Ok(std::sync::Arc::new(
                serde_json::json!({"token":"fixture-only"}),
            )),
        );
        let _ = app.ui_update(Action::CloseOverlay);
        assert!(matches!(app.ui.overlay, Some(Overlay::WorkerEnroll)));
        assert!(app.ui.enrollment.refused);
        assert!(app.ui.enrollment.result.is_some());
        app.enrollment_edit(Edit::Done);
        assert!(app.ui.overlay.is_none());
        assert!(app.ui.enrollment.result.is_none());
        assert!(!app.ui.fields.keys().any(|key| key.starts_with("enroll:")));
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_failed_request_clears_the_shown_command() {
        let (mut app, _) = App::boot();
        app.enrollment_edit(Edit::Open(None));
        app.ui
            .enrollment
            .finish(serde_json::json!({"token":"fixture-only"}));
        app.ui.enrollment.fail("worker enrollment failed".into());
        assert!(app.ui.enrollment.result.is_none());
        assert!(app.enrollment_command().is_err());
        assert!(!app.ui.enrollment.busy);
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_local_worker_dials_the_controller_through_its_guest_name() {
        let (mut app, _) = App::boot();
        app.address = "http://127.0.0.1:55983".into();
        app.data.build = serde_json::json!({"hostPlanePort": 7677, "platform": "macos"});
        app.enrollment_edit(Edit::Open(None));
        assert_eq!(app.enrollment_platform(), MACOS);
        app.ui.fields.insert("enroll:name".into(), "box".into());
        app.ui
            .fields
            .insert("enroll:runtime".into(), "docker".into());
        let choice = app.capture_enrollment_choice().unwrap();
        assert_eq!(choice.address, "wss://host.docker.internal:7677");
        app.ui
            .fields
            .insert("enroll:location".into(), REMOTE.into());
        app.ui
            .fields
            .insert("enroll:controller".into(), "box.example".into());
        let choice = app.capture_enrollment_choice().unwrap();
        assert_eq!(choice.address, "wss://127.0.0.1:7677");
        app.ui
            .fields
            .insert("enroll:controller".into(), "https://ctl.example/".into());
        let choice = app.capture_enrollment_choice().unwrap();
        assert_eq!(choice.address, "wss://ctl.example");
        app.ui.fields.insert("enroll:runtime".into(), "lima".into());
        assert_eq!(app.capture_enrollment_choice().unwrap().runtime, MACHINE);
    }
    #[test]
    fn worker_types_follow_platform_and_location_constraints() {
        for platform in [MACOS, LINUX] {
            for local in [false, true] {
                assert_eq!(resolve_type(MACHINE, platform, local), MACHINE);
                assert_eq!(resolve_type("docker", platform, local), "docker");
                assert_eq!(resolve_type("podman", platform, local), "podman");
                assert_eq!(
                    resolve_type("incus", platform, local),
                    if platform == LINUX { "incus" } else { MACHINE }
                );
                assert_eq!(
                    resolve_type("lima", platform, local),
                    if local { "lima" } else { MACHINE }
                );
            }
        }
        assert!(install_steps(MACHINE, LINUX, "").is_empty());
        assert_eq!(install_steps(MACHINE, LINUX, "curl pm"), vec!["curl pm"]);
        assert_eq!(
            install_steps("lima", LINUX, "curl pm"),
            vec!["curl pm", "sudo apt install lima"]
        );
        assert!(install_steps("incus", MACOS, "").is_empty());
    }
    #[test]
    fn controller_addresses_follow_the_dashboard() {
        assert_eq!(
            normalize_controller_url(" http://box:7677/ "),
            Some("wss://box:7677".into())
        );
        assert_eq!(normalize_controller_url("box:7677"), None);
        assert_eq!(normalize_controller_url("ftp://box"), None);
        assert_eq!(normalize_controller_url(""), None);
        assert_eq!(
            controller_origin("http://127.0.0.1:55983", Some(7677), None),
            "wss://127.0.0.1:7677"
        );
        assert_eq!(
            controller_origin("https://ctl.example", None, Some("host.lima.internal")),
            "wss://host.lima.internal"
        );
        assert_eq!(
            loopback_host("wss://127.0.0.1:7677"),
            Some("127.0.0.1".into())
        );
        assert_eq!(loopback_host("wss://localhost"), Some("localhost".into()));
        assert_eq!(loopback_host("wss://ctl.example"), None);
    }
    #[test]
    fn expiry_reads_like_the_dashboards_locale_string() {
        const FIXTURE_MS: i64 = 1_767_268_800_000;
        assert_eq!(
            locale_string(FIXTURE_MS, &chrono::Utc),
            "1/1/2026, 12:00:00 PM"
        );
    }
    #[test]
    fn unreported_pending_worker_fields_seed_selectable_defaults() {
        assert_eq!(runtime_seed(""), MACHINE);
        assert_eq!(runtime_seed("unknown"), MACHINE);
        assert_eq!(runtime_seed("docker"), "docker");
        assert_eq!(platform_seed(""), LINUX);
        assert_eq!(platform_seed("unknown"), LINUX);
        assert_eq!(platform_seed(MACOS), MACOS);
    }
    #[test]
    fn regeneration_reuses_only_the_previous_pending_worker_with_the_same_name() {
        use pm_protocol::domain::{ConnectMode, Worker};
        let mut worker = Worker {
            id: 7,
            name: "Fixture".into(),
            hostname: String::new(),
            platform: String::new(),
            online: false,
            default_project_root: String::new(),
            last_seen_at_unix_ms: None,
            pm_version: String::new(),
            runtime: String::new(),
            container: String::new(),
            connect_mode: ConnectMode::Dial,
            endpoint: String::new(),
        };
        let mut draft = Draft::default();
        assert_eq!(
            regeneration_target(&draft, "Fixture", std::iter::once(&worker)),
            None
        );
        draft.result = Some(serde_json::json!({"token":"fixture-only"}));
        draft.minted_name = "Fixture".into();
        assert_eq!(
            regeneration_target(&draft, "Fixture", std::iter::once(&worker)),
            Some(7)
        );
        assert_eq!(
            regeneration_target(&draft, "Other", std::iter::once(&worker)),
            None
        );
        worker.last_seen_at_unix_ms = Some(1);
        assert_eq!(
            regeneration_target(&draft, "Fixture", std::iter::once(&worker)),
            None
        );
        draft.target = Some(8);
        assert_eq!(
            regeneration_target(&draft, "Fixture", std::iter::once(&worker)),
            Some(8)
        );
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn enrollment_serializes_requests_and_closed_dialog_rejects_late_credentials() {
        let (mut app, _) = App::boot();
        app.enrollment_edit(Edit::Open(None));
        let generation = app.ui.enrollment.version;
        app.enrollment_edit(Edit::Submit);
        assert!(!app.ui.enrollment.error.is_empty());
        app.ui.fields.insert("enroll:name".into(), "Fixture".into());
        app.address = "http://127.0.0.1:55983".into();
        app.enrollment_edit(Edit::Submit);
        let pending = app.ui.next_request - 1;
        assert!(app.ui.enrollment.busy);
        assert_eq!(app.ui.enrollment.minted_name, "Fixture");
        app.enrollment_edit(Edit::Submit);
        assert_eq!(app.ui.next_request - 1, pending);
        let _ = app.ui_update(Action::CloseOverlay);
        assert_ne!(app.ui.enrollment.version, generation);
        app.api_result(
            pending,
            Ok(std::sync::Arc::new(
                serde_json::json!({"token":"fixture-only"}),
            )),
        );
        assert!(app.ui.enrollment.result.is_none());
        assert!(!app.ui.fields.keys().any(|key| key.starts_with("enroll:")));
    }
    #[test]
    fn command_matches_the_dashboard_command() {
        assert_eq!(
            command("build's host", "docker", "wss://controller:7677", "test", false),
            "pm worker --sandbox --runtime docker --name 'build'\\''s host' --controller wss://controller:7677 --token test"
        );
        assert_eq!(
            command("host", MACHINE, "node:7677", "test", true),
            "pm worker --name host --listen node:7677 --token test"
        );
        assert!(endpoint("node:0").is_none());
        assert!(endpoint("https://node:7677").is_none());
        assert_eq!(endpoint("node:7677"), Some("node:7677".into()));
    }
}
