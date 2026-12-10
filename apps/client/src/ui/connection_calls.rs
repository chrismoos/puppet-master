use super::{
    design, forms,
    shell::txt,
    state::{Action, Overlay, Request},
};
use crate::{App, Message};
use iced::{
    widget::{column, container, row, scrollable},
    Border, Element, Fill,
};
use serde_json::Value;
const PAGE_SIZE: usize = 25;
fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}
fn tone(status: &str) -> &'static str {
    match status {
        "pending" => "amber",
        "succeeded" => "green",
        "failed" | "outcome_unknown" | "denied" => "red",
        "authorized" | "executing" => "blue",
        _ => "muted",
    }
}
fn label(status: &str) -> &str {
    match status {
        "pending" => "needs approval",
        "authorized" | "executing" => "running",
        "outcome_unknown" => "outcome unknown",
        _ => status,
    }
}
const STALLED_AFTER_MS: i64 = 5 * 60 * 1000;
#[derive(Debug, PartialEq)]
struct Entry {
    at: i64,
    text: String,
    aside: bool,
}
fn timeline(call: &Value, now: i64) -> Vec<Entry> {
    let created = call["created_at"].as_i64().unwrap_or_default();
    let decided = call["decided_at"].as_i64();
    let finished = call["finished_at"].as_i64();
    let status = text(call, "status");
    let held = call["requires_approval"].as_bool().unwrap_or(false)
        || status == "pending"
        || !text(call, "decided_by").is_empty();
    let mut entries = vec![Entry {
        at: created,
        text: if held {
            "Requested, waiting for approval"
        } else {
            "Requested, allowed by policy"
        }
        .into(),
        aside: false,
    }];
    if held
        && decided
            .or(finished)
            .or((status == "pending").then_some(now))
            .is_some_and(|at| at.saturating_sub(created) >= STALLED_AFTER_MS)
    {
        entries.push(Entry {
            at: created + STALLED_AFTER_MS,
            text: "Session told the call has stalled (5 min without a decision)".into(),
            aside: true,
        });
    }
    if let Some(at) = decided {
        entries.push(Entry {
            at,
            text: format!(
                "{} by {}",
                if status == "denied" {
                    "Denied"
                } else {
                    "Approved"
                },
                call["decided_by"].as_str().unwrap_or("a user")
            ),
            aside: false,
        });
    }
    if let Some(at) = finished {
        let status = label(status);
        let mut chars = status.chars();
        let status = chars
            .next()
            .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
            .unwrap_or_default();
        entries.push(Entry {
            at,
            text: if text(call, "error").is_empty() {
                status
            } else {
                format!("{status}: {}", text(call, "error"))
            },
            aside: false,
        });
    }
    entries
}
fn matches(
    value: &Value,
    connection: Option<u64>,
    query: &str,
    filter: &str,
    session: &str,
) -> bool {
    if filter != "all" && text(value, "status") != filter {
        return false;
    }
    connection.is_none_or(|id| value["connection_id"].as_u64() == Some(id))
        && format!(
            "{} {} {} {} {} {session}",
            label(text(value, "status")),
            text(value, "tool"),
            text(value, "status"),
            text(value, "justification"),
            value["session_id"]
        )
        .to_lowercase()
        .contains(&query.trim().to_lowercase())
}
impl App {
    pub fn open_connection_call(&mut self, id: String) {
        self.load_connection_call(&id);
        self.ui.overlay = Some(Overlay::ConnectionCall(id));
    }
    pub fn load_connection_call(&mut self, id: &str) {
        self.api(
            Request::Page(format!("connection-call:{id}")),
            "GET",
            &format!("api/connection-calls/{}", super::approvals::segment(id)),
            None,
        );
    }
}
/// The page-level `Approvals and recent calls` section: a filtered table
/// of every connection's calls.
fn recent_calls(app: &App) -> Element<'_, Message> {
    use super::cx::Column;
    let d = app.ui.design;
    let query_key = "connection-calls:all:query".to_owned();
    let query = app
        .ui
        .fields
        .get(&query_key)
        .map(String::as_str)
        .unwrap_or_default();
    let all = app
        .ui
        .pages
        .get("connection-calls")
        .and_then(Value::as_array);
    let waiting = all.map_or(0, |calls| {
        calls
            .iter()
            .filter(|call| text(call, "status") == "pending")
            .count()
    });
    let total = all.map_or(0, Vec::len);
    let mut body = column![super::cx::section_head(
        d,
        "Approvals and recent calls",
        format!("{waiting} waiting · {total} most recent"),
        Some((
            "Filter tool, status, or justification",
            query,
            Box::new(move |value| Message::Ui(Action::Field(query_key.clone(), value))),
        )),
        None,
    )];
    if let Some(error) = app.ui.fields.get("page-error:connection-calls") {
        body = body.push(txt(d, error, 12.0).color(d.color("red")));
    }
    let Some(calls) = all else {
        return body.push(txt(d, "Loading calls…", 12.0)).into();
    };
    let shown: Vec<&Value> = calls
        .iter()
        .filter(|value| {
            let session = value["session_id"]
                .as_u64()
                .and_then(|id| app.sessions.get(&id))
                .map(crate::session_name)
                .unwrap_or_default();
            matches(value, None, query, "all", &session)
        })
        .collect();
    let rows = call_rows(app, &shown, true, true);
    let pad = d.padding("page-pad");
    let available = super::sheet::page_width(app) - SETTINGS_NAV_WIDTH - pad.left - pad.right;
    body.push(super::cx::table(
        d,
        &[
            Column {
                label: "When",
                right: false,
            },
            Column {
                label: "Status",
                right: false,
            },
            Column {
                label: "Tool",
                right: false,
            },
            Column {
                label: "Connection",
                right: false,
            },
            Column {
                label: "Session",
                right: false,
            },
            Column {
                label: "Justification",
                right: false,
            },
            Column {
                label: "",
                right: false,
            },
        ],
        rows,
        "No calls match.",
        available,
        None,
    ))
    .into()
}

