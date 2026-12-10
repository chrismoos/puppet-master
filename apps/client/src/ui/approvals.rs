use super::{
    shell::{plain, txt},
    state::{Action, Overlay, Request},
};
use crate::{App, Message};
use iced::{
    widget::{button, column, container, row, scrollable, space},
    Border, Element, Fill,
};
use serde_json::Value;

fn field<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}
fn label(status: &str) -> &str {
    match status {
        "pending" => "Waiting for you",
        "authorized" => "Approved, queued",
        "executing" => "Approved, running",
        "succeeded" => "Approved, succeeded",
        "failed" => "Approved, failed",
        "outcome_unknown" => "Approved, outcome unknown",
        "denied" => "Denied",
        "expired" => "Expired",
        "canceled" => "Canceled",
        _ => status,
    }
}
/// `.approvals-filters`: a 7px-rounded group of 29.5px buttons.
const FILTER_RADIUS: f32 = 7.0;
const FILTER_HEIGHT: f32 = 29.5;
/// `.approvals-empty`'s 18px top padding, and the 13px paragraph margin under its title.
const EMPTY_PADDING_TOP: f32 = 18.0;
const LIST_GAP: f32 = 6.0;
const EMPTY_TEXT_GAP: f32 = 13.0;

pub fn segment(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebRoute {
    Inbox,
    Detail(String),
}

#[cfg(any(test, target_arch = "wasm32"))]
pub fn web_route(fragment: &str) -> Option<WebRoute> {
    const MAX_ID_LENGTH: usize = 128;
    let path = fragment.split('?').next()?;
    if path == "#/approvals" {
        return Some(WebRoute::Inbox);
    }
    let id = path.strip_prefix("#/approvals/")?;
    if id.contains('/') {
        return None;
    }
    if id.is_empty()
        || id.len() > MAX_ID_LENGTH
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
    {
        Some(WebRoute::Inbox)
    } else {
        Some(WebRoute::Detail(id.to_owned()))
    }
}

impl App {
    pub fn open_web_approvals(&mut self, route: WebRoute) {
        self.ui.route = super::state::Route::Approvals;
        self.ui.focus = false;
        self.ui.overlay = None;
        self.activate_visible();
        if let WebRoute::Detail(id) = route {
            self.open_approval(id);
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn approvals_location(&self) -> Option<WebRoute> {
        (self.ui.route == super::state::Route::Approvals).then(|| match &self.ui.overlay {
            Some(Overlay::Approval(id)) => WebRoute::Detail(id.clone()),
            _ => WebRoute::Inbox,
        })
    }

    #[cfg(target_arch = "wasm32")]
    pub fn sync_browser_approval_location(&self, previous: Option<WebRoute>) {
        let current = self.approvals_location();
        if previous == current || self.login {
            return;
        }
        let Some(window) = web_sys::window() else {
            return;
        };
        let (Ok(href), Ok(history)) = (window.location().href(), window.history()) else {
            return;
        };
        let Ok(mut url) = url::Url::parse(&href) else {
            return;
        };
        let fragment = match current {
            Some(WebRoute::Inbox) => Some("/approvals".to_owned()),
            Some(WebRoute::Detail(id)) => Some(format!("/approvals/{}", segment(&id))),
            None => self.session.map(|session| format!("/session/{session}")),
        };
        url.set_fragment(fragment.as_deref());
        let _ =
            history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(url.as_str()));
    }
}

pub enum DecisionFeedback {
    Confirmed { approve: bool, status: String },
    Unconfirmed(String),
}

impl DecisionFeedback {
    fn message(&self, latest_status: &str) -> String {
        match self {
            Self::Confirmed { approve, status } => {
                let status = if matches!(status.as_str(), "authorized" | "executing")
                    && matches!(
                        latest_status,
                        "succeeded" | "failed" | "outcome_unknown" | "expired" | "canceled"
                    ) {
                    latest_status
                } else {
                    status.as_str()
                };
                outcome(*approve, status)
            }
            Self::Unconfirmed(error) => {
                format!("The decision could not be confirmed: {error}. Refresh before retrying.")
            }
        }
    }
}

impl App {
    pub fn dismiss_approval_alert(&mut self, id: &str) {
        #[cfg(target_arch = "wasm32")]
        super::web_notifications::close_approval(id);
        self.ui.alerts.retain(|card| {
            !matches!(&card.subject, super::alerts::Subject::Approval(approval) if approval.id == id)
        });
    }

    pub fn update_approval_alerts(&mut self, data: &Value) {
        let Some(items) = data.as_array() else {
            return;
        };
        let pending: Vec<_> = items
            .iter()
            .filter(|item| field(item, "status") == "pending" && !field(item, "id").is_empty())
            .collect();
        let ids = pending
            .iter()
            .map(|item| field(item, "id").to_owned())
            .collect::<std::collections::HashSet<_>>();
        self.ui.alerts.retain(|card| {
            !matches!(&card.subject, super::alerts::Subject::Approval(approval) if !ids.contains(&approval.id))
        });
        let Some(previous) = self.ui.pending_approval_ids.replace(ids) else {
            return;
        };
        #[cfg(target_arch = "wasm32")]
        for id in previous.difference(self.ui.pending_approval_ids.as_ref().unwrap()) {
            super::web_notifications::close_approval(id);
        }
        let now = super::state::now();
        for item in pending.into_iter().rev() {
            let id = field(item, "id");
            if previous.contains(id)
                || matches!(&self.ui.overlay, Some(Overlay::Approval(open)) if open == id)
            {
                continue;
            }
            let project = item["project_name"]
                .as_str()
                .filter(|name| !name.is_empty())
                .unwrap_or("A session");
            let connection = item["connection_name"]
                .as_str()
                .filter(|name| !name.is_empty())
                .unwrap_or("a connection");
            let approval = super::alerts::Approval {
                id: id.into(),
                title: format!("{project}: connection approval requested"),
                body: format!("{} on {connection}", field(item, "tool")),
            };
            #[cfg(target_arch = "wasm32")]
            super::web_notifications::show_approval(&approval);
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            let posted = !self.ui.window_focused
                && super::os_notifications::show(
                    &approval.title,
                    &approval.body,
                    format!("approval:{}", approval.id),
                );
            #[cfg(not(any(target_os = "macos", target_os = "linux")))]
            let posted = false;
            // A system notification stands in for the in-app card and chime.
            if !posted {
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                super::alert_sound::chime();
                self.ui
                    .alerts
                    .insert(0, super::alerts::Card::approval(approval, now));
            }
        }
    }

    pub fn load_approvals(&mut self) {
        self.api(
            Request::Page("approvals".into()),
            "GET",
            "api/connection-approvals",
            None,
        );
    }
    /// Whether the open overlay, if any, is the approval the split sheet shows inline.
    pub fn approval_inline(&self) -> bool {
        self.ui.route == super::state::Route::Approvals
            && split(self)
            && matches!(self.ui.overlay, None | Some(Overlay::Approval(_)))
    }

    /// Selects the first listed approval when the split sheet shows none.
    pub fn select_first_approval(&mut self) {
        if self.ui.route != super::state::Route::Approvals
            || !split(self)
            || self.ui.overlay.is_some()
        {
            return;
        }
        if let Some(id) = self.listed_approval(|_, _| Some(0)) {
            self.open_approval(id);
        }
    }

    /// Moves the split sheet's selection one row up or down the list.
    pub fn step_approval(&mut self, forward: bool) {
        let current = match &self.ui.overlay {
            Some(Overlay::Approval(id)) => Some(id.clone()),
            _ => None,
        };
        let next = self.listed_approval(|ids, len| {
            let at = current
                .as_deref()
                .and_then(|current| ids.iter().position(|id| *id == current));
            match (at, forward) {
                (None, _) => Some(0),
                (Some(at), true) => (at + 1 < len).then_some(at + 1),
                (Some(at), false) => at.checked_sub(1),
            }
        });
        if let Some(id) = next.filter(|id| Some(id) != current.as_ref()) {
            self.open_approval(id);
        }
    }

    fn listed_approval(&self, pick: impl Fn(&[&str], usize) -> Option<usize>) -> Option<String> {
        let items = self.ui.pages.get("approvals")?.as_array()?;
        let ids: Vec<&str> = shown(items, filter(self))
            .into_iter()
            .map(|item| field(item, "id"))
            .filter(|id| !id.is_empty())
            .collect();
        let index = pick(&ids, ids.len())?;
        ids.get(index).map(|id| (*id).to_owned())
    }

    pub fn open_approval(&mut self, id: String) {
        let path = format!("api/connection-approvals/{}", segment(&id));
        self.api(Request::Page(format!("approval:{id}")), "GET", &path, None);
        self.ui.overlay = Some(Overlay::Approval(id));
    }
    pub fn decide_approval(&mut self, id: String, approve: bool) {
        if self
            .ui
            .requests
            .values()
            .any(|r| matches!(r, Request::Decision(other, _) if other == &id))
        {
            return;
        }
        let key = format!("approval:{id}");
        let Some(detail) = self.ui.pages.get(&key) else {
            return;
        };
        if field(detail, "status") != "pending" {
            return;
        }
        self.ui.approval_decisions.remove(&id);
        let path = format!("api/connection-calls/{}/decision", segment(&id));
        self.api(
            Request::Decision(id, approve),
            "POST",
            &path,
            Some(serde_json::json!({"approve": approve})),
        );
    }
}
const NARROW_WIDTH: f32 = 720.0;

fn status_tokens(status: &str) -> (&'static str, &'static str, &'static str) {
    match status {
        "pending" => ("warn-bg", "warn-line", "warn-text"),
        "authorized" | "executing" => ("info-bg", "info-line", "info-text"),
        "succeeded" => ("ok-bg", "ok-line", "ok-text"),
        "failed" | "outcome_unknown" => ("danger-bg", "danger-line", "danger-text"),
        _ => ("panel", "line", "muted"),
    }
}

fn display_name(value: &Value, name: &str, id: &str, noun: &str) -> String {
    value[name]
        .as_str()
        .filter(|name| !name.is_empty())
        .map_or_else(
            || {
                value[id]
                    .as_u64()
                    .map_or_else(|| noun.to_owned(), |id| format!("{noun} {id}"))
            },
            str::to_owned,
        )
}

/// `.approval-status` is 0.85em at weight 600 and never wraps.
const STATUS_SIZE: f32 = 13.0 * 0.85;
const STATUS_LINE: f32 = 1.5;
const STATUS_PADDING: [f32; 2] = [1.0, 9.0];
const ROW_PADDING: [f32; 2] = [9.0, 11.0];
const ROW_RADIUS: f32 = 8.0;
const LIST_WIDTH: f32 = 380.0;
const LIST_PADDING: f32 = 6.0;
const GROUP_PADDING: [f32; 2] = [10.0, 10.0];
const DETAIL_PADDING: [f32; 2] = [20.0, 26.0];
const FACT_LABEL_WIDTH: f32 = 110.0;
const FACT_GAP: f32 = 14.0;
const FACT_ROW_GAP: f32 = 4.0;
const FOOTER_PADDING: [f32; 2] = [11.0, 18.0];

/// Whether the sheet is wide enough to show the selected approval beside the list.
pub fn split(app: &App) -> bool {
    super::sheet::page_width(app) > NARROW_WIDTH
}

fn status_badge<'a>(app: &App, status: &str) -> Element<'a, Message> {
    let d = app.ui.design;
    let (background, border, text_color) = status_tokens(status);
    container(
        txt(d, label(status).to_owned(), STATUS_SIZE)
            .font(d.weight(iced::font::Weight::Semibold))
            .line_height(iced::widget::text::LineHeight::Relative(STATUS_LINE))
            .color(d.color_or(text_color, "text"))
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding(super::design::inside_border(STATUS_PADDING, 1.0))
    .style(move |_| container::Style {
        background: Some(d.color_or(background, "panel").into()),
        border: Border {
            color: d.color_or(border, "line"),
            radius: 999.0.into(),
            width: 1.0,
        },
        ..Default::default()
    })
    .into()
}

fn filter(app: &App) -> &str {
    app.ui
        .fields
        .get("approvals:filter")
        .map(String::as_str)
        .unwrap_or("all")
}

/// The approvals the list shows, waiting ones first and each group newest first.
pub(super) fn shown<'a>(items: &'a [Value], filter: &str) -> Vec<&'a Value> {
    let mut shown: Vec<_> = items
        .iter()
        .filter(|item| match filter {
            "pending" => field(item, "status") == "pending",
            "decided" => field(item, "status") != "pending",
            _ => true,
        })
        .collect();
    shown.sort_by(|a, b| {
        (field(b, "status") == "pending")
            .cmp(&(field(a, "status") == "pending"))
            .then_with(|| b["created_at"].as_i64().cmp(&a["created_at"].as_i64()))
            .then_with(|| field(a, "id").cmp(field(b, "id")))
    });
    shown
}

fn list_row<'a>(app: &'a App, item: &'a Value) -> Element<'a, Message> {
    let d = app.ui.design;
    let id = field(item, "id");
    let selected = matches!(&app.ui.overlay, Some(Overlay::Approval(open)) if open == id);
    let tool = txt(d, field(item, "tool"), 13.0)
        .font(d.weight(iced::font::Weight::Semibold))
        .color(d.color("bright"))
        .wrapping(iced::widget::text::Wrapping::None)
        .width(Fill);
    let context = txt(
        d,
        format!(
            "{} · {} · {}",
            display_name(item, "connection_name", "connection_id", "Connection"),
            display_name(item, "project_name", "project_id", "Project"),
            display_name(item, "session_name", "session_id", "Session"),
        ),
        12.0,
    )
    .color(d.color("muted"))
    .wrapping(iced::widget::text::Wrapping::None)
    .width(Fill);
    let mut second = row![container(context).width(Fill).clip(true)].spacing(8);
    if let Some(at) = item["created_at"].as_i64() {
        second = second.push(
            txt(
                d,
                super::format::relative(app.ui.now.saturating_sub(at)),
                12.0,
            )
            .color(d.color("muted")),
        );
    }
    let first = row![
        container(tool).width(Fill).clip(true),
        status_badge(app, field(item, "status"))
    ]
    .spacing(8)
    .align_y(iced::Center);
    super::controls::button(column![first, second].spacing(1))
        .padding(super::design::inside_border(ROW_PADDING, 1.0))
        .width(Fill)
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: if selected {
                    Some(d.color("selected-tint").into())
                } else if hovered {
                    Some(d.color_or("hover-tint", "panel-2").into())
                } else {
                    None
                },
                text_color: d.color("text"),
                border: Border {
                    color: if selected {
                        d.color("blue").scale_alpha(SELECTED_LINE_ALPHA)
                    } else {
                        iced::Color::TRANSPARENT
                    },
                    radius: ROW_RADIUS.into(),
                    width: 1.0,
                },
                ..Default::default()
            }
        })
        .on_press(Message::Ui(Action::Approval(id.to_owned())))
        .into()
}
const SELECTED_LINE_ALPHA: f32 = 0.4;

