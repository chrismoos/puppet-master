use super::{
    cx::{self, Cell, Column, TableRow, Tone},
    forms,
    state::{Action, Request},
};
use crate::{App, Message};
use iced::{
    widget::{column, container, row, space},
    Element, Fill,
};
use serde_json::{json, Value};

const DEFAULT_KEYS: [(&str, &str); 3] = [
    ("read_policy", "Reads"),
    ("write_policy", "Writes"),
    ("unknown_policy", "Unclassified tools"),
];
const BANNER_PADDING: [f32; 2] = [10.0, 14.0];
const REVIEW_PADDING: f32 = 14.0;
const REVIEW_GAP: f32 = 10.0;
const BODY_SIZE: f32 = 13.0;
const SMALL_SIZE: f32 = 12.0;
const NOTE_SIZE: f32 = 11.0;
const HEADING_SIZE: f32 = 14.0;
const RADIUS: f32 = 6.0;
const DEFAULTS_GAP: f32 = 16.0;
const DEFAULTS_WRAP_GAP: f32 = 6.0;
const FILTER_PADDING: [f32; 2] = [7.0, 12.0];
const REVIEW_PAGE_SIZE: usize = 25;

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// A tool's access class, effective policy and explicit override under `config`.
fn policy<'a>(config: &'a Value, name: &str) -> (&'a str, &'a str, Option<&'a str>) {
    let rule = &config["rules"][name];
    let access = rule["access"].as_str().unwrap_or("unknown");
    let explicit = rule["policy"].as_str();
    (
        access,
        explicit.unwrap_or_else(|| {
            text(
                config,
                match access {
                    "read" => "read_policy",
                    "write" => "write_policy",
                    _ => "unknown_policy",
                },
            )
        }),
        explicit,
    )
}