/// The settings navigation column beside the page.
const SETTINGS_NAV_WIDTH: f32 = 236.0;

pub fn history(app: &App, connection: Option<u64>) -> Element<'_, Message> {
    if connection.is_none() {
        return recent_calls(app);
    }
    let d = app.ui.design;
    let scope = connection
        .map(|id| id.to_string())
        .unwrap_or_else(|| "all".into());
    let query_key = format!("connection-calls:{scope}:query");
    let page_key = format!("connection-calls:{scope}:page");
    let filter_key = format!("connection-calls:{scope}:filter");
    let filter = app
        .ui
        .fields
        .get(&filter_key)
        .map(String::as_str)
        .unwrap_or("all");
    let query = app
        .ui
        .fields
        .get(&query_key)
        .map(String::as_str)
        .unwrap_or_default();
    let mut body = column![
        txt(d, "Call history", 16.0),
        super::controls::input("Filter calls", query)
            .font(d.font())
            .size(12)
            .padding(d.control_padding())
            .style(design::input)
            .on_input(move |value| Message::Ui(Action::Field(query_key.clone(), value)))
    ]
    .spacing(12);
    let options: Vec<_> = [
        ("all", "All statuses"),
        ("pending", "Needs approval"),
        ("succeeded", "Succeeded"),
        ("failed", "Failed"),
        ("denied", "Denied"),
    ]
    .into_iter()
    .map(|(id, label)| super::spawn::Choice {
        id: id.into(),
        label: label.into(),
    })
    .collect();
    let selected = options.iter().find(|choice| choice.id == filter).cloned();
    body = body.push(
        super::select::pick_list(options, selected, move |choice| {
            Message::Ui(Action::Field(filter_key.clone(), choice.id))
        })
        .padding([4, 8])
        .text_size(12),
    );
    if let Some(error) = app.ui.fields.get("page-error:connection-calls") {
        body = body.push(txt(d, error, 12.0).color(d.color("red")));
    }
    let Some(calls) = app
        .ui
        .pages
        .get("connection-calls")
        .and_then(Value::as_array)
    else {
        return body.push(txt(d, "Loading calls…", 12.0)).into();
    };
    let calls: Vec<_> = calls
        .iter()
        .filter(|value| {
            let session = value["session_id"]
                .as_u64()
                .and_then(|id| app.sessions.get(&id))
                .map(crate::session_name)
                .unwrap_or_default();
            matches(value, connection, query, filter, &session)
        })
        .collect();
    let pages = calls.len().div_ceil(PAGE_SIZE).max(1);
    let page = app
        .ui
        .fields
        .get(&page_key)
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or_default()
        .min(pages - 1);
    let start = page * PAGE_SIZE;
    let end = (start + PAGE_SIZE).min(calls.len());
    for call in &calls[start..end] {
        let id = text(call, "id").to_string();
        let status = text(call, "status");
        body = body.push(
            super::controls::button(
                column![
                    row![
                        container(txt(d, text(call, "tool"), 13.0)).width(Fill),
                        txt(d, label(status), 11.0).color(d.color(tone(status)))
                    ]
                    .spacing(12),
                    txt(
                        d,
                        format!(
                            "Session {} · Connection {}",
                            call["session_id"], call["connection_id"]
                        ),
                        11.0
                    )
                    .color(d.color("muted")),
                    txt(d, text(call, "justification"), 12.0)
                ]
                .spacing(5),
            )
            .padding(12)
            .width(Fill)
            .style(design::control)
            .on_press(Message::Ui(Action::OpenConnectionCall(id))),
        );
    }
    if calls.is_empty() {
        body = body.push(txt(d, "No calls match.", 12.0));
    }
    if calls.len() > PAGE_SIZE {
        let previous = page_key.clone();
        body = body.push(
            row![
                txt(d, format!("{}–{} of {}", start + 1, end, calls.len()), 11.0),
                super::controls::button(txt(d, "Previous", 12.0))
                    .padding([5, 8])
                    .style(design::control)
                    .on_press_maybe((page > 0).then(|| Message::Ui(Action::Field(
                        previous,
                        page.saturating_sub(1).to_string()
                    )))),
                txt(d, format!("Page {} of {pages}", page + 1), 11.0),
                super::controls::button(txt(d, "Next", 12.0))
                    .padding([5, 8])
                    .style(design::control)
                    .on_press_maybe(
                        (page + 1 < pages)
                            .then(|| Message::Ui(Action::Field(page_key, (page + 1).to_string())))
                    )
            ]
            .spacing(8)
            .align_y(iced::Center),
        );
    }
    body.into()
}
pub fn detail<'a>(app: &'a App, id: &str) -> Element<'a, Message> {
    let d = app.ui.design;
    let key = format!("connection-call:{id}");
    let mut body = column![forms::action(
        app,
        "Refresh",
        Action::RefreshConnectionCall(id.into()),
        false
    )]
    .spacing(12);
    if let Some(error) = app.ui.fields.get(&format!("page-error:{key}")) {
        body = body.push(txt(d, error, 12.0).color(d.color("red")));
    }
    let Some(call) = app.ui.pages.get(&key) else {
        return body.push(txt(d, "Loading call…", 12.0)).into();
    };
    body = body
        .push(txt(d, text(call, "tool"), 16.0))
        .push(txt(d, label(text(call, "status")), 12.0).color(d.color(tone(text(call, "status")))));
    for (label, value) in [
        ("Session", call["session_id"].to_string()),
        ("Connection", call["connection_id"].to_string()),
        ("Revision", call["connection_revision"].to_string()),
        ("Justification", text(call, "justification").into()),
        ("Decided by", text(call, "decided_by").into()),
    ] {
        body = body.push(
            row![
                container(txt(d, label, 11.0).color(d.color("muted"))).width(110),
                txt(d, value, 12.0)
            ]
            .spacing(10),
        );
    }
    body = body.push(txt(d, "Timeline", 13.0));
    for entry in timeline(call, app.ui.now) {
        let at = chrono::DateTime::from_timestamp_millis(entry.at)
            .map(|at| {
                at.with_timezone(&chrono::Local)
                    .format("%H:%M:%S")
                    .to_string()
            })
            .unwrap_or_default();
        body = body.push(
            row![
                container(txt(d, at, 11.0).color(d.color("muted"))).width(80),
                txt(d, entry.text, 12.0).color(d.color(if entry.aside { "muted" } else { "text" }))
            ]
            .spacing(10),
        );
    }
    body = body.push(txt(d, "Arguments", 13.0));
    body = body.push(arguments_view(app, id, call));
    body = body.push(txt(d, "Result", 13.0)).push(
        txt(
            d,
            if !call["result"].is_null() {
                serde_json::to_string_pretty(&call["result"]).unwrap_or_default()
            } else if !text(call, "error").is_empty() {
                text(call, "error").into()
            } else {
                "Nothing yet. A result appears here once the call has run.".into()
            },
            11.0,
        )
        .font(super::design::MONO),
    );
    if text(call, "status") == "pending" {
        body = body.push(forms::action(
            app,
            "Review approval",
            Action::Approval(id.into()),
            false,
        ));
    }
    body.into()
}
fn arguments_filename(disposition: &str) -> &str {
    disposition
        .split(';')
        .skip(1)
        .filter_map(|part| part.trim().strip_prefix("filename=\""))
        .filter_map(|value| value.strip_suffix('"'))
        .find(|value| {
            !value.starts_with('.')
                && value.ends_with(".json")
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        })
        .unwrap_or("arguments.json")
}