fn group_label<'a>(app: &App, text: &'a str) -> Element<'a, Message> {
    let d = app.ui.design;
    container(
        txt(d, text.to_uppercase(), 11.0)
            .font(d.weight(iced::font::Weight::Semibold))
            .color(d.color("dim")),
    )
    .padding(iced::Padding {
        top: GROUP_PADDING[0],
        right: GROUP_PADDING[1],
        bottom: 6.0,
        left: GROUP_PADDING[1],
    })
    .into()
}

fn filters(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let current = filter(app);
    let mut filters = row![].spacing(0);
    let choices = [
        ("all", "All"),
        ("pending", "Waiting"),
        ("decided", "Decided"),
    ];
    for (index, (key, title)) in choices.into_iter().enumerate() {
        let on = key == current;
        if index > 0 {
            filters = filters.push(
                container(iced::widget::space::horizontal())
                    .width(1)
                    .height(FILTER_HEIGHT)
                    .style(move |_| d.surface("line")),
            );
        }
        filters = filters.push(
            super::controls::button(
                txt(d, title, 13.0)
                    .font(if on {
                        d.weight(iced::font::Weight::Semibold)
                    } else {
                        d.font()
                    })
                    .line_height(iced::widget::text::LineHeight::Relative(1.5)),
            )
            .padding([5, 12])
            .style(move |_, _| iced::widget::button::Style {
                background: on.then(|| d.color("selected-tint").into()),
                text_color: d.color(if on { "bright" } else { "muted" }),
                ..Default::default()
            })
            .on_press(Message::Ui(Action::Field(
                "approvals:filter".into(),
                key.into(),
            ))),
        );
    }
    container(filters)
        .padding(1)
        .clip(true)
        .style(move |_| container::Style {
            border: iced::Border {
                color: d.color("line"),
                width: 1.0,
                radius: FILTER_RADIUS.into(),
            },
            ..Default::default()
        })
        .into()
}

