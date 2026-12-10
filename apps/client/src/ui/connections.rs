use super::{
    forms,
    shell::txt,
    state::{Action, Request},
};
use crate::{App, Message};
use iced::{
    widget::{column, container, row},
    Element, Fill,
};
use serde_json::Value;

#[derive(Debug, Clone)]
pub enum Edit {
    Refresh,
    Open(u64),
    Back,
    /// Leaves any connection page or setup for the connections list.
    List,
    /// Sets a tool's classification and optional policy override.
    Rule(u64, String, String, Option<String>),
}
fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}
fn kind(value: &Value) -> &'static str {
    if text(&value["config"], "kind") == "openapi" {
        "REST"
    } else {
        "MCP"
    }
}
fn matches(value: &Value, project: &str, query: &str) -> bool {
    format!(
        "{} {} {} {project}",
        text(&value["config"], "name"),
        text(&value["config"], "kind"),
        kind(value)
    )
    .to_lowercase()
    .contains(&query.trim().to_lowercase())
}
fn tool_count(value: &Value) -> usize {
    value
        .get("tool_count")
        .and_then(Value::as_u64)
        .map(|v| v as usize)
        .unwrap_or_else(|| value["tools"].as_array().map_or(0, Vec::len))
}
impl App {
    pub fn load_connections(&mut self) {
        if self
            .ui
            .requests
            .values()
            .any(|request| matches!(request,Request::Page(key) if key=="connections"))
        {
            self.ui.connections_dirty = true;
            return;
        }
        self.ui.connections_dirty = false;
        self.api(
            Request::Page("connection-calls".into()),
            "GET",
            "api/connection-calls",
            None,
        );
        if let Some(super::state::Overlay::ConnectionCall(id)) = self.ui.overlay.clone() {
            self.load_connection_call(&id);
        }
        self.api(
            Request::Page("connections".into()),
            "GET",
            "api/connections",
            None,
        );
        if let Some(id) = self
            .ui
            .fields
            .get("connections:selected")
            .and_then(|value| value.parse::<u64>().ok())
        {
            self.api(
                Request::Page(format!("connection:{id}")),
                "GET",
                &format!("api/connections/{id}"),
                None,
            );
        }
    }
    pub fn connection_edit(&mut self, edit: Edit) {
        match edit {
            Edit::Refresh => self.load_connections(),
            Edit::Open(id) => {
                self.ui
                    .fields
                    .insert("connections:selected".into(), id.to_string());
                self.api(
                    Request::Page(format!("connection:{id}")),
                    "GET",
                    &format!("api/connections/{id}"),
                    None,
                );
            }
            Edit::Back => {
                self.ui.fields.remove("connections:selected");
            }
            Edit::List => {
                self.ui.fields.remove("connections:selected");
                if matches!(
                    self.ui.overlay,
                    Some(super::state::Overlay::ConnectionEditor)
                ) {
                    self.ui.overlay = None;
                }
            }
            Edit::Rule(id, name, access, policy) => {
                if self.connection_busy(id) {
                    return;
                }
                let Some(value) = self.ui.pages.get(&format!("connection:{id}")) else {
                    return;
                };
                let revision = value["revision"].as_u64().unwrap_or_default();
                let mut config = value["config"].clone();
                let mut rule = serde_json::json!({ "access": access });
                if let Some(policy) = policy {
                    rule["policy"] = policy.into();
                }
                config["rules"][name] = rule;
                self.api(
                    Request::ConnectionOperation(id, super::connection_actions::Operation::Update),
                    "PUT",
                    &format!("api/connections/{id}"),
                    Some(serde_json::json!({ "revision": revision, "config": config })),
                );
            }
        }
    }
}
fn project_name(app: &App, value: &Value) -> String {
    let id = value["config"]["project_id"].as_u64().unwrap_or_default();
    app.projects
        .get(&id)
        .map(|project| project.name.clone())
        .unwrap_or_else(|| format!("Project {id}"))
}
fn error<'a>(app: &'a App, key: &str) -> Option<Element<'a, Message>> {
    app.ui
        .fields
        .get(&format!("page-error:{key}"))
        .map(|error| {
            txt(app.ui.design, error, 12.0)
                .color(app.ui.design.color("red"))
                .into()
        })
}
pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    if let Some(id) = app
        .ui
        .fields
        .get("connections:selected")
        .and_then(|value| value.parse::<u64>().ok())
    {
        let mut body = column![row![
            container(super::settings::heading(
                app,
                "Connections",
                "MCP servers and REST APIs, with shared project credentials and tool policies."
            ))
            .width(Fill),
            forms::action(app, "Refresh", Action::Connection(Edit::Refresh), false)
        ]
        .spacing(16)]
        .spacing(18);
        body = body.push(forms::action(
            app,
            "All connections",
            Action::Connection(Edit::Back),
            false,
        ));
        let key = format!("connection:{id}");
        if let Some(error) = error(app, &key) {
            body = body.push(error);
        }
        let Some(value) = app.ui.pages.get(&key) else {
            return body.push(txt(d, "Loading connection…", 13.0)).into();
        };
        return super::connection_detail::page(app, id, value);
    }
    let query = app
        .ui
        .fields
        .get("connections:query")
        .map(String::as_str)
        .unwrap_or_default();
    let values = app.ui.pages.get("connections").and_then(Value::as_array);
    let add = super::shell::btn(
        d,
        "Add connection",
        (!app.projects.is_empty()).then(|| {
            Message::Ui(Action::ConnectionEditor(
                super::connection_editor::Edit::Open(None),
            ))
        }),
        true,
    );
    let mut body = column![
        super::cx::section_head(
            d,
            "Connections",
            values.map_or(0, Vec::len).to_string(),
            Some((
                "Filter connections",
                query,
                Box::new(|value| Message::Ui(Action::Field("connections:query".into(), value))),
            )),
            Some(add),
        ),
        super::cx::lede(
            d,
            "MCP servers and REST APIs, with shared project credentials and tool policies."
        ),
    ];
    if let Some(error) = error(app, "connections") {
        body = body.push(error);
    }
    let Some(values) = values else {
        return body.push(txt(d, "Loading connections…", 13.0)).into();
    };
    use super::cx::Tone;
    use super::cx::{Cell, Column, TableRow};
    let mut rows = Vec::new();
    for value in values {
        let project = project_name(app, value);
        if !matches(value, &project, query) {
            continue;
        }
        let Some(id) = value["id"].as_u64() else {
            continue;
        };
        let name = text(&value["config"], "name");
        let active = value["active"].as_bool().unwrap_or(false);
        let mut badges = vec![(
            if active { "active" } else { "draft" }.to_owned(),
            if active { Tone::Ok } else { Tone::Muted },
        )];
        if !value["policy_proposal"].is_null() {
            badges.push(("policy to review".into(), Tone::Pending));
        }
        let tools = tool_count(value);
        rows.push(TableRow {
            cells: vec![
                Cell::Text {
                    value: if name.is_empty() {
                        format!("Connection {id}")
                    } else {
                        name.into()
                    },
                    tone: "bright",
                },
                Cell::Text {
                    value: kind(value).into(),
                    tone: "text",
                },
                Cell::Text {
                    value: project,
                    tone: "text",
                },
                Cell::Text {
                    value: super::cx::short_endpoint(text(&value["config"], "endpoint")),
                    tone: "muted",
                },
                Cell::Text {
                    value: if tools == 0 {
                        "—".into()
                    } else {
                        tools.to_string()
                    },
                    tone: "text",
                },
                Cell::Badges(badges),
            ],
            on_press: Some(Message::Ui(Action::Connection(Edit::Open(id)))),
        });
    }
    let pad = d.padding("page-pad");
    let available = super::sheet::page_width(app) - SETTINGS_NAV_WIDTH - pad.left - pad.right;
    body = body.push(super::cx::table(
        d,
        &[
            Column {
                label: "Name",
                right: false,
            },
            Column {
                label: "Kind",
                right: false,
            },
            Column {
                label: "Project",
                right: false,
            },
            Column {
                label: "Endpoint",
                right: false,
            },
            Column {
                label: "Tools",
                right: true,
            },
            Column {
                label: "Status",
                right: false,
            },
        ],
        rows,
        if values.is_empty() {
            "No connections yet."
        } else {
            "No connections match."
        },
        available,
        None,
    ));
    body.push(super::cx::section_gap())
        .push(super::connection_calls::history(app, None))
        .into()
}

