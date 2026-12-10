use super::{
    design,
    settings::{labeled_cell, narrow_layout},
    shell::txt,
    state::Action,
};
use crate::{App, Message};
use iced::{
    widget::{column, container, row},
    Element, Fill,
};
use pm_protocol::domain::{ConnectMode, Worker};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Update,
    Remove,
}
impl App {
    pub fn worker_busy(&self, id: u64) -> bool {
        self.ui.requests.values().any(
            |request| matches!(request,super::state::Request::Worker(pending,_) if *pending==id),
        )
    }
    pub fn worker_operation(&mut self, id: u64, operation: Operation) {
        if id == LOCAL_WORKER || !self.data.workers.contains_key(&id) || self.worker_busy(id) {
            return;
        }
        if !matches!(self.ui.overlay,Some(super::state::Overlay::WorkerConfirm(target,pending)) if target==id&&pending==operation)
        {
            return;
        }
        self.ui.fields.remove(&format!("worker-error:{id}"));
        let (method, path, body) = match operation {
            Operation::Update => (
                "POST",
                format!("api/workers/{id}/update"),
                Some(serde_json::json!({})),
            ),
            Operation::Remove => ("DELETE", format!("api/workers/{id}"), None),
        };
        self.api(
            super::state::Request::Worker(id, operation),
            method,
            &path,
            body,
        );
    }
}
pub fn confirmation(app: &App, id: u64, operation: Operation) -> Element<'_, Message> {
    let d = app.ui.design;
    let name = app
        .data
        .workers
        .get(&id)
        .map(|worker| worker.name.as_str())
        .unwrap_or("Worker");
    let busy = app.worker_busy(id);
    let detail=match operation {Operation::Update=>format!("Update {name} now? Its agents are restarted and resumed with their history, but any turn in flight is lost and each session comes back waiting for input."),Operation::Remove=>format!("Remove “{name}”? Its enrollment is revoked and the machine has to enroll again to come back. Sessions running there end.")};
    let mut body = column![txt(d, detail, 13.0)].spacing(12);
    if let Some(error) = app.ui.fields.get(&format!("worker-error:{id}")) {
        body = body.push(txt(d, error, 12.0).color(d.color("red")));
    }
    body.push(
        row![
            super::forms::action(app, "Cancel", Action::CloseOverlay, busy),
            super::forms::action_tone(
                app,
                if busy {
                    "Working…"
                } else if operation == Operation::Remove {
                    "Remove worker"
                } else {
                    "Update now"
                },
                Action::Worker(id, operation),
                busy,
                super::forms::Tone::Danger
            )
        ]
        .spacing(8),
    )
    .into()
}
const PAGE_SIZES: [usize; 3] = [25, 50, 100];
fn page_bounds(total: usize, page: usize, size: usize) -> (usize, usize, usize, usize) {
    let size = if PAGE_SIZES.contains(&size) {
        size
    } else {
        PAGE_SIZES[0]
    };
    let pages = total.div_ceil(size).max(1);
    let page = page.min(pages - 1);
    let start = page * size;
    (page, pages, start, (start + size).min(total))
}
const LOCAL_WORKER: u64 = 0;
#[derive(Debug, PartialEq)]
pub struct Version {
    pub label: String,
    pub drift: bool,
    pub actionable: bool,
}
pub fn version(reported: &str, controller: Option<&str>) -> Version {
    if reported.is_empty() {
        return Version {
            label: "pm version unknown".into(),
            drift: false,
            actionable: false,
        };
    }
    let drift = controller.is_some_and(|value| value != reported);
    Version {
        label: format!("pm {reported}"),
        drift,
        actionable: drift
            && controller
                .is_some_and(|value| value.split('+').next() != reported.split('+').next()),
    }
}
fn status(worker: &Worker) -> (&'static str, &'static str, Option<String>) {
    if worker.online {
        return ("Online", "green", None);
    }
    if worker.id == LOCAL_WORKER {
        return ("Offline", "red", None);
    }
    if worker.last_seen_at_unix_ms.is_none() {
        return (
            "Pending",
            "amber",
            Some("enroll command not run yet".into()),
        );
    }
    let reason = if worker.connect_mode == ConnectMode::Accept {
        if worker.endpoint.is_empty() {
            "the controller cannot reach this Worker".into()
        } else {
            format!(
                "the controller cannot reach this Worker at {}",
                worker.endpoint
            )
        }
    } else {
        "this Worker has not connected to the controller".into()
    };
    ("Offline", "red", Some(reason))
}
fn connection(worker: &Worker) -> &'static str {
    if worker.id == LOCAL_WORKER {
        "built in"
    } else if worker.connect_mode == ConnectMode::Accept {
        "controller dials"
    } else {
        "dials controller"
    }
}
fn runtime(worker: &Worker) -> String {
    if worker.runtime.is_empty() {
        String::new()
    } else if worker.container.is_empty() {
        worker.runtime.clone()
    } else {
        format!("{}:{}", worker.runtime, worker.container)
    }
}
fn matches(worker: &Worker, query: &str, controller: Option<&str>) -> bool {
    let query = query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if query.is_empty() {
        return true;
    }
    [
        worker.name.as_str(),
        worker.hostname.as_str(),
        if worker.id == LOCAL_WORKER {
            "this controller"
        } else {
            ""
        },
        if worker.platform.is_empty() {
            "unknown"
        } else {
            &worker.platform
        },
        &runtime(worker),
        connection(worker),
        &worker.endpoint,
        status(worker).0,
        &version(&worker.pm_version, controller).label,
    ]
    .iter()
    .any(|field| field.to_lowercase().contains(&query))
}
/// `table.ui-grid`: 11px headers on 7/14 padding, cells on 10/14.
const GRID_HEAD_SIZE: f32 = 11.0;
const GRID_HEAD_PADDING: [f32; 2] = [7.0, 14.0];
const GRID_CELL_PADDING: [f32; 2] = [10.0, 14.0];
const GRID_CELL_SIZE: f32 = 13.0;
const GRID_SUB_SIZE: f32 = 12.0;
const STATUS_DOT: f32 = 7.0;
const GRID_NOTE_SIZE: f32 = 11.0;
const SCROLLBAR_WIDTH: f32 = 6.0;
const SCROLLBAR_GAP: f32 = 4.0;
const ACTION_GAP: f32 = 4.0;
const SETTINGS_NAV_WIDTH: f32 = 236.0;
/// `.set-page-head` margin, and the gap under `.set-list-tools`.
const PAGE_HEAD_GAP: f32 = 22.0;
const LIST_TOOLS_GAP: f32 = 10.0;