fn list(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let current = filter(app);
    let items = app.ui.pages.get("approvals").and_then(Value::as_array);
    let mut page = column![].width(Fill);
    if !split(app) {
        page = page.push(container(filters(app)).padding(GROUP_PADDING));
    }
    if let Some(error) = app.ui.fields.get("page-error:approvals") {
        page = page.push(
            container(
                row![
                    txt(d, error, 13.0).color(d.color("red")).width(Fill),
                    plain(d, "Retry", Action::RefreshApprovals)
                ]
                .spacing(8),
            )
            .padding(GROUP_PADDING),
        );
    }
    let Some(items) = items else {
        if !app.ui.fields.contains_key("page-error:approvals") {
            page = page.push(
                container(txt(d, "Loading approvals…", 13.0).color(d.color("muted")))
                    .padding(GROUP_PADDING),
            );
        }
        return page.into();
    };
    let shown = shown(items, current);
    if shown.is_empty() {
        return page
            .push(
                container(
                    column![
                        txt(
                            d,
                            if current == "pending" {
                                "Nothing is waiting for you"
                            } else {
                                "No approvals yet"
                            },
                            13.0,
                        )
                        .font(d.weight(iced::font::Weight::Semibold))
                        .color(d.color("bright")),
                        txt(
                            d,
                            "When an agent calls a connection tool whose policy requires approval, it appears here and on your registered devices.",
                            13.0,
                        )
                        .color(d.color("muted")),
                    ]
                    .spacing(EMPTY_TEXT_GAP),
                )
                .padding(iced::Padding {
                    top: EMPTY_PADDING_TOP,
                    right: GROUP_PADDING[1],
                    bottom: 0.0,
                    left: GROUP_PADDING[1],
                }),
            )
            .into();
    }
    let grouped = current == "all";
    let mut waiting_shown = false;
    let mut decided_shown = false;
    for item in shown {
        let pending = field(item, "status") == "pending";
        if grouped && pending && !waiting_shown {
            page = page.push(group_label(app, "Waiting for you"));
            waiting_shown = true;
        }
        if grouped && !pending && !decided_shown {
            page = page.push(group_label(app, "Decided"));
            decided_shown = true;
        }
        page = page.push(list_row(app, item));
    }
    page.spacing(LIST_GAP).into()
}

