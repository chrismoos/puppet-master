use super::{
    forms,
    state::{Action, Overlay, Request},
};
use crate::{App, Message};
use iced::{
    widget::{column, row},
    Element,
};
use serde_json::{json, Value};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Test,
    /// A config change made on the connection page, such as a tool rule.
    Update,
    ReadTool,
    Active(bool),
    Remove,
}
fn tested(value: &Value) -> bool {
    value["tested_revision"]
        .as_u64()
        .is_some_and(|revision| value["revision"].as_u64() == Some(revision))
}
fn activatable(value: &Value) -> bool {
    tested(value) || value["config"]["kind"].as_str() == Some("openapi")
}
pub(super) fn testable(value: &Value) -> Vec<&Value> {
    value["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|tool| {
            let name = tool["name"].as_str().unwrap_or_default();
            let classified = value["config"]["rules"][name]["access"]
                .as_str()
                .unwrap_or("unknown");
            let access = if classified == "unknown" {
                tool["suggested_access"].as_str().unwrap_or("unknown")
            } else {
                classified
            };
            access == "read"
                && tool["operation"]["unsupported"]
                    .as_str()
                    .is_none_or(str::is_empty)
        })
        .collect()
}
fn selected_tool<'a>(app: &'a App, id: u64, value: &'a Value) -> &'a str {
    if let Some(name) = app.ui.fields.get(&format!("connection-test:{id}:tool")) {
        return name;
    }
    testable(value)
        .into_iter()
        .find(|tool| {
            tool["input_schema"]["required"]
                .as_array()
                .is_none_or(Vec::is_empty)
        })
        .and_then(|tool| tool["name"].as_str())
        .unwrap_or_default()
}
fn test_body(app: &App, id: u64, value: &Value) -> Result<Value, String> {
    let name = selected_tool(app, id, value);
    if !testable(value)
        .iter()
        .any(|tool| tool["name"].as_str() == Some(name))
    {
        return Err("Choose a supported read-only test tool.".into());
    }
    let input = app
        .ui
        .connection_arguments
        .get(&id)
        .unwrap_or(&app.ui.empty_arguments)
        .text();
    let arguments: Value = serde_json::from_str(&input)
        .map_err(|error| format!("Arguments are not valid JSON: {error}"))?;
    Ok(json!({"tool":name,"arguments":arguments}))
}
impl App {
    pub fn connection_busy(&self, id: u64) -> bool {
        self.ui
            .requests
            .values()
            .any(|request| matches!(request,Request::ConnectionOperation(target,_)|Request::ConnectionProposal(target,_,_)|Request::ConnectionOAuth(target,_,_) if *target==id))
    }
    pub fn connection_operation(&mut self, id: u64, operation: Operation) {
        if self.connection_busy(id) {
            return;
        }
        let key = format!("connection:{id}");
        let Some(value) = self.ui.pages.get(&key) else {
            return;
        };
        if !value["deleted_at"].is_null() {
            return;
        }
        let Some(revision) = value["revision"].as_u64() else {
            return;
        };
        let confirmed = matches!(self.ui.overlay,Some(Overlay::ConnectionConfirm(target,op)) if target==id&&op==operation);
        if operation == Operation::Remove && !confirmed {
            return;
        }
        if operation == Operation::Active(true)
            && (!activatable(value) || !tested(value) && !confirmed)
        {
            return;
        }
        let (method, path, body) = match operation {
            Operation::Update => return,
            Operation::Test => ("POST", format!("api/connections/{id}/test"), json!({})),
            Operation::ReadTool => {
                let body = match test_body(self, id, value) {
                    Ok(value) => value,
                    Err(error) => {
                        self.ui
                            .fields
                            .insert(format!("connection-action-error:{id}"), error);
                        return;
                    }
                };
                ("POST", format!("api/connections/{id}/test"), body)
            }
            Operation::Active(active) => (
                "POST",
                format!("api/connections/{id}/active"),
                json!({"revision":revision,"active":active}),
            ),
            Operation::Remove => (
                "DELETE",
                format!("api/connections/{id}"),
                json!({"revision":revision}),
            ),
        };
        self.ui.pages.remove(&format!("connection-refusal:{id}"));
        if matches!(operation, Operation::Test | Operation::ReadTool) {
            self.ui
                .pages
                .remove(&format!("connection-test-result:{id}"));
        }
        self.ui
            .fields
            .remove(&format!("connection-action-error:{id}"));
        self.ui
            .fields
            .remove(&format!("connection-action-message:{id}"));
        self.api(
            Request::ConnectionOperation(id, operation),
            method,
            &path,
            Some(body),
        );
    }
}
/// The OpenAPI read-operation test: a read operation, its arguments, and
/// the result of calling it against the API.
pub fn read_test<'a>(app: &'a App, id: u64, value: &'a Value, inner: f32) -> Element<'a, Message> {
    let d = app.ui.design;
    let busy = app.connection_busy(id);
    let choices: Vec<_> = testable(value)
        .into_iter()
        .map(|tool| super::spawn::Choice {
            id: tool["name"].as_str().unwrap_or_default().into(),
            label: match tool.get("operation").filter(|value| !value.is_null()) {
                Some(operation) => format!(
                    "{} {}",
                    operation["method"]
                        .as_str()
                        .unwrap_or_default()
                        .to_uppercase(),
                    operation["path"].as_str().unwrap_or_default()
                ),
                None => tool["name"].as_str().unwrap_or_default().into(),
            },
        })
        .collect();
    let selected = selected_tool(app, id, value).to_owned();
    let select = super::connection_editor::field_select(
        app,
        choices,
        &selected,
        "Select a read operation",
        move |choice| Message::Ui(Action::Field(format!("connection-test:{id}:tool"), choice)),
    );
    let arguments = super::connection_editor::field_editor(
        d,
        app.ui
            .connection_arguments
            .get(&id)
            .unwrap_or(&app.ui.empty_arguments),
        move |action| Message::Ui(Action::ConnectionArguments(id, action)),
    );
    let mut wide = column![super::shell::btn(
        d,
        "Test selected read operation",
        (!busy && !selected.is_empty())
            .then(|| Message::Ui(Action::ConnectionOperation(id, Operation::ReadTool))),
        false,
    )]
    .spacing(super::connection_editor::FIELD_GAP);
    if let Some(result) = app.ui.pages.get(&format!("connection-test-result:{id}")) {
        wide = wide.push(super::connection_editor::pre(
            d,
            serde_json::to_string_pretty(result).unwrap_or_default(),
        ));
    }
    super::connection_editor::more(
        app,
        "Calling a read operation checks the credentials against the API itself, which a reachability check cannot do.",
        vec![
            (super::connection_editor::labeled(d, "Read operation", select), false),
            (super::connection_editor::labeled(d, "Test arguments", arguments), false),
            (wide.into(), true),
        ],
        inner,
    )
}
pub fn confirmation(app: &App, id: u64, operation: Operation) -> Element<'_, Message> {
    let d = app.ui.design;
    let busy = app.connection_busy(id);
    let detail = if operation == Operation::Remove {
        "Remove this connection? It is removed from use, while its call history remains available."
    } else {
        "This revision has not answered a successful test. Its operations come from the OpenAPI document; calls can fail if the endpoint or credentials are wrong."
    };
    let mut body = column![super::shell::txt(d, detail, 13.0)].spacing(12);
    if let Some(error) = app.ui.fields.get(&format!("connection-action-error:{id}")) {
        body = body.push(super::shell::txt(d, error, 12.0).color(d.color("red")));
    }
    body.push(
        row![
            forms::action(app, "Cancel", Action::CloseOverlay, busy),
            forms::action_tone(
                app,
                if operation == Operation::Remove {
                    "Remove connection"
                } else {
                    "Activate anyway"
                },
                Action::ConnectionOperation(id, operation),
                busy,
                forms::Tone::Danger
            )
        ]
        .spacing(8),
    )
    .into()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn read_test_validates_arguments_and_retains_tool_errors_as_failures() {
        let (mut app, _) = App::boot();
        let value = json!({"id":8,"revision":3,"tested_revision":null,"config":{"kind":"openapi","rules":{}},"tools":[{"name":"get","suggested_access":"read","input_schema":{"required":["key"]}}]});
        app.ui.pages.insert("connection:8".into(), value.clone());
        let before = app.ui.next_request;
        app.connection_operation(8, Operation::ReadTool);
        assert_eq!(app.ui.next_request, before);
        app.ui
            .fields
            .insert("connection-test:8:tool".into(), "get".into());
        app.ui
            .connection_arguments
            .insert(8, iced::widget::text_editor::Content::with_text("invalid"));
        assert!(test_body(&app, 8, &value).is_err());
        app.ui.connection_arguments.insert(
            8,
            iced::widget::text_editor::Content::with_text("{\n  \"key\": 1\n}"),
        );
        assert_eq!(
            test_body(&app, 8, &value).unwrap(),
            json!({"tool":"get","arguments":{"key":1}})
        );
        app.connection_operation(8, Operation::ReadTool);
        let pending = app.ui.next_request - 1;
        let mut response = value.clone();
        response["test_result"] = json!({"isError":true,"content":"tool refused"});
        app.api_result(pending, Ok(std::sync::Arc::new(response)));
        assert_eq!(app.ui.pages["connection-test-result:8"]["isError"], true);
        assert!(app.ui.fields.contains_key("connection-action-error:8"));
        assert!(!app.ui.fields.contains_key("connection-action-message:8"));
    }
    #[test]
    fn read_test_eligibility_respects_explicit_access_and_unsupported_operations() {
        let value = json!({"config":{"rules":{"write":{"access":"write"},"classified":{"access":"read"}}},"tools":[{"name":"read","suggested_access":"read"},{"name":"write","suggested_access":"read"},{"name":"classified","suggested_access":"write"},{"name":"unsupported","suggested_access":"read","operation":{"unsupported":"streaming"}}]});
        let names: Vec<_> = testable(&value)
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["read", "classified"]);
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn activation_waits_for_confirmation_and_failed_requests_keep_controller_state() {
        let (mut app, _) = App::boot();
        let value = json!({"id":8,"revision":3,"tested_revision":null,"active":false,"config":{"kind":"openapi"}});
        app.ui.pages.insert("connection:8".into(), value.clone());
        let before = app.ui.next_request;
        app.connection_operation(8, Operation::Active(true));
        assert_eq!(app.ui.next_request, before);
        app.ui.overlay = Some(Overlay::ConnectionConfirm(8, Operation::Active(true)));
        app.connection_operation(8, Operation::Active(true));
        let pending = app.ui.next_request - 1;
        app.connection_operation(8, Operation::Active(true));
        assert_eq!(app.ui.next_request - 1, pending);
        app.api_result(
            pending,
            Err(crate::http_error::Failure::response(
                400,
                &json!({"error":"revision conflict","detail":{"reason":"stale revision"}}),
            )),
        );
        assert_eq!(
            app.ui.pages["connection-refusal:8"]["reason"],
            "stale revision"
        );
        assert_eq!(app.ui.pages["connection:8"], value);
        assert!(app.ui.overlay.is_some());
        assert!(!app.connection_busy(8));
        assert_eq!(
            app.ui.fields["connection-action-error:8"],
            "revision conflict"
        );
        app.ui.overlay = None;
        let before = app.ui.next_request;
        app.connection_operation(8, Operation::Remove);
        assert_eq!(app.ui.next_request, before);
    }
    #[test]
    fn mcp_requires_current_test_while_rest_can_activate_without_a_probe() {
        let mut value = json!({"revision":3,"tested_revision":2,"config":{"kind":"mcp"}});
        assert!(!activatable(&value));
        value["tested_revision"] = json!(3);
        assert!(activatable(&value));
        value["revision"] = json!(4);
        assert!(!activatable(&value));
        value["config"]["kind"] = json!("openapi");
        assert!(activatable(&value));
        assert!(!tested(&value));
    }
}