impl App {
    pub fn download_arguments(&mut self, call: String) {
        let busy = format!("argument-download-busy:{call}");
        if self.ui.fields.contains_key(&busy) {
            return;
        }
        self.ui.fields.insert(busy, String::new());
        self.ui
            .fields
            .remove(&format!("argument-download-error:{call}"));
        let path = format!(
            "api/connection-calls/{}/arguments",
            super::approvals::segment(&call)
        );
        self.api(Request::ArgumentsDownload(call), "GET", &path, None);
    }

    pub fn arguments_download_result(
        &mut self,
        id: u64,
        result: Result<std::sync::Arc<Value>, crate::http_error::Failure>,
    ) -> iced::Task<Message> {
        let Some(Request::ArgumentsDownload(call)) = self.ui.requests.remove(&id) else {
            return iced::Task::none();
        };
        let epoch = self
            .backend
            .epoch
            .load(std::sync::atomic::Ordering::Relaxed);
        let payload = result.map_err(|error| error.message).and_then(|value| {
            let json = value["text"]
                .as_str()
                .ok_or_else(|| "The controller did not return argument JSON.".to_owned())?;
            let filename = arguments_filename(value["disposition"].as_str().unwrap_or_default());
            Ok::<_, String>((json.to_owned(), filename.to_owned()))
        });
        iced::Task::perform(
            async move {
                let (json, filename) = payload?;
                super::theme_files::save_json(json, &filename, "Save call arguments").await
            },
            move |result| Message::Ui(Action::ArgumentsSaved(epoch, call.clone(), result)),
        )
    }
}