fn detail_pane(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let Some(Overlay::Approval(id)) = &app.ui.overlay else {
        return container(
            txt(d, "Select an approval to see its details.", 13.0).color(d.color("muted")),
        )
        .center(Fill)
        .into();
    };
    let (body, footer) = detail_parts(app, id);
    let corner = super::sheet::corner(app);
    let mut pane = column![super::scroll_fade::fade(
        &app.ui.scroll_fade,
        "approval-detail",
        scrollable(container(body).padding(DETAIL_PADDING).width(Fill)),
    )
    .height(Fill)]
    .width(Fill)
    .height(Fill);
    if let Some(footer) = footer {
        pane = pane
            .push(
                container(space::horizontal())
                    .width(Fill)
                    .height(1)
                    .style(move |_| d.surface("line")),
            )
            .push(
                container(footer)
                    .padding(FOOTER_PADDING)
                    .width(Fill)
                    .style(move |_| container::Style {
                        border: Border {
                            radius: iced::border::bottom_right(corner),
                            ..Default::default()
                        },
                        ..d.surface("panel")
                    }),
            );
    }
    pane.into()
}

pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let note = app
        .ui
        .pages
        .get("approvals")
        .and_then(Value::as_array)
        .map(|items| {
            match items
                .iter()
                .filter(|item| field(item, "status") == "pending")
                .count()
            {
                0 => "Nothing waiting".to_owned(),
                waiting => format!("{waiting} waiting"),
            }
        });
    let wide = split(app);
    let corner = super::sheet::corner(app);
    let list = super::scroll_fade::fade(
        &app.ui.scroll_fade,
        "approvals",
        scrollable(container(list(app)).padding(LIST_PADDING).width(Fill)),
    )
    .height(Fill);
    let body: Element<'_, Message> = if wide {
        row![
            container(list)
                .width(LIST_WIDTH)
                .height(Fill)
                .style(move |_| container::Style {
                    border: Border {
                        radius: iced::border::bottom_left(corner),
                        ..Default::default()
                    },
                    ..d.surface("panel")
                }),
            container(space::vertical())
                .width(1)
                .height(Fill)
                .style(move |_| d.surface("line")),
            detail_pane(app),
        ]
        .height(Fill)
        .into()
    } else {
        list.into()
    };
    super::sheet::layer(
        app,
        super::sheet::bar(app, "Approvals", note, wide.then(|| filters(app))),
        body,
    )
}
const MS_PER_SECOND: i64 = 1_000;

