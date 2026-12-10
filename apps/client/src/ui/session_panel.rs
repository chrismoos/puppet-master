//! The session's connection panel beside its panes: the calls its agent is
//! waiting on, each as an approval card to approve or deny in place.

use super::cx::{self, Tone};
use super::design::{self, Design};
use super::shell::txt;
use super::state::{Action, Route};
use crate::{App, Message};
use iced::widget::{column, container, row, scrollable, space, Column};
use iced::{Border, Element, Fill};
use serde_json::Value;

/// The panel's width before anyone resizes it, and the range a drag keeps.
pub const DEFAULT_WIDTH: f32 = 440.0;
const MIN_WIDTH: f32 = 360.0;
const MAX_WIDTH: f32 = 960.0;
const WIDTH_FILE: &str = "client-connection-panel-width";
const WIDTH_KEY: &str = "pm.connectionPanelWidth";
/// `.cx-panel-resizer` reaches 4px into the panel, and its hover line is 2px.
const HANDLE_REACH: f32 = 4.0;
const HANDLE_LINE: f32 = 2.0;
const HEAD_PADDING: [f32; 2] = [10.0, 14.0];
const HEAD_TITLE_SIZE: f32 = 14.0;
const CARD_MARGIN: f32 = 14.0;
const CARD_PADDING: [f32; 2] = [12.0, 14.0];
const WHO_SIZE: f32 = 12.0;
const SMALL_SIZE: f32 = 11.0;
const TOOL_SIZE: f32 = 14.0;
const TOOL_GAP: f32 = 8.0;
const TOOL_MARGIN: f32 = 2.0;
const PARAGRAPH_MARGIN: f32 = 4.0;
const WHY_MARGIN: f32 = 8.0;
const LABEL_GAP: f32 = 4.0;
const PRE_SIZE: f32 = 12.0;
const PRE_PADDING: [f32; 2] = [9.0, 11.0];
const ACTIONS_MARGIN: f32 = 10.0;
const ACTIONS_GAP: f32 = 6.0;
const LINE: f32 = 1.5;
/// `--radius-item`'s fallback.
const RADIUS_ITEM: f32 = 3.0;

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn dismissed_key(call: &str) -> String {
    format!("session-panel:dismissed:{call}")
}

/// The calls `session` waits on that nobody has closed the panel over.
pub fn pending_calls(app: &App, session: u64) -> Vec<&Value> {
    app.ui
        .pages
        .get("connection-calls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|call| {
            call["session_id"].as_u64() == Some(session)
                && text(call, "status") == "pending"
                && !app.ui.expanded.contains(&dismissed_key(text(call, "id")))
        })
        .collect()
}

/// The keys Close records, one per call it hides.
pub fn dismiss_keys(app: &App, session: u64) -> Vec<String> {
    pending_calls(app, session)
        .into_iter()
        .map(|call| dismissed_key(text(call, "id")))
        .collect()
}

pub fn normalize(width: f32) -> f32 {
    if width.is_finite() {
        width.round().clamp(MIN_WIDTH, MAX_WIDTH)
    } else {
        DEFAULT_WIDTH
    }
}

pub fn load() -> f32 {
    normalize(
        super::local_preferences::read(WIDTH_FILE, WIDTH_KEY)
            .and_then(|width| width.trim().parse().ok())
            .unwrap_or(DEFAULT_WIDTH),
    )
}

pub fn save(width: f32) {
    super::local_preferences::write(WIDTH_FILE, WIDTH_KEY, &normalize(width).to_string());
}

/// The panel framed at its width, with the resize handle over its left edge.
fn framed<'a>(app: &'a App, body: Element<'a, Message>) -> Element<'a, Message> {
    let d = app.ui.design;
    let hot = app.ui.panel_handle_hot || app.panel_resizing;
    let edge = container(space::vertical())
        .width(1)
        .height(Fill)
        .style(move |_| d.surface("line"));
    let handle = iced::widget::mouse_area(
        container(
            container(space::vertical())
                .width(HANDLE_LINE)
                .height(Fill)
                .style(move |_| container::Style {
                    background: hot.then(|| d.color("blue").into()),
                    ..Default::default()
                }),
        )
        .width(HANDLE_REACH)
        .height(Fill),
    )
    .interaction(iced::mouse::Interaction::ResizingHorizontally)
    .on_enter(Message::PanelHandleHot(true))
    .on_exit(Message::PanelHandleHot(false))
    .on_press(Message::BeginPanelResize);
    iced::widget::stack![
        row![
            edge,
            container(body)
                .width(app.ui.session_panel_width - 1.0)
                .height(Fill)
                .style(move |_| d.surface("bg")),
        ],
        handle,
    ]
    .into()
}