pub(super) fn arguments_text(call: &Value, expanded: bool) -> String {
    if let Some(preview) = call["arguments_summary"]["preview"]
        .as_str()
        .filter(|_| !expanded)
    {
        preview.to_owned()
    } else {
        serde_json::to_string_pretty(&call["arguments"]).unwrap_or_default()
    }
}

fn argument_lines(summary: &Value, expanded: bool) -> Option<String> {
    let total = summary["lines"].as_u64()?;
    if expanded {
        Some(format!("All {total} lines"))
    } else {
        let shown = summary["preview"].as_str()?.split('\n').count();
        Some(format!("Showing the first {shown} of {total} lines"))
    }
}

pub fn arguments_view(app: &App, id: &str, call: &Value) -> Element<'static, Message> {
    let d = app.ui.design;
    let key = format!("call-arguments:{id}");
    let expanded = app.ui.expanded.contains(&key);
    let mut body = column![].spacing(6);
    let source = text(call, "arguments_path");
    if !source.is_empty() {
        body = body.push(txt(d, format!("From {source}"), 11.0));
    }
    let summary = &call["arguments_summary"];
    if !summary.is_null() {
        let hash = text(summary, "sha256");
        body = body.push(
            row![
                txt(
                    d,
                    format!("{} bytes · sha256 {hash}", summary["bytes"]),
                    11.0
                ),
                super::shell::plain(d, "Copy digest", Action::Copy(hash.to_owned())),
            ]
            .spacing(8),
        );
        for field in summary["outline"].as_array().into_iter().flatten() {
            body = body.push(
                row![
                    txt(d, text(field, "field").to_owned(), 11.0),
                    txt(d, text(field, "shape").to_owned(), 11.0).color(d.color("muted")),
                ]
                .spacing(8),
            );
        }
        if !expanded {
            body = body.push(txt(d, "Preview of exact arguments", 11.0).color(d.color("muted")));
        }
    }
    const PREVIEW_HEIGHT: f32 = 220.0;
    const FULL_ARGUMENTS_HEIGHT: f32 = 320.0;
    let json = txt(d, arguments_text(call, expanded), 11.0)
        .font(super::design::MONO)
        .width(Fill);
    let snippet: Element<'_, Message> = if !summary.is_null() && !expanded {
        container(json).max_height(PREVIEW_HEIGHT).clip(true).into()
    } else {
        container(
            super::scroll_fade::fade(
                &app.ui.scroll_fade,
                "connection-call-arguments",
                scrollable(json),
            )
            .width(Fill),
        )
        .max_height(FULL_ARGUMENTS_HEIGHT)
        .into()
    };
    body = body.push(
        container(snippet)
            .padding([8, 12])
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(d.color("bg").into()),
                border: Border {
                    color: d.color("line"),
                    width: 1.0,
                    radius: 7.0.into(),
                },
                ..Default::default()
            }),
    );
    if !summary.is_null() {
        let busy = app
            .ui
            .fields
            .contains_key(&format!("argument-download-busy:{id}"));
        body = body.push(
            row![
                forms::action(
                    app,
                    if expanded { "Show less" } else { "Show all" },
                    Action::Expand(key),
                    false,
                ),
                forms::action(
                    app,
                    if busy {
                        "Downloading…"
                    } else {
                        "Download JSON"
                    },
                    Action::DownloadArguments(id.to_owned()),
                    busy,
                ),
            ]
            .spacing(8),
        );
        if let Some(lines) = argument_lines(summary, expanded) {
            body = body.push(txt(d, lines, 11.0).color(d.color("muted")));
        }
    }
    if let Some(error) = app.ui.fields.get(&format!("argument-download-error:{id}")) {
        body = body.push(txt(d, error.clone(), 12.0).color(d.color("red")));
    }
    body.into()
}