fn decision_facts(value: &Value, now: i64) -> Vec<(&'static str, String)> {
    let mut facts = Vec::new();
    if let Some(ms) = value["created_at"].as_i64() {
        facts.push(("Requested", super::format::timestamp(ms)));
    }
    if field(value, "status") == "pending" {
        if let Some(ms) = value["expires_at"].as_i64() {
            let remaining = ms.saturating_sub(now);
            let time = if remaining <= 0 {
                "now".into()
            } else {
                format!(
                    "in {}",
                    super::format::ago(remaining.saturating_add(MS_PER_SECOND - 1))
                )
            };
            facts.push((
                "Expires",
                format!("{time} ({})", super::format::timestamp(ms)),
            ));
        }
    }
    for (label, key) in [
        ("Decided by", "decided_by"),
        ("Tool access", "tool_access"),
        ("Tool description", "tool_description"),
    ] {
        let text = field(value, key);
        if !text.is_empty() {
            facts.push((label, text.to_owned()));
        }
    }
    if let Some(revision) = value["connection_revision"].as_u64() {
        facts.push(("Revision", revision.to_string()));
    }
    facts
}

fn decision_labels(busy: Option<bool>) -> (&'static str, &'static str) {
    match busy {
        Some(false) => ("Rejecting…", "Approve and execute"),
        Some(true) => ("Reject", "Approving…"),
        None => ("Reject", "Approve and execute"),
    }
}