/// A connection the session's agent seeded or proposed a policy for, until
/// it is active with nothing to review or someone closes the panel over it.
pub fn setup_connection(app: &App, session: u64) -> Option<&Value> {
    app.ui
        .pages
        .get("connections")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|connection| {
            let proposal = &connection["policy_proposal"];
            let ours = connection["created_by_session"].as_u64() == Some(session)
                || proposal["session_id"].as_u64() == Some(session);
            let open = connection["active"].as_bool() != Some(true) || !proposal.is_null();
            ours && open && !app.ui.expanded.contains(&setup_key(session, connection))
        })
}

/// What Close records for a setup, so a new proposal on it shows again.
pub fn setup_key(session: u64, connection: &Value) -> String {
    let stage = connection["policy_proposal"]["id"]
        .as_u64()
        .map_or_else(|| "setup".to_owned(), |id| id.to_string());
    format!("session-panel:setup:{session}:{}:{stage}", connection["id"])
}

impl App {
    /// Keeps the panel's data current: each waiting call's full record, which
    /// carries its arguments, and the editor draft for a setup it shows.
    pub fn sync_session_panel(&mut self) {
        let Some(session) = self.session else {
            return;
        };
        if let Some(id) = setup_connection(self, session).and_then(|value| value["id"].as_u64()) {
            let key = format!("connection:{id}");
            if !self.ui.pages.contains_key(&key) {
                if !self.ui.requests.values().any(
                    |request| matches!(request, super::state::Request::Page(page) if page == &key),
                ) {
                    self.api(
                        super::state::Request::Page(key.clone()),
                        "GET",
                        &format!("api/connections/{id}"),
                        None,
                    );
                }
            } else if self.ui.connection_editor.id != Some(id)
                && !matches!(
                    self.ui.overlay,
                    Some(super::state::Overlay::ConnectionEditor)
                )
            {
                self.connection_editor_edit(super::connection_editor::Edit::Load(id));
            }
        }
        let missing: Vec<String> = pending_calls(self, session)
            .into_iter()
            .map(|call| text(call, "id").to_owned())
            .filter(|id| !self.ui.pages.contains_key(&format!("connection-call:{id}")))
            .collect();
        for id in missing {
            self.load_connection_call(&id);
        }
    }
}

/// The panel for the selected session, when it has anything to show.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    if app.ui.route != Route::Sessions && !app.ui.route.is_sheet() {
        return None;
    }
    let session = app.session?;
    let pending = pending_calls(app, session);
    let setup = setup_connection(app, session).filter(|value| {
        value["id"].as_u64().is_some() && value["id"].as_u64() == app.ui.connection_editor.id
    });
    if pending.is_empty() && setup.is_none() {
        return None;
    }
    let d = app.ui.design;
    if let Some(connection) = setup {
        let dismiss = Message::Ui(Action::DismissSessionSetup(setup_key(session, connection)));
        let mut body =
            column![container(super::connection_editor::panel(app, dismiss)).height(Fill)];
        if !pending.is_empty() {
            body = body.push(
                Column::with_children(pending.into_iter().map(|call| card(app, call)))
                    .spacing(CARD_MARGIN)
                    .padding(CARD_MARGIN),
            );
        }
        return Some(framed(app, body.into()));
    }
    let head = container(
        row![
            txt(d, "Approvals requested", HEAD_TITLE_SIZE)
                .font(d.weight(iced::font::Weight::Bold))
                .line_height(iced::widget::text::LineHeight::Relative(LINE))
                .color(d.color("bright")),
            space::horizontal(),
            super::shell::btn(
                d,
                "Close",
                Some(Message::Ui(Action::DismissSessionPanel(session))),
                false
            ),
        ]
        .spacing(TOOL_GAP)
        .align_y(iced::Center),
    )
    .padding(iced::Padding {
        top: HEAD_PADDING[0],
        right: HEAD_PADDING[1],
        bottom: HEAD_PADDING[0],
        left: HEAD_PADDING[1],
    })
    .width(Fill)
    .style(move |_| container::Style {
        background: Some(d.color("panel").into()),
        border: Border::default(),
        ..Default::default()
    });
    let rule = container(space::horizontal())
        .width(Fill)
        .height(1)
        .style(move |_| d.surface("line"));
    let cards = Column::with_children(pending.into_iter().map(|call| card(app, call)))
        .spacing(CARD_MARGIN)
        .padding(CARD_MARGIN);
    let body = column![
        container(column![head]).height(iced::Shrink),
        rule,
        super::scroll_fade::fade(&app.ui.scroll_fade, "session-panel", scrollable(cards))
            .height(Fill),
    ];
    Some(framed(app, body.into()))
}