/// `Calls on this connection`: its calls filtered by text and status, paged.
pub fn on_connection(app: &App, id: u64, width: f32) -> Element<'_, Message> {
    use super::cx::{Chip, Column};
    let d = app.ui.design;
    let field = |key: &str| {
        app.ui
            .fields
            .get(key)
            .map(String::as_str)
            .unwrap_or_default()
    };
    let query_key = format!("connection-calls:{id}:query");
    let filter_key = format!("connection-calls:{id}:filter");
    let page_key = format!("connection-calls:{id}:page");
    let size_key = format!("connection-calls:{id}:size");
    let filter = match field(&filter_key) {
        "" => "all",
        filter => filter,
    };
    let own: Vec<&Value> = app
        .ui
        .pages
        .get("connection-calls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|call| call["connection_id"].as_u64() == Some(id))
        .collect();
    let waiting = own
        .iter()
        .filter(|call| text(call, "status") == "pending")
        .count();
    let session_name = |call: &Value| {
        call["session_id"]
            .as_u64()
            .and_then(|id| app.sessions.get(&id))
            .map(crate::session_name)
            .unwrap_or_default()
    };
    let shown: Vec<&Value> = own
        .iter()
        .copied()
        .filter(|call| {
            matches(
                call,
                Some(id),
                field(&query_key),
                filter,
                &session_name(call),
            )
        })
        .collect();
    let size = field(&size_key).parse().unwrap_or(super::cx::PAGE_SIZES[0]);
    let pages = shown.len().div_ceil(size).max(1);
    let page = field(&page_key)
        .parse::<usize>()
        .unwrap_or_default()
        .min(pages - 1);
    let page_calls: Vec<&Value> = shown.iter().skip(page * size).take(size).copied().collect();
    let rows = call_rows(app, &page_calls, false, false);
    let chip = |label, count, value: &'static str| Chip {
        label,
        count,
        pressed: filter == value,
        on_press: Message::Ui(Action::Field(filter_key.clone(), value.into())),
    };
    let chips = super::cx::chips(
        d,
        vec![
            chip("All", None, "all"),
            chip("Needs approval", Some(waiting), "pending"),
            chip("Succeeded", None, "succeeded"),
            chip("Failed", None, "failed"),
            chip("Denied", None, "denied"),
        ],
    );
    let all_calls = super::controls::button(
        txt(d, "All connections' calls", 11.0)
            .line_height(iced::widget::text::LineHeight::Relative(1.5))
            .color(d.color("blue")),
    )
    .padding(0)
    .style(|_, _| iced::widget::button::Style::default())
    .on_press(Message::Ui(Action::Connection(
        super::connections::Edit::Back,
    )));
    let query_input = query_key.clone();
    let pager = super::cx::pager(
        d,
        shown.len(),
        size,
        page,
        move |value| Message::Ui(Action::Field(size_key.clone(), value)),
        move |page| Message::Ui(Action::Field(page_key.clone(), page.to_string())),
    );
    let column = |label| Column {
        label,
        right: false,
    };
    column![
        super::cx::section_head_with(
            d,
            "Calls on this connection",
            format!("{waiting} waiting · {} total", own.len()),
            vec![all_calls.into()],
        ),
        super::cx::filter_row(
            d,
            "Filter by tool, session, or justification",
            field(&query_key),
            Box::new(move |value| Message::Ui(Action::Field(query_input.clone(), value))),
            chips,
        ),
        super::cx::table(
            d,
            &[
                column("When"),
                column("Status"),
                column("Tool"),
                column("Session"),
                column("Justification"),
                column(""),
            ],
            rows,
            "No calls match.",
            width,
            Some(pager),
        ),
    ]
    .into()
}