/// The approval's facts and arguments, and its decision buttons while it waits.
fn detail_parts<'a>(
    app: &'a App,
    id: &str,
) -> (Element<'a, Message>, Option<Element<'a, Message>>) {
    let d = app.ui.design;
    let key = format!("approval:{id}");
    let mut body = column![].spacing(12).width(Fill);
    let mut footer = None;
    if let Some(error) = app.ui.fields.get(&format!("page-error:{key}")) {
        body = body.push(
            row![
                txt(d, error, 13.0).color(d.color("red")).width(Fill),
                plain(d, "Retry", Action::Approval(id.to_owned()))
            ]
            .spacing(8),
        );
    }
    if let Some(value) = app.ui.pages.get(&key) {
        body = body
            .push(row![status_badge(app, field(value, "status"))])
            .push(
                txt(d, field(value, "tool"), 18.0)
                    .font(d.weight(iced::font::Weight::Semibold))
                    .color(d.color("bright")),
            )
            .push(
                column![
                    txt(d, "Agent's justification", 11.0).color(d.color("muted")),
                    txt(d, field(value, "justification"), 13.0),
                ]
                .spacing(2),
            );
        let fact = |name: &'static str, value: Element<'a, Message>| -> Element<'a, Message> {
            row![
                txt(d, name, 12.0)
                    .color(d.color("muted"))
                    .width(FACT_LABEL_WIDTH),
                value
            ]
            .spacing(FACT_GAP)
            .align_y(iced::Center)
            .into()
        };
        let mut facts = column![].spacing(FACT_ROW_GAP);
        if let Some(session) = value["session_id"].as_u64() {
            let name = field(value, "session_name");
            facts = facts.push(fact(
                "Session",
                super::controls::button(
                    txt(
                        d,
                        if name.is_empty() {
                            format!("Session {session}")
                        } else {
                            name.to_owned()
                        },
                        12.0,
                    )
                    .color(d.color("blue")),
                )
                .padding(0)
                .style(|_, _| button::Style::default())
                .on_press(Message::Ui(Action::ApprovalSession(session)))
                .into(),
            ));
        }
        for (name, key) in [
            ("Project", "project_name"),
            ("Connection", "connection_name"),
            ("Endpoint", "connection_endpoint"),
        ] {
            facts = facts.push(fact(name, txt(d, field(value, key), 12.0).into()));
        }
        for (name, value) in decision_facts(value, app.ui.now) {
            facts = facts.push(fact(name, txt(d, value, 12.0).into()));
        }
        body = body.push(container(facts).padding(iced::Padding::ZERO.bottom(FACT_ROW_GAP)));
        let note = if field(value, "arguments_path").is_empty() {
            "Approving executes the captured arguments once."
        } else {
            "The controller captured these arguments from the agent’s file when it submitted the call."
        };
        body = body
            .push(
                column![
                    txt(d, "Exact arguments", 13.0)
                        .font(d.weight(iced::font::Weight::Medium))
                        .color(d.color("bright")),
                    txt(d, note, 12.0).color(d.color("muted")),
                ]
                .spacing(2),
            )
            .push(super::connection_calls::arguments_view(app, id, value));
        if field(value, "status") == "pending" {
            for (key, warning) in [
                (
                    "connection_active",
                    "The connection is disabled, so an approval will fail.",
                ),
                (
                    "connection_current",
                    "The connection changed after this request, so an approval will fail.",
                ),
                (
                    "session_live",
                    "The requesting session has ended, so an approval will fail.",
                ),
            ] {
                if value.get(key).and_then(Value::as_bool) == Some(false) {
                    body = body.push(txt(d, warning, 12.0).color(d.color("amber")));
                }
            }
            let busy = app.ui.requests.values().find_map(|request| match request {
                Request::Decision(other, approve) if other == id => Some(*approve),
                _ => None,
            });
            let (reject, approve) = decision_labels(busy);
            footer = Some(
                container(
                    row![
                        super::forms::action(
                            app,
                            reject,
                            Action::DecideApproval(id.into(), false),
                            busy.is_some()
                        ),
                        super::forms::action_tone(
                            app,
                            approve,
                            Action::DecideApproval(id.into(), true),
                            busy.is_some(),
                            super::forms::Tone::Primary
                        ),
                    ]
                    .spacing(10),
                )
                .width(Fill)
                .align_x(iced::Right),
            );
        }
        let execution_error = field(value, "error");
        if !execution_error.is_empty() {
            body = body.push(txt(d, execution_error, 13.0).color(d.color("red")));
        }
        if let Some(result) = value.get("result").filter(|v| !v.is_null()) {
            body = body.push(txt(d, "Result", 13.0)).push(txt(
                d,
                serde_json::to_string_pretty(result).unwrap_or_default(),
                12.0,
            ));
        }
    } else if !app.ui.fields.contains_key(&format!("page-error:{key}")) {
        body = body.push(txt(d, "Loading approval…", 13.0));
    }
    if let Some(feedback) = app.ui.approval_decisions.get(id) {
        let status = app
            .ui
            .pages
            .get(&key)
            .map_or("", |value| field(value, "status"));
        body = body.push(txt(d, feedback.message(status), 13.0));
    }
    (body.into(), footer.map(Element::from))
}