/// The settings navigation column beside the page.
const SETTINGS_NAV_WIDTH: f32 = 236.0;
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn refresh_bursts_coalesce_and_schedule_a_follow_up_after_inflight_result() {
        let (mut app, _) = App::boot();
        app.load_connections();
        let first = app.ui.next_request - 1;
        app.load_connections();
        app.load_connections();
        assert_eq!(app.ui.next_request - 1, first);
        assert!(app.ui.connections_dirty);
        app.api_result(first, Ok(std::sync::Arc::new(serde_json::json!([]))));
        assert_eq!(app.ui.next_request - 1, first + 2);
        assert!(!app.ui.connections_dirty);
        app.api_result(first + 2, Err("offline".into()));
        assert_eq!(app.ui.fields["page-error:connections"], "offline");
        assert!(app.ui.pages["connections"].as_array().unwrap().is_empty());
    }
    #[test]
    fn catalog_filter_matches_service_kind_and_project_and_summary_counts_are_authoritative() {
        let value = serde_json::json!({"config":{"name":"Inventory","kind":"openapi"},"tool_count":80,"tools":[]});
        assert!(matches(&value, "Warehouse", " rest "));
        assert!(matches(&value, "Warehouse", "openapi"));
        assert!(matches(&value, "Warehouse", "WAREHOUSE"));
        assert!(matches(&value, "Warehouse", "inventory"));
        assert!(!matches(&value, "Warehouse", "mcp"));
        assert_eq!(tool_count(&value), 80);
        assert_eq!(tool_count(&serde_json::json!({"tools":[{},{}]})), 2);
    }
}