struct ToolChange<'a> {
    name: &'a str,
    before: (&'a str, &'a str, Option<&'a str>),
    after: (&'a str, &'a str, Option<&'a str>),
}

/// The tools whose classification, effective policy or override the proposal
/// changes, counting tools the update adds.
fn tool_changes<'a>(connection: &'a Value, proposal: &'a Value) -> Vec<ToolChange<'a>> {
    let removed: Vec<&str> = proposal["changes"]["tools"]["removed"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut names: Vec<&str> = connection["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str())
        .filter(|name| !removed.contains(name))
        .collect();
    names.extend(
        proposal["changes"]["tools"]["added"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|tool| tool["name"].as_str()),
    );
    names
        .into_iter()
        .map(|name| ToolChange {
            name,
            before: policy(&connection["config"], name),
            after: policy(&proposal["policy"], name),
        })
        .filter(|change| change.before != change.after)
        .collect()
}

fn counted(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

/// The review's wording for a policy, as the dashboard writes it.
fn policy_phrase(policy: &str) -> &'static str {
    match policy {
        "allow" => "Always allow",
        "deny" => "Deny",
        _ => "Require approval",
    }
}

fn policy_label(policy: &str) -> &'static str {
    match policy {
        "allow" => "Allow",
        "deny" => "Deny",
        _ => "Approve",
    }
}

fn access_label(access: &str) -> &'static str {
    match access {
        "read" => "Read",
        "write" => "Write",
        _ => "Unclassified",
    }
}

/// One line saying what a proposal would change, setup first.
pub fn summary(connection: &Value, proposal: &Value) -> String {
    let tools = tool_changes(connection, proposal);
    let defaults = DEFAULT_KEYS
        .iter()
        .filter(|(key, _)| connection["config"][key] != proposal["policy"][key])
        .count();
    let policy = match (tools.as_slice(), defaults) {
        ([change], 0) if change.before.1 == change.after.1 => format!(
            "{}: {} → {}.",
            change.name,
            access_label(change.before.0).to_lowercase(),
            access_label(change.after.0).to_lowercase()
        ),
        ([change], 0) => format!(
            "{}: {} → {}.",
            change.name,
            policy_label(change.before.1).to_lowercase(),
            policy_label(change.after.1).to_lowercase()
        ),
        _ => {
            let mut parts = Vec::new();
            if !tools.is_empty() {
                parts.push(format!(
                    "{} tool {}",
                    tools.len(),
                    if tools.len() == 1 {
                        "change"
                    } else {
                        "changes"
                    }
                ));
            }
            if defaults > 0 {
                parts.push(format!(
                    "{defaults} default {}",
                    if defaults == 1 { "change" } else { "changes" }
                ));
            }
            if parts.is_empty() {
                "No changes to the current policy.".to_owned()
            } else {
                format!("{}.", parts.join(", "))
            }
        }
    };
    let changes = &proposal["changes"];
    if !changes.is_object() {
        return policy;
    }
    let mut parts = Vec::new();
    let named = changes["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|field| text(field, "field") != "schema")
        .count();
    if named > 0 {
        parts.push(format!("{} changed", counted(named, "setting")));
    }
    for (key, verb) in [
        ("added", "added"),
        ("removed", "removed"),
        ("changed", "changed"),
    ] {
        let count = changes["tools"][key].as_array().map_or(0, Vec::len);
        if count > 0 {
            parts.push(format!("{} {verb}", counted(count, "tool")));
        }
    }
    if parts.is_empty() {
        policy
    } else {
        format!("{}. Policy: {policy}", parts.join(", "))
    }
}

fn field_change(app: &App, field: &Value) -> (&'static str, Option<(String, String)>) {
    let shown = |value: &Value| match value {
        Value::String(value) => value.clone(),
        Value::Null => "None".to_owned(),
        value => value.to_string(),
    };
    let project = |value: &Value| {
        let id = value.as_u64().unwrap_or_default();
        app.projects
            .get(&id)
            .map(|project| project.name.clone())
            .unwrap_or_else(|| format!("Project {id}"))
    };
    let kind = |value: &Value| match value.as_str() {
        Some("openapi") => "REST API".to_owned(),
        _ => "MCP server".to_owned(),
    };
    let (from, to) = (&field["from"], &field["to"]);
    match text(field, "field") {
        "name" => ("Name", Some((shown(from), shown(to)))),
        "endpoint" => ("Endpoint", Some((shown(from), shown(to)))),
        "kind" => ("Type", Some((kind(from), kind(to)))),
        "project_id" => ("Project", Some((project(from), project(to)))),
        "oauth" => (
            "OAuth settings",
            Some((
                if from.is_null() { "None" } else { "Configured" }.to_owned(),
                if to.is_null() { "None" } else { "Changed" }.to_owned(),
            )),
        ),
        _ => ("OpenAPI document", None),
    }
}

fn bordered<'a>(
    d: super::design::Design,
    content: impl Into<Element<'a, Message>>,
    padding: impl Into<iced::Padding>,
    fill: &'static str,
    line: &'static str,
) -> Element<'a, Message> {
    container(content)
        .padding(padding)
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(d.color(fill).into()),
            border: iced::Border {
                color: d.color(line),
                width: 1.0,
                radius: RADIUS.into(),
            },
            ..Default::default()
        })
        .into()
}

/// The connection page's notice that an agent proposed a change, with
/// Dismiss and Review, which opens the full review on the Policy step.
pub fn banner<'a>(app: &'a App, id: u64, connection: &'a Value) -> Option<Element<'a, Message>> {
    let proposal = &connection["policy_proposal"];
    if !proposal.is_object() {
        return None;
    }
    let d = app.ui.design;
    let busy = app.connection_busy(id);
    let subject = if proposal["changes"].is_object() {
        "Update"
    } else {
        "Policy"
    };
    let lead: iced::widget::text::Rich<'_, (), Message> = iced::widget::rich_text![
        iced::widget::span(format!(
            "{subject} proposal from session #{}. ",
            proposal["session_id"]
        ))
        .font(d.weight(iced::font::Weight::Bold)),
        iced::widget::span(summary(connection, proposal)),
    ]
    .size(BODY_SIZE)
    .color(d.color("warn-text"));
    let content = row![
        container(lead).width(Fill),
        super::shell::btn_quiet(
            d,
            "Dismiss",
            (!busy).then(|| {
                Message::Ui(Action::ConnectionProposal(
                    id,
                    text(proposal, "id").into(),
                    false,
                ))
            }),
        ),
        super::shell::btn(
            d,
            "Review",
            Some(Message::Ui(Action::ConnectionEditor(
                super::connection_editor::Edit::OpenAt(Some(id), "policy".into()),
            ))),
            true,
        ),
    ]
    .spacing(8)
    .align_y(iced::Center);
    Some(bordered(d, content, BANNER_PADDING, "warn-bg", "warn-line"))
}