fn action_labels(worker: &Worker, controller: Option<&str>) -> &'static [&'static str] {
    if worker.id == LOCAL_WORKER {
        &[]
    } else if version(&worker.pm_version, controller).actionable {
        &["Update now", "Re-enroll", "Remove"]
    } else {
        &["Re-enroll", "Remove"]
    }
}

/// The min-content and max-content widths of the row's action buttons,
/// stacked and on one line.
fn actions_width(app: &App, worker: &Worker, controller: Option<&str>) -> (f32, f32) {
    let labels = action_labels(worker, controller);
    let widths = labels
        .iter()
        .map(|label| super::forms::action_width(app, label));
    (
        widths.clone().fold(0.0, f32::max),
        widths.sum::<f32>() + ACTION_GAP * labels.len().saturating_sub(1) as f32,
    )
}

/// The min-content and max-content widths of `text`.
fn extent(text: &str, size: f32, font: iced::Font) -> (f32, f32) {
    (
        min_content(text, size, font),
        super::ellipsis::width(text, size, font),
    )
}

fn widest(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    (a.0.max(b.0), a.1.max(b.1))
}

/// The widest piece of `text` that the text layout cannot break, found with
/// the same Unicode line breaking rules it wraps by.
fn min_content(text: &str, size: f32, font: iced::Font) -> f32 {
    let mut start = 0;
    unicode_linebreak::linebreaks(text)
        .map(|(end, _)| {
            let piece = text[start..end].trim_end();
            start = end;
            super::ellipsis::width(piece, size, font)
        })
        .fold(0.0, f32::max)
}

fn endpoint(worker: &Worker) -> Option<&str> {
    (worker.id != LOCAL_WORKER
        && worker.connect_mode == ConnectMode::Accept
        && !worker.endpoint.is_empty())
    .then_some(worker.endpoint.as_str())
}

fn platform_label(worker: &pm_protocol::domain::Worker) -> &str {
    if worker.platform.is_empty() {
        "unknown"
    } else {
        &worker.platform
    }
}