fn card<'a>(app: &'a App, call: &'a Value) -> Element<'a, Message> {
    let d = app.ui.design;
    let id = text(call, "id").to_owned();
    let session_id = call["session_id"].as_u64().unwrap_or_default();
    let session = match app.sessions.get(&session_id) {
        Some(session) => format!("#{session_id} {}", crate::session_name(session)),
        None => format!("#{session_id}"),
    };
    let connection = app
        .ui
        .pages
        .get("connections")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|value| value["id"] == call["connection_id"]);
    let access = connection.map(|value| {
        value["config"]["rules"][text(call, "tool")]["access"]
            .as_str()
            .unwrap_or("unknown")
    });
    let created = call["created_at"].as_i64().unwrap_or_default();
    let head = row![
        row![
            txt(d, session, WHO_SIZE)
                .font(d.weight(iced::font::Weight::Semibold))
                .line_height(iced::widget::text::LineHeight::Relative(LINE))
                .color(d.color("text")),
            txt(d, " asks to run", WHO_SIZE)
                .line_height(iced::widget::text::LineHeight::Relative(LINE))
                .color(d.color("muted")),
        ],
        space::horizontal(),
        txt(
            d,
            format!("{} ago", super::format::ago(app.ui.now - created)),
            SMALL_SIZE
        )
        .line_height(iced::widget::text::LineHeight::Relative(LINE))
        .color(d.color("muted")),
    ]
    .align_y(iced::Bottom);
    let mut tool = row![txt(d, text(call, "tool").to_owned(), TOOL_SIZE)
        .font(d.weight(iced::font::Weight::Bold))
        .line_height(iced::widget::text::LineHeight::Relative(LINE))
        .color(d.color("bright"))]
    .spacing(TOOL_GAP)
    .align_y(iced::Center);
    if let Some(access) = access {
        let (label, tone) = match access {
            "read" => ("Read", Tone::Muted),
            "write" => ("Write", Tone::Pending),
            _ => ("Unclassified", Tone::Muted),
        };
        tool = tool.push(cx::badge(d, label, tone));
    }
    let place = match connection {
        Some(value) => format!(
            "{} · {}",
            text(&value["config"], "name"),
            text(&value["config"], "endpoint")
        ),
        None => format!("Connection {}", call["connection_id"]),
    };
    let mut body = column![
        head,
        container(tool).padding([TOOL_MARGIN, 0.0]),
        container(
            txt(d, place, SMALL_SIZE)
                .line_height(iced::widget::text::LineHeight::Relative(LINE))
                .color(d.color("muted"))
        )
        .padding([PARAGRAPH_MARGIN - TOOL_MARGIN, 0.0]),
    ];
    let justification = text(call, "justification");
    if !justification.is_empty() {
        body = body.push(
            container(
                txt(d, justification.to_owned(), d.px("base-font-size"))
                    .line_height(iced::widget::text::LineHeight::Relative(LINE))
                    .color(d.color("bright")),
            )
            .padding(iced::Padding {
                top: WHY_MARGIN - PARAGRAPH_MARGIN + TOOL_MARGIN,
                ..Default::default()
            }),
        );
    }
    body = body.push(
        container(
            column![
                txt(d, "Exact arguments", SMALL_SIZE)
                    .line_height(iced::widget::text::LineHeight::Relative(LINE))
                    .color(d.color("muted")),
                pre(
                    d,
                    super::connection_calls::arguments_text(
                        app.ui
                            .pages
                            .get(&format!("connection-call:{id}"))
                            .unwrap_or(call),
                        false
                    )
                ),
            ]
            .spacing(LABEL_GAP),
        )
        .padding(iced::Padding {
            top: if justification.is_empty() {
                WHY_MARGIN - TOOL_MARGIN
            } else {
                WHY_MARGIN
            },
            ..Default::default()
        }),
    );
    let busy = app.ui.requests.values().any(
        |request| matches!(request, super::state::Request::Decision(other, _) if other == &id),
    );
    body = body.push(
        container(
            row![
                super::shell::btn(
                    d,
                    "Approve and execute",
                    (!busy).then(|| Message::Ui(Action::DecideApproval(id.clone(), true))),
                    true,
                ),
                super::shell::btn_quiet(
                    d,
                    "Deny",
                    (!busy).then(|| Message::Ui(Action::DecideApproval(id.clone(), false))),
                ),
            ]
            .spacing(ACTIONS_GAP),
        )
        .padding(iced::Padding {
            top: ACTIONS_MARGIN,
            ..Default::default()
        }),
    );
    container(body)
        .padding(design::inside_border(CARD_PADDING, 1.0))
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(d.color("panel").into()),
            border: Border {
                color: d.color_or("card-line", "line"),
                width: 1.0,
                radius: d.px("radius-block").into(),
            },
            ..Default::default()
        })
        .into()
}