impl App {
    pub fn decide_connection_proposal(&mut self, id: u64, proposal_id: String, accept: bool) {
        if self.connection_busy(id) {
            return;
        }
        let Some(connection) = self.ui.pages.get(&format!("connection:{id}")) else {
            return;
        };
        let proposal = &connection["policy_proposal"];
        if text(proposal, "id") != proposal_id || connection["revision"] != proposal["revision"] {
            return;
        }
        let Some(revision) = proposal["revision"].as_u64() else {
            return;
        };
        self.ui
            .fields
            .remove(&format!("connection-action-error:{id}"));
        self.ui
            .fields
            .remove(&format!("connection-action-message:{id}"));
        self.api(
            Request::ConnectionProposal(id, proposal_id.clone(), accept),
            "POST",
            &format!("api/connections/{id}/policy"),
            Some(json!({"revision":revision,"proposal_id":proposal_id,"accept":accept})),
        );
    }
}
/// The full review of a pending proposal: its setup changes, the policy it
/// would set, each tool it changes, and Apply or Dismiss.
pub fn view<'a>(
    app: &'a App,
    id: u64,
    connection: &'a Value,
    width: f32,
) -> Option<Element<'a, Message>> {
    let proposal = &connection["policy_proposal"];
    if !proposal.is_object() {
        return None;
    }
    let d = app.ui.design;
    let proposal_id = text(proposal, "id");
    let busy = app.connection_busy(id);
    let stale = proposal["revision"] != connection["revision"];
    let changes = &proposal["changes"];
    let update = changes.is_object();
    let muted =
        |value: String, size: f32| super::shell::txt(d, value, size).color(d.color("muted"));
    let mut body = column![
        row![
            super::shell::txt(
                d,
                if update {
                    "Agent update proposal"
                } else {
                    "Agent policy proposal"
                },
                HEADING_SIZE,
            )
            .font(d.weight(iced::font::Weight::Bold))
            .color(d.color("bright")),
            space::horizontal(),
            cx::badge(d, "Your approval needed", Tone::Pending),
        ]
        .align_y(iced::Center),
        super::shell::txt(d, text(proposal, "explanation"), d.px("base-font-size"))
            .color(d.color("text")),
    ]
    .spacing(REVIEW_GAP);
    if changes["requires_activation"].as_bool().unwrap_or(false) {
        body = body.push(
            super::shell::txt(
                d,
                "Applying deactivates this connection. Its stored credential may be cleared, and it must be tested and activated again before agents can use it.",
                SMALL_SIZE,
            )
            .color(d.color("warn-text")),
        );
    }
    for field in changes["fields"].as_array().into_iter().flatten() {
        let (label, values) = field_change(app, field);
        let mut spans = vec![iced::widget::span(format!("{label} ")).color(d.color("muted"))];
        match values {
            Some((from, to)) => {
                spans.push(
                    iced::widget::span(from)
                        .color(d.color("muted"))
                        .strikethrough(true),
                );
                spans.push(iced::widget::span(format!(" {to}")).color(d.color("bright")));
            }
            None => spans.push(iced::widget::span("Replaced").color(d.color("bright"))),
        }
        body = body
            .push(iced::widget::text::Rich::<'_, (), Message>::with_spans(spans).size(BODY_SIZE));
    }
    for (key, label, tone) in [
        ("added", "Added", Tone::Ok),
        ("changed", "Changed", Tone::Pending),
        ("removed", "Removed", Tone::Bad),
    ] {
        for tool in changes["tools"][key].as_array().into_iter().flatten() {
            let name = tool.as_str().unwrap_or_else(|| text(tool, "name"));
            body = body.push(
                row![
                    cx::badge(d, label, tone),
                    super::shell::txt(d, name.to_owned(), BODY_SIZE).color(d.color("bright")),
                    muted(text(tool, "description").to_owned(), SMALL_SIZE),
                ]
                .spacing(8)
                .align_y(iced::Center),
            );
        }
    }
    let defaults = DEFAULT_KEYS.iter().map(|(key, label)| {
        let after = text(&proposal["policy"], key);
        let before = text(&connection["config"], key);
        let mut spans = vec![
            iced::widget::span(format!("{label} ")).color(d.color("muted")),
            iced::widget::span(policy_phrase(after)).color(d.color("bright")),
        ];
        if before != after {
            spans.push(
                iced::widget::span(format!(
                    " Previously {}",
                    policy_phrase(before).to_lowercase()
                ))
                .color(d.color("muted"))
                .size(NOTE_SIZE),
            );
        }
        iced::widget::text::Rich::<'_, (), Message>::with_spans(spans)
            .size(BODY_SIZE)
            .into()
    });
    body = body.push(
        iced::widget::Row::with_children(defaults)
            .spacing(DEFAULTS_GAP)
            .wrap()
            .vertical_spacing(DEFAULTS_WRAP_GAP),
    );
    let query_key = format!("connection-proposal:{proposal_id}:query");
    let page_key = format!("connection-proposal:{proposal_id}:page");
    let query_text = app.ui.fields.get(&query_key).map_or("", String::as_str);
    let query = query_text.trim().to_lowercase();
    let tools: Vec<ToolChange<'_>> = tool_changes(connection, proposal)
        .into_iter()
        .filter(|change| change.name.to_lowercase().contains(&query))
        .collect();
    let pages = tools.len().div_ceil(REVIEW_PAGE_SIZE).max(1);
    let page = app
        .ui
        .fields
        .get(&page_key)
        .and_then(|page| page.parse::<usize>().ok())
        .unwrap_or_default()
        .min(pages - 1);
    let cell = |(access, effective, explicit): (&str, &str, Option<&str>)| {
        let lead = access_label(access);
        let rest = format!(
            " {} · {}",
            policy_phrase(effective),
            if explicit.is_some() {
                "Override"
            } else {
                "Default"
            }
        );
        let width = super::ellipsis::width(lead, BODY_SIZE, d.font())
            + super::ellipsis::width(&rest, SMALL_SIZE, d.font());
        Cell::Widget {
            element: iced::widget::text::Rich::<'_, (), Message>::with_spans([
                iced::widget::span(lead).color(d.color("bright")),
                iced::widget::span(rest)
                    .color(d.color("muted"))
                    .size(SMALL_SIZE),
            ])
            .size(BODY_SIZE)
            .wrapping(iced::widget::text::Wrapping::None)
            .into(),
            width,
        }
    };
    let rows = tools
        .iter()
        .skip(page * REVIEW_PAGE_SIZE)
        .take(REVIEW_PAGE_SIZE)
        .map(|change| TableRow {
            cells: vec![
                Cell::Name(change.name.to_owned()),
                cell(change.before),
                cell(change.after),
            ],
            on_press: None,
        })
        .collect();
    let set_query = {
        let query_key = query_key.clone();
        move |value: String| Message::Ui(Action::Field(query_key.clone(), value))
    };
    body = body.push(
        super::controls::input("Filter proposed tool changes", query_text)
            .font(d.font())
            .size(BODY_SIZE)
            .padding(FILTER_PADDING)
            .width(Fill)
            .style(super::design::input)
            .on_input(set_query),
    );
    let pager = cx::compact_pager(
        d,
        tools.len(),
        REVIEW_PAGE_SIZE,
        page,
        "tool changes",
        move |page| Message::Ui(Action::Field(page_key.clone(), page.to_string())),
    );
    body = body.push(cx::scrolling_table(
        d,
        &[
            Column {
                label: "Tool",
                right: false,
            },
            Column {
                label: "Current",
                right: false,
            },
            Column {
                label: "Proposed",
                right: false,
            },
        ],
        rows,
        "No tool changes match.",
        width - 2.0 * REVIEW_PADDING,
        Some(pager),
    ));
    body = body.push(muted(
        "Applying cancels pending calls authorized under the previous policy.".to_owned(),
        NOTE_SIZE,
    ));
    if stale {
        body = body.push(
            super::shell::txt(
                d,
                "This proposal is for another revision. Refresh before deciding.",
                SMALL_SIZE,
            )
            .color(d.color("red")),
        );
    }
    body = body.push(
        row![
            forms::action_tone(
                app,
                if update {
                    "Apply update"
                } else {
                    "Apply policy"
                },
                Action::ConnectionProposal(id, proposal_id.into(), true),
                busy || stale,
                forms::Tone::Primary
            ),
            forms::action(
                app,
                "Dismiss",
                Action::ConnectionProposal(id, proposal_id.into(), false),
                busy || stale
            )
        ]
        .spacing(8),
    );
    Some(bordered(d, body, REVIEW_PADDING, "panel", "warn-line"))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn petstore() -> Value {
        json!({
            "revision": 7,
            "config": {
                "read_policy": "allow", "write_policy": "approve", "unknown_policy": "approve",
                "rules": {
                    "deletePet": {"access": "write"},
                    "deleteUser": {"access": "write"},
                    "addPet": {"access": "write"},
                    "getPetHoroscope": {"access": "read", "policy": "approve"}
                }
            },
            "tools": [{"name": "deletePet"}, {"name": "deleteUser"}, {"name": "addPet"}, {"name": "getPetHoroscope"}]
        })
    }
    #[test]
    fn an_update_summary_counts_settings_then_changed_tools() {
        let connection = petstore();
        let mut policy = connection["config"].clone();
        policy["rules"]["deletePet"]["policy"] = json!("deny");
        policy["rules"]["deleteUser"]["policy"] = json!("deny");
        policy["rules"]
            .as_object_mut()
            .unwrap()
            .remove("getPetHoroscope");
        let proposal = json!({
            "policy": policy,
            "changes": {"fields": [{"field": "name", "from": "A", "to": "B"}],
                        "tools": {"added": [], "removed": [], "changed": []}}
        });
        assert_eq!(
            summary(&connection, &proposal),
            "1 setting changed. Policy: 3 tool changes."
        );
    }
    #[test]
    fn a_single_policy_change_is_named() {
        let connection = petstore();
        let mut policy = connection["config"].clone();
        policy["rules"]["addPet"]["policy"] = json!("deny");
        assert_eq!(
            summary(&connection, &json!({ "policy": policy })),
            "addPet: approve → deny."
        );
        assert_eq!(
            summary(
                &connection,
                &json!({ "policy": connection["config"].clone() })
            ),
            "No changes to the current policy."
        );
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn proposal_decisions_require_current_identity_and_preserve_replacement_proposals() {
        let (mut app, _) = App::boot();
        let initial =
            json!({"id":8,"revision":3,"policy_proposal":{"id":"proposal-a","revision":3}});
        app.ui.pages.insert("connection:8".into(), initial.clone());
        let before = app.ui.next_request;
        app.decide_connection_proposal(8, "other".into(), true);
        assert_eq!(app.ui.next_request, before);
        app.decide_connection_proposal(8, "proposal-a".into(), true);
        let request = app.ui.next_request - 1;
        app.decide_connection_proposal(8, "proposal-a".into(), false);
        assert_eq!(app.ui.next_request - 1, request);
        app.api_result(request, Err("rejected".into()));
        assert_eq!(app.ui.pages["connection:8"], initial);
        app.decide_connection_proposal(8, "proposal-a".into(), true);
        let request = app.ui.next_request - 1;
        app.ui.pages.get_mut("connection:8").unwrap()["policy_proposal"]["id"] =
            json!("proposal-b");
        app.api_result(
            request,
            Ok(std::sync::Arc::new(
                json!({"id":8,"revision":3,"policy_proposal":null}),
            )),
        );
        assert_eq!(
            app.ui.pages["connection:8"]["policy_proposal"]["id"],
            "proposal-b"
        );
        app.ui.pages.get_mut("connection:8").unwrap()["revision"] = json!(4);
        let before = app.ui.next_request;
        app.decide_connection_proposal(8, "proposal-b".into(), true);
        assert_eq!(app.ui.next_request, before);
    }
    #[test]
    fn proposal_diff_includes_defaults_new_tools_and_override_changes_even_when_effective_policy_matches(
    ) {
        let current = json!({"config":{"read_policy":"allow","write_policy":"approve","unknown_policy":"deny","rules":{"get":{"access":"read"}}},"tools":[{"name":"get"}]});
        let proposal = json!({"policy":{"read_policy":"allow","write_policy":"deny","unknown_policy":"deny","rules":{"get":{"access":"read","policy":"allow"},"new":{"access":"write","policy":"approve"}}},"changes":{"tools":{"added":[{"name":"new"}]}}});
        let names: Vec<&str> = tool_changes(&current, &proposal)
            .iter()
            .map(|change| change.name)
            .collect();
        assert_eq!(names, ["get", "new"]);
        assert_eq!(
            summary(&current, &proposal),
            "1 tool added. Policy: 2 tool changes, 1 default change."
        );
    }
}