/// The line under a worker's name: its host, and for the local worker that
/// it is this controller.
fn worker_sub(worker: &pm_protocol::domain::Worker) -> String {
    if worker.id != LOCAL_WORKER {
        return worker.hostname.clone();
    }
    if worker.hostname.is_empty() {
        "this controller".into()
    } else {
        format!("{} · this controller", worker.hostname)
    }
}

pub fn view<'a>(app: &'a App) -> Element<'a, Message> {
    let d = app.ui.design;
    let controller = app
        .data
        .build
        .get("version")
        .and_then(serde_json::Value::as_str)
        .map(|version| {
            format!(
                "{version}+{}",
                app.data
                    .build
                    .get("gitRev")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
            )
        });
    let query = app
        .ui
        .fields
        .get("workers:query")
        .map(String::as_str)
        .unwrap_or_default();
    let workers: Vec<_> = app
        .data
        .workers
        .values()
        .filter(|worker| matches(worker, query, controller.as_deref()))
        .collect();
    let heading = super::settings::heading(
        app,
        "Workers",
        "Machines that run agent sessions for this controller.",
    );
    let add = super::shell::btn_lg(
        d,
        "Add worker",
        Some(Message::Ui(Action::Enrollment(
            super::worker_enrollment::Edit::Open(None),
        ))),
        true,
    );
    let narrow = narrow_layout(super::sheet::page_width(app));
    let header: Element<'_, Message> = if narrow {
        column![heading, add].spacing(12).into()
    } else {
        row![container(heading).width(Fill), add].spacing(18).into()
    };
    let mut body = column![container(header).padding(iced::Padding {
        bottom: PAGE_HEAD_GAP,
        ..Default::default()
    })];
    if app.data.workers.is_empty() {
        return body.push(column![txt(d,"No workers registered",14.0),txt(d,"The local worker is disabled for this daemon. Add a worker to run agent sessions.",12.0)]).into();
    }
    body = body.push(
        row![
            super::kit::sized(
                super::kit::input(
                    d,
                    "Filter by name, platform, status…",
                    query,
                    false,
                    |value| { Message::Ui(Action::Field("workers:query".into(), value)) }
                ),
                super::kit::FIELD_MEDIUM,
            ),
            txt(
                d,
                if query.trim().is_empty() {
                    String::new()
                } else {
                    format!("{} of {}", workers.len(), app.data.workers.len())
                },
                11.0
            )
            .color(d.color("muted"))
        ]
        .spacing(12)
        .align_y(iced::Center),
    );
    if workers.is_empty() {
        return body.push(column![txt(d,"No worker matches that filter",14.0),txt(d,"The filter looks at each worker's name, hostname, platform, runtime, connection, status, and version.",12.0),super::controls::button(txt(d,"Clear filter",12.0)).padding([6,12]).style(design::control).on_press(Message::Ui(Action::Field("workers:query".into(),String::new())))].spacing(10)).into();
    }
    let size = app
        .ui
        .fields
        .get("workers:size")
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|size| PAGE_SIZES.contains(size))
        .unwrap_or(PAGE_SIZES[0]);
    let requested = app
        .ui
        .fields
        .get("workers:page")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or_default();
    let (page, pages, start, end) = page_bounds(workers.len(), requested, size);
    let headers = ["Worker", "Status", "Platform", "Connection", "Version", ""];
    let measure =
        |text: &str, size: f32, font: iced::Font| super::ellipsis::width(text, size, font);
    let mut max_content: Vec<f32> = headers
        .iter()
        .map(|header| measure(header, GRID_HEAD_SIZE, d.font()))
        .collect();
    let mut min_content = max_content.clone();
    for worker in &workers[start..end] {
        let (label, _, reason) = status(worker);
        let bold = d.weight(iced::font::Weight::Semibold);
        let state = STATUS_DOT + measure(&format!(" {label}"), GRID_CELL_SIZE, d.font());
        let version = version(&worker.pm_version, controller.as_deref()).label;
        let cells = [
            widest(
                extent(&worker.name, GRID_CELL_SIZE, bold),
                extent(&worker_sub(worker), GRID_SUB_SIZE, d.font()),
            ),
            widest(
                (state, state),
                extent(&reason.unwrap_or_default(), GRID_NOTE_SIZE, d.font()),
            ),
            widest(
                extent(platform_label(worker), GRID_SUB_SIZE, d.font()),
                extent(&runtime(worker), GRID_NOTE_SIZE, d.font()),
            ),
            widest(
                extent(connection(worker), GRID_SUB_SIZE, d.font()),
                extent(
                    endpoint(worker).unwrap_or_default(),
                    GRID_NOTE_SIZE,
                    d.font(),
                ),
            ),
            extent(&version, GRID_SUB_SIZE, d.font()),
            actions_width(app, worker, controller.as_deref()),
        ];
        for (index, (min, max)) in cells.into_iter().enumerate() {
            min_content[index] = min_content[index].max(min);
            max_content[index] = max_content[index].max(max);
        }
    }
    let pad_cell = |widths: &[f32]| -> Vec<f32> {
        widths
            .iter()
            .map(|width| width + 2.0 * GRID_CELL_PADDING[1])
            .collect()
    };
    let pad = d.padding("page-pad");
    let available = super::sheet::page_width(app) - SETTINGS_NAV_WIDTH - pad.left - pad.right - 2.0;
    let widths = super::catalog_table::table_widths(
        &pad_cell(&min_content),
        &pad_cell(&max_content),
        available,
    );
    let natural: f32 = widths.iter().sum();
    let overflow = natural > available;
    let heading =
        iced::widget::Row::with_children(headers.iter().zip(&widths).map(|(header, width)| {
            container(
                txt(d, *header, GRID_HEAD_SIZE)
                    .line_height(iced::widget::text::LineHeight::Relative(1.5))
                    .color(d.color("dim")),
            )
            .padding(GRID_HEAD_PADDING)
            .width(*width)
            .into()
        }));
    let mut list = column![];
    if !narrow {
        list = list
            .push(container(heading).style(move |_| d.surface_or("grid-head-bg", "panel-3")))
            .push(
                container(iced::widget::space::horizontal())
                    .height(1)
                    .width(Fill)
                    .style(move |_| d.surface("line")),
            );
    }
    for worker in &workers[start..end] {
        let (label, tone, reason) = status(worker);
        let mut status = column![row![
            super::shell::dot(d.color(tone), STATUS_DOT),
            txt(d, format!(" {label}"), GRID_CELL_SIZE).color(d.color("text"))
        ]
        .align_y(iced::Center)]
        .spacing(3);
        if let Some(reason) = reason {
            status = status.push(txt(d, reason, GRID_NOTE_SIZE).color(d.color("muted")));
        }
        let name = column![
            txt(d, &worker.name, GRID_CELL_SIZE)
                .font(d.weight(iced::font::Weight::Semibold))
                .line_height(iced::widget::text::LineHeight::Relative(1.5))
                .color(d.color("bright")),
            txt(d, worker_sub(worker), GRID_SUB_SIZE)
                .line_height(iced::widget::text::LineHeight::Relative(1.5))
                .color(d.color("muted"))
        ];
        let mut platform =
            column![txt(d, platform_label(worker), GRID_SUB_SIZE).color(d.color("muted"))]
                .spacing(3);
        let runtime = runtime(worker);
        if !runtime.is_empty() {
            platform = platform.push(txt(d, runtime, GRID_NOTE_SIZE));
        }
        let mut connection =
            column![txt(d, connection(worker), GRID_SUB_SIZE).color(d.color("muted"))].spacing(3);
        if let Some(endpoint) = endpoint(worker) {
            connection = connection.push(txt(d, endpoint, GRID_NOTE_SIZE));
        }
        let version = version(&worker.pm_version, controller.as_deref());
        let actionable = version.actionable;
        let version = txt(d, version.label, GRID_SUB_SIZE).color(d.color(if version.drift {
            "amber"
        } else {
            "muted"
        }));
        let mut actions = row![].spacing(ACTION_GAP);
        if worker.id != LOCAL_WORKER {
            if actionable {
                actions = actions.push(super::forms::action(
                    app,
                    "Update now",
                    Action::Overlay(super::state::Overlay::WorkerConfirm(
                        worker.id,
                        Operation::Update,
                    )),
                    app.worker_busy(worker.id),
                ));
            }
            actions = actions.push(super::forms::action(
                app,
                "Re-enroll",
                Action::Enrollment(super::worker_enrollment::Edit::Open(Some(worker.id))),
                app.worker_busy(worker.id),
            ));
            actions = actions.push(super::forms::action_tone(
                app,
                "Remove",
                Action::Overlay(super::state::Overlay::WorkerConfirm(
                    worker.id,
                    Operation::Remove,
                )),
                app.worker_busy(worker.id),
                super::forms::Tone::Danger,
            ));
        }
        let cells: Element<'_, Message> = if narrow {
            let mut card = column![
                labeled_cell(d, "Worker", name),
                labeled_cell(d, "Status", status),
                labeled_cell(d, "Platform", platform),
                labeled_cell(d, "Connection", connection),
                labeled_cell(d, "Version", version),
            ]
            .spacing(4);
            if worker.id != LOCAL_WORKER {
                card = card.push(container(actions.wrap()).padding(iced::Padding::ZERO.top(4)));
            }
            card.into()
        } else {
            let cell = |content: Element<'a, Message>, width: f32| {
                container(content).padding(GRID_CELL_PADDING).width(width)
            };
            row![
                cell(name.into(), widths[0]),
                cell(status.into(), widths[1]),
                cell(platform.into(), widths[2]),
                cell(connection.into(), widths[3]),
                cell(version.into(), widths[4]),
                cell(
                    actions.wrap().vertical_spacing(ACTION_GAP).into(),
                    widths[5]
                ),
            ]
            .align_y(iced::Center)
            .into()
        };
        list = list
            .push(
                container(iced::widget::space::horizontal())
                    .height(1)
                    .width(Fill)
                    .style(move |_| container::Style {
                        background: Some(d.color("line-soft").into()),
                        ..Default::default()
                    }),
            )
            .push(container(cells).padding(if narrow { [12.0, 12.0] } else { [0.0, 0.0] }));
    }
    if workers.len() > PAGE_SIZES[0] {
        let sizes: Vec<_> = PAGE_SIZES
            .into_iter()
            .map(|size| super::spawn::Choice {
                id: size.to_string(),
                label: size.to_string(),
            })
            .collect();
        let selected = sizes
            .iter()
            .find(|choice| choice.id == size.to_string())
            .cloned();
        let pager = row![
            txt(
                d,
                format!(
                    "{}–{} of {} workers",
                    if end > start { start + 1 } else { 0 },
                    end,
                    workers.len()
                ),
                11.0
            ),
            iced::widget::space::horizontal(),
            txt(d, "Rows", 11.0),
            super::select::pick_list(sizes, selected, |choice| Message::Ui(Action::Field(
                "workers:size".into(),
                choice.id
            )))
            .text_size(12)
            .padding([3, 6]),
            super::controls::button(txt(d, "Previous", 12.0))
                .padding([5, 8])
                .style(design::control)
                .on_press_maybe((page > 0).then(|| Message::Ui(Action::Field(
                    "workers:page".into(),
                    page.saturating_sub(1).to_string()
                )))),
            txt(d, format!("Page {} of {pages}", page + 1), 11.0),
            super::controls::button(txt(d, "Next", 12.0))
                .padding([5, 8])
                .style(design::control)
                .on_press_maybe((page + 1 < pages).then(|| Message::Ui(Action::Field(
                    "workers:page".into(),
                    (page + 1).to_string()
                ))))
        ]
        .spacing(8)
        .align_y(iced::Center);
        list = list.push(container(pager).padding([10, 12]));
    }
    let style = super::kit::list_style(d);
    let sideways = overflow && !narrow;
    let table = container(list)
        .width(if sideways {
            iced::Length::Fixed(natural + 2.0 * style.border.width)
        } else {
            Fill
        })
        .padding(style.border.width)
        .clip(true)
        .style(move |_| style);
    let table: Element<'_, Message> = if sideways {
        iced::widget::scrollable(table)
            .direction(iced::widget::scrollable::Direction::Horizontal(
                iced::widget::scrollable::Scrollbar::new()
                    .width(SCROLLBAR_WIDTH)
                    .scroller_width(SCROLLBAR_WIDTH)
                    .spacing(SCROLLBAR_GAP),
            ))
            .width(Fill)
            .into()
    } else {
        table.into()
    };
    body.push(container(table).padding(iced::Padding {
        top: LIST_TOOLS_GAP,
        ..Default::default()
    }))
    .into()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn min_content_is_the_widest_unbreakable_piece() {
        let font = iced::Font::DEFAULT;
        let width = |text| super::super::ellipsis::width(text, GRID_CELL_SIZE, font);
        assert_eq!(
            min_content("gpu-runner east-1.internal.example", GRID_CELL_SIZE, font),
            width("east-1.internal.example")
        );
        assert_eq!(
            min_content("a-b-studio", GRID_CELL_SIZE, font),
            width("studio")
        );
        assert_eq!(
            min_content("built in", GRID_CELL_SIZE, font),
            width("built")
        );
        assert_eq!(min_content("", GRID_CELL_SIZE, font), 0.0);
    }
    #[test]
    fn pages_are_bounded_and_clamp_after_catalog_shrink() {
        assert_eq!(page_bounds(0, 99, 25), (0, 1, 0, 0));
        assert_eq!(page_bounds(60, 1, 25), (1, 3, 25, 50));
        assert_eq!(page_bounds(26, 99, 25), (1, 2, 25, 26));
        assert_eq!(page_bounds(10, 2, 25), (0, 1, 0, 10));
        assert_eq!(page_bounds(101, 0, 50), (0, 3, 0, 50));
        assert_eq!(page_bounds(100, 0, 0), (0, 4, 0, 25));
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn worker_mutations_require_confirmation_and_do_not_duplicate_pending_requests() {
        use super::super::state::Overlay;
        let (mut app, _) = App::boot();
        let worker = Worker {
            id: 7,
            name: "Fixture".into(),
            hostname: String::new(),
            platform: "linux".into(),
            online: false,
            default_project_root: String::new(),
            last_seen_at_unix_ms: None,
            pm_version: String::new(),
            runtime: String::new(),
            container: String::new(),
            connect_mode: ConnectMode::Dial,
            endpoint: String::new(),
        };
        app.data.workers.insert(worker.id, worker);
        let before = app.ui.next_request;
        app.worker_operation(7, Operation::Remove);
        assert_eq!(app.ui.next_request, before);
        app.ui.overlay = Some(Overlay::WorkerConfirm(7, Operation::Remove));
        app.worker_operation(7, Operation::Remove);
        assert!(app.worker_busy(7));
        let pending = app.ui.next_request - 1;
        app.worker_operation(7, Operation::Remove);
        assert_eq!(app.ui.next_request - 1, pending);
        app.api_result(pending, Err("rejected".into()));
        assert!(!app.worker_busy(7));
        assert!(matches!(
            app.ui.overlay,
            Some(Overlay::WorkerConfirm(7, Operation::Remove))
        ));
        assert_eq!(app.ui.fields["worker-error:7"], "rejected");
        app.worker_operation(7, Operation::Remove);
        app.api_result(
            app.ui.next_request - 1,
            Ok(std::sync::Arc::new(serde_json::Value::Null)),
        );
        assert!(app.ui.overlay.is_none());
        app.ui.overlay = Some(Overlay::WorkerConfirm(LOCAL_WORKER, Operation::Remove));
        let before = app.ui.next_request;
        app.worker_operation(LOCAL_WORKER, Operation::Remove);
        assert_eq!(app.ui.next_request, before);
    }
    #[test]
    fn worker_status_and_filter_follow_connection_and_registration_state() {
        let mut worker = Worker {
            id: 7,
            name: "Build host".into(),
            hostname: "builder".into(),
            platform: "linux".into(),
            online: false,
            default_project_root: String::new(),
            last_seen_at_unix_ms: None,
            pm_version: "1.0+abc".into(),
            runtime: "docker".into(),
            container: "agents".into(),
            connect_mode: ConnectMode::Accept,
            endpoint: "builder:9000".into(),
        };
        assert_eq!(status(&worker).0, "Pending");
        worker.last_seen_at_unix_ms = Some(1);
        assert!(status(&worker).2.unwrap().contains("builder:9000"));
        assert!(matches(&worker, "  CONTROLLER   DIALS ", None));
        assert!(matches(&worker, "docker:agents", None));
        assert!(matches(&worker, "offline", None));
        assert!(!matches(&worker, "pending", None));
        worker.online = true;
        assert_eq!(status(&worker).0, "Online");
        worker.online = false;
        worker.id = LOCAL_WORKER;
        worker.last_seen_at_unix_ms = None;
        assert_eq!(status(&worker), ("Offline", "red", None));
        assert_eq!(connection(&worker), "built in");
        assert!(matches(&worker, "this controller", None));
    }
    #[test]
    fn release_drift_is_actionable_but_build_metadata_drift_is_advisory() {
        assert!(!version("", Some("1.0+abc")).drift);
        assert!(!version("1.0+abc", None).drift);
        assert!(!version("1.0+abc", Some("1.0+abc")).drift);
        let metadata = version("1.0+abc", Some("1.0+def"));
        assert!(metadata.drift);
        assert!(!metadata.actionable);
        assert!(version("1.0+abc", Some("1.1+def")).actionable);
    }
}