/// `.cx pre`: monospace on the third panel tint, with a soft hairline.
fn pre<'a>(d: Design, value: String) -> Element<'a, Message> {
    container(
        txt(d, value, PRE_SIZE)
            .font(design::MONO)
            .line_height(iced::widget::text::LineHeight::Relative(LINE))
            .color(d.color("text")),
    )
    .padding(design::inside_border(PRE_PADDING, 1.0))
    .width(Fill)
    .style(move |_| container::Style {
        background: Some(d.color("panel-3").into()),
        border: Border {
            color: d.color("line-soft"),
            width: 1.0,
            radius: RADIUS_ITEM.into(),
        },
        ..Default::default()
    })
    .into()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use crate::App;
    use serde_json::json;

    #[test]
    fn panel_widths_stay_in_the_dashboards_range() {
        assert_eq!(super::normalize(200.0), 360.0);
        assert_eq!(super::normalize(580.4), 580.0);
        assert_eq!(super::normalize(2000.0), 960.0);
        assert_eq!(super::normalize(f32::NAN), super::DEFAULT_WIDTH);
    }

    #[test]
    fn the_panel_lists_the_sessions_waiting_calls_until_closed() {
        let (mut app, _) = App::boot();
        app.session = Some(3);
        app.ui.pages.insert(
            "connection-calls".into(),
            json!([
                {"id": "a", "session_id": 3, "status": "pending"},
                {"id": "b", "session_id": 3, "status": "denied"},
                {"id": "c", "session_id": 5, "status": "pending"},
            ]),
        );
        let ids = |app: &App| -> Vec<String> {
            super::pending_calls(app, 3)
                .into_iter()
                .map(|call| call["id"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(ids(&app), ["a"]);
        for key in super::dismiss_keys(&app, 3) {
            app.ui.expanded.insert(key);
        }
        assert!(ids(&app).is_empty());
    }

    #[test]
    fn the_panel_sets_up_what_the_sessions_agent_seeded_until_closed() {
        let (mut app, _) = App::boot();
        app.ui.pages.insert(
            "connections".into(),
            json!([
                {"id": 1, "active": false, "created_by_session": null, "policy_proposal": null},
                {"id": 2, "active": true, "created_by_session": 3, "policy_proposal": null},
                {"id": 3, "active": false, "created_by_session": 3, "policy_proposal": null},
                {"id": 4, "active": true, "created_by_session": 5, "policy_proposal": {"id": 9, "session_id": 3}},
            ]),
        );
        let chosen = |app: &App| super::setup_connection(app, 3).map(|value| value["id"].clone());
        assert_eq!(chosen(&app), Some(json!(3)));
        let key = super::setup_key(3, super::setup_connection(&app, 3).unwrap());
        assert_eq!(key, "session-panel:setup:3:3:setup");
        app.ui.expanded.insert(key);
        assert_eq!(chosen(&app), Some(json!(4)));
        assert_eq!(
            super::setup_key(3, super::setup_connection(&app, 3).unwrap()),
            "session-panel:setup:3:4:9"
        );
    }
}