pub fn detail<'a>(app: &'a App, id: &str) -> Element<'a, Message> {
    let (body, footer) = detail_parts(app, id);
    const MODAL_HEIGHT: f32 = 700.0;
    const HEADER_AND_MARGIN: f32 = 130.0;
    const FOOTER_HEIGHT: f32 = 54.0;
    let reserved = HEADER_AND_MARGIN + if footer.is_some() { FOOTER_HEIGHT } else { 0.0 };
    let content_height = (app.ui.viewport.height.min(MODAL_HEIGHT) - reserved).max(48.0);
    let mut detail = column![container(
        super::scroll_fade::fade(&app.ui.scroll_fade, "approval-detail", scrollable(body))
            .width(Fill)
    )
    .max_height(content_height),]
    .spacing(12)
    .width(Fill);
    if let Some(footer) = footer {
        detail = detail.push(iced::widget::rule::horizontal(1)).push(footer);
    }
    detail.into()
}
pub fn outcome(approve: bool, status: &str) -> String {
    match (approve, status) {
        (false, "denied") => "Denied. The tool was not invoked.".into(),
        (false, _) => format!(
            "Not denied: this approval was already {}.",
            label(status).to_lowercase()
        ),
        (true, "authorized" | "executing") => {
            "Approved. Running once with the arguments shown.".into()
        }
        (true, "succeeded") => "Approved. The call succeeded.".into(),
        (true, "failed") => "Approved, but the call failed.".into(),
        (true, "outcome_unknown") => {
            "Approved, but the outcome is unknown. Check the service before retrying.".into()
        }
        (true, _) => format!(
            "Not approved: this approval was already {}.",
            label(status).to_lowercase()
        ),
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn approval_routes_validate_ids_and_reject_extra_path_segments() {
        use super::{web_route, WebRoute};
        assert_eq!(web_route("#/approvals"), Some(WebRoute::Inbox));
        assert_eq!(
            web_route("#/approvals/example-1_2?ref=inbox"),
            Some(WebRoute::Detail("example-1_2".into()))
        );
        assert_eq!(web_route("#/approvals/%2e%2e"), Some(WebRoute::Inbox));
        assert_eq!(web_route("#/approvals/example/extra"), None);
        assert_eq!(web_route("#/session/5"), None);
    }

    #[test]
    fn decision_feedback_advances_when_refetched_execution_settles() {
        let feedback = super::DecisionFeedback::Confirmed {
            approve: true,
            status: "authorized".into(),
        };
        assert_eq!(
            feedback.message("pending"),
            "Approved. Running once with the arguments shown."
        );
        assert_eq!(
            feedback.message("succeeded"),
            "Approved. The call succeeded."
        );
        assert_eq!(feedback.message("failed"), "Approved, but the call failed.");
        assert!(feedback
            .message("outcome_unknown")
            .contains("Check the service before retrying"));
    }

    #[test]
    fn the_requested_decision_gets_its_own_busy_label() {
        assert_eq!(
            super::decision_labels(None),
            ("Reject", "Approve and execute")
        );
        assert_eq!(
            super::decision_labels(Some(false)),
            ("Rejecting…", "Approve and execute")
        );
        assert_eq!(super::decision_labels(Some(true)), ("Reject", "Approving…"));
    }

    #[test]
    fn approval_rows_keep_fallback_names_and_distinguish_decision_states() {
        let value = serde_json::json!({"connection_id":3,"connection_name":"","session_id":8,"session_name":"Review fixture"});
        assert_eq!(
            super::display_name(&value, "connection_name", "connection_id", "Connection"),
            "Connection 3"
        );
        assert_eq!(
            super::display_name(&value, "session_name", "session_id", "Session"),
            "Review fixture"
        );
        assert_eq!(
            super::status_tokens("pending"),
            ("warn-bg", "warn-line", "warn-text")
        );
        assert_eq!(
            super::status_tokens("outcome_unknown"),
            ("danger-bg", "danger-line", "danger-text")
        );
        assert_eq!(super::status_tokens("denied"), ("panel", "line", "muted"));
    }

    #[test]
    fn decisions_report_controller_outcomes_without_claiming_success() {
        assert_eq!(
            super::outcome(true, "outcome_unknown"),
            "Approved, but the outcome is unknown. Check the service before retrying."
        );
        assert_eq!(
            super::outcome(true, "expired"),
            "Not approved: this approval was already expired."
        );
        assert_eq!(
            super::outcome(false, "denied"),
            "Denied. The tool was not invoked."
        );
        assert_eq!(super::segment("a/b ?"), "a%2Fb%20%3F");
    }
}

#[cfg(test)]
mod alert_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn approval_facts_show_expiration_only_while_pending_and_identify_decisions() {
        let pending =
            json!({"status":"pending","created_at":1000,"expires_at":2000,"connection_revision":3});
        let facts = decision_facts(&pending, 1_001);
        assert!(facts
            .iter()
            .any(|(name, value)| *name == "Expires" && value.starts_with("in 1s")));
        assert!(decision_facts(&pending, 2_000)
            .iter()
            .any(|(name, value)| *name == "Expires" && value.starts_with("now")));
        assert!(facts.contains(&("Revision", "3".into())));
        let done = json!({"status":"denied","expires_at":2000,"decided_by":"owner"});
        let facts = decision_facts(&done, 2_000);
        assert_eq!(facts, vec![("Decided by", "owner".into())]);
    }

    #[test]
    fn approval_session_link_looks_up_an_ended_session_missing_from_the_snapshot() {
        let mut app = App::boot().0;
        app.online = true;
        app.ui.route = super::super::state::Route::Approvals;
        app.ui.overlay = Some(Overlay::Approval("fixture".into()));

        let _ = app.ui_update(Action::ApprovalSession(42));

        assert_eq!(app.session, Some(42));
        assert_eq!(app.ui.route, super::super::state::Route::Sessions);
        assert!(app.ui.overlay.is_none());
        assert!(app.active_session_lookup.is_some());
    }

    fn deliver(app: &mut App, items: Value) {
        app.load_approvals();
        let id = app.ui.latest["approvals"];
        app.api_result(id, Ok(std::sync::Arc::new(items)));
    }

    #[test]
    fn approval_alerts_seed_silently_and_only_raise_new_pending_requests() {
        let (mut app, _) = App::boot();
        deliver(&mut app, json!([{"id":"old","status":"pending"}]));
        assert!(app.ui.alerts.is_empty());
        let items = json!([
            {"id":"new","status":"pending","tool":"read","connection_name":"fixture"},
            {"id":"old","status":"pending"}
        ]);
        deliver(&mut app, items.clone());
        deliver(&mut app, items.clone());
        let [card] = app.ui.alerts.as_slice() else {
            panic!("expected one fresh alert");
        };
        let super::super::alerts::Subject::Approval(approval) = &card.subject else {
            panic!("expected approval");
        };
        assert_eq!(approval.id, "new");
        assert_eq!(approval.body, "read on fixture");
        deliver(&mut app, json!([{"id":"new","status":"denied"}]));
        assert!(app.ui.alerts.is_empty());
    }
}