/// `.cx-wrap` caps a justification at 190px with an ellipsis.
const JUSTIFICATION_MAX: f32 = 190.0;
const CALL_CELL_SIZE: f32 = 13.0;
const ROW_ACTIONS_GAP: f32 = 6.0;

/// The dashboard's `CallsTable` rows: when, status, tool, the connection
/// when listing every connection, the session, justification, and Approve
/// and Deny on a call waiting for approval.
pub fn call_rows<'a>(
    app: &'a App,
    calls: &[&'a Value],
    with_connection: bool,
    link_sessions: bool,
) -> Vec<super::cx::TableRow<'a>> {
    use super::cx::{Cell, TableRow, Tone};
    let d = app.ui.design;
    let font = d.font();
    let connections = app.ui.pages.get("connections").and_then(Value::as_array);
    calls
        .iter()
        .map(|call| {
            let status = text(call, "status");
            let tone = match tone(status) {
                "green" => Tone::Ok,
                "amber" => Tone::Pending,
                "blue" => Tone::Info,
                "red" => Tone::Bad,
                _ => Tone::Muted,
            };
            let session_id = call["session_id"].as_u64().unwrap_or_default();
            let session = match app.sessions.get(&session_id) {
                Some(session) => format!("#{session_id} {}", crate::session_name(session)),
                None => format!("#{session_id}"),
            };
            let created = call["created_at"].as_i64().unwrap_or_default();
            let mut cells = vec![
                Cell::Text {
                    value: format!("{} ago", super::format::ago(app.ui.now - created)),
                    tone: "text",
                },
                Cell::Badges(vec![(label(status).to_owned(), tone)]),
                Cell::Name(text(call, "tool").into()),
            ];
            if with_connection {
                let id = call["connection_id"].as_u64().unwrap_or_default();
                let name = connections
                    .into_iter()
                    .flatten()
                    .find(|value| value["id"].as_u64() == Some(id))
                    .and_then(|value| value["config"]["name"].as_str())
                    .filter(|name| !name.is_empty())
                    .map_or_else(|| format!("Connection {id}"), str::to_owned);
                cells.push(Cell::Text {
                    value: name,
                    tone: "text",
                });
            }
            cells.push(if link_sessions {
                let width = super::ellipsis::width(&session, CALL_CELL_SIZE, font);
                Cell::Widget {
                    element: super::controls::button(
                        txt(d, session, CALL_CELL_SIZE)
                            .line_height(iced::widget::text::LineHeight::Relative(1.5))
                            .color(d.color("blue"))
                            .wrapping(iced::widget::text::Wrapping::None),
                    )
                    .padding(0)
                    .style(|_, _| iced::widget::button::Style::default())
                    .on_press(Message::Session(session_id))
                    .into(),
                    width,
                }
            } else {
                Cell::Text {
                    value: session,
                    tone: "text",
                }
            });
            cells.push(match text(call, "justification") {
                "" => Cell::Text {
                    value: "—".into(),
                    tone: "muted",
                },
                justification => Cell::Clipped {
                    value: justification.into(),
                    tone: "muted",
                    max: JUSTIFICATION_MAX,
                },
            });
            cells.push(if status == "pending" {
                let id = text(call, "id").to_owned();
                let busy = app.ui.requests.values().any(|request| {
                    matches!(request, super::state::Request::Decision(other, _) if other == &id)
                });
                let buttons = row![
                    super::shell::btn(
                        d,
                        "Approve",
                        (!busy).then(|| Message::Ui(Action::DecideApproval(id.clone(), true))),
                        true,
                    ),
                    super::shell::btn(
                        d,
                        "Deny",
                        (!busy).then(|| Message::Ui(Action::DecideApproval(id.clone(), false))),
                        false,
                    ),
                ]
                .spacing(ROW_ACTIONS_GAP);
                Cell::Widget {
                    width: super::shell::btn_width(d, "Approve")
                        + ROW_ACTIONS_GAP
                        + super::shell::btn_width(d, "Deny"),
                    element: buttons.into(),
                }
            } else {
                Cell::Empty
            });
            TableRow {
                cells,
                on_press: Some(Message::Ui(Action::OpenConnectionCall(
                    text(call, "id").into(),
                ))),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_preview_line_count_describes_source_lines_not_visual_wraps() {
        let summary = serde_json::json!({"preview":"first\nsecond","lines":81});
        assert_eq!(
            argument_lines(&summary, false).as_deref(),
            Some("Showing the first 2 of 81 lines")
        );
        assert_eq!(
            argument_lines(&summary, true).as_deref(),
            Some("All 81 lines")
        );
        assert_eq!(argument_lines(&Value::Null, false), None);
    }

    #[test]
    fn argument_download_uses_a_safe_controller_filename() {
        assert_eq!(
            arguments_filename(r#"attachment; filename="connection-call-fixture-arguments.json""#),
            "connection-call-fixture-arguments.json"
        );
        assert_eq!(
            arguments_filename(r#"attachment; filename="../escape.json""#),
            "arguments.json"
        );
        assert_eq!(arguments_filename("attachment"), "arguments.json");
    }

    #[test]
    fn argument_download_is_tracked_once_per_call() {
        let mut app = App::boot().0;
        app.download_arguments("fixture".into());
        app.download_arguments("fixture".into());
        assert_eq!(
            app.ui
                .requests
                .values()
                .filter(
                    |request| matches!(request, Request::ArgumentsDownload(id) if id == "fixture")
                )
                .count(),
            1
        );
    }

    #[test]
    fn argument_preview_never_substitutes_summary_metadata_for_exact_json() {
        let call = serde_json::json!({
            "arguments": {"message": "complete"},
            "arguments_summary": {"preview":"partial", "bytes":42}
        });
        assert_eq!(super::arguments_text(&call, false), "partial");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&super::arguments_text(&call, true)).unwrap(),
            call["arguments"]
        );
    }

    use super::*;
    #[test]
    fn timeline_preserves_policy_approval_stall_and_unknown_outcome_events() {
        let policy = serde_json::json!({"created_at":1000,"status":"succeeded","finished_at":2000});
        let entries = timeline(&policy, 5000);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].text, "Requested, allowed by policy");
        let approval = serde_json::json!({"created_at":1000,"status":"outcome_unknown","requires_approval":true,"decided_at":302000,"decided_by":"Reviewer","finished_at":303000,"error":"connection lost"});
        let entries = timeline(&approval, 400000);
        assert_eq!(entries.len(), 4);
        assert!(entries[1].aside);
        assert_eq!(entries[1].at, 301000);
        assert_eq!(entries[2].text, "Approved by Reviewer");
        assert_eq!(entries[3].text, "Outcome unknown: connection lost");
        assert!(matches(&approval, None, "outcome unknown", "all", ""));
        assert!(matches(
            &approval,
            None,
            "Test session",
            "all",
            "Test session"
        ));
        assert!(!matches(&approval, None, "", "pending", ""));
        assert_eq!(label("authorized"), "running");
        assert_eq!(tone("denied"), "red");
    }
    #[test]
    fn history_filter_respects_connection_scope_and_searches_status_justification_and_session() {
        let call = serde_json::json!({"connection_id":3,"session_id":42,"tool":"fetch_inventory","status":"outcome_unknown","justification":"Inspect stock"});
        assert!(matches(&call, Some(3), "INSPECT", "all", ""));
        assert!(matches(&call, None, "42", "all", ""));
        assert!(matches(&call, None, "outcome_unknown", "all", ""));
        assert!(!matches(&call, Some(4), "", "all", ""));
        assert_eq!(tone("outcome_unknown"), "red");
        assert_ne!(tone("pending"), tone("succeeded"));
    }
}
