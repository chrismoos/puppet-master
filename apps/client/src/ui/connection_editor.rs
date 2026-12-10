use super::{
    design, forms,
    state::{Action, Overlay, Request},
};
use crate::{App, Message};
use iced::{
    widget::{column, container, row, scrollable, space, text_editor},
    Element, Fill,
};
use serde_json::{json, Value};
const MAX_SCHEMA_BYTES: usize = super::schema_files::MAX_BYTES;
#[derive(Default)]
pub struct Draft {
    pub generation: u64,
    pub id: Option<u64>,
    pub revision: u64,
    pub config: Value,
    pub tools: Vec<Value>,
    pub schema: text_editor::Content,
    pub busy: bool,
    pub file_busy: bool,
    pub error: String,
    pub notice: String,
}
#[derive(Debug, Clone)]
pub enum Edit {
    Open(Option<u64>),
    /// Opens the setup page on one step: `service`, `credentials` or `policy`.
    OpenAt(Option<u64>, String),
    /// Seeds the draft from a saved connection without opening the page.
    Load(u64),
    Schema(text_editor::Action),
    Rule(String, String),
    /// Sets one tool's `access` or `policy` in the draft rules.
    ToolRule(String, String, String),
    /// Classifies every unclassified tool as its schema suggests.
    UseSuggestions,
    ImportSchema,
    ImportUrl,
    SchemaFile(u64, u64, Result<Option<String>, String>),
    Save,
}
fn field<'a>(app: &'a App, key: &str) -> &'a str {
    app.ui
        .fields
        .get(&format!("connection-edit:{key}"))
        .map(String::as_str)
        .unwrap_or_default()
}
fn credential(app: &App) -> Result<Option<Value>, String> {
    let mode = field(app, "auth");
    let secret = field(app, "secret");
    match mode {
        "" | "keep" => Ok(None),
        "none" => Ok(Some(json!({"mode":"none"}))),
        "bearer" if !secret.is_empty() => Ok(Some(json!({"mode":"bearer","token":secret}))),
        "api_key" if !secret.is_empty() && !field(app, "header").trim().is_empty() => Ok(Some(
            json!({"mode":"api_key","header":field(app,"header").trim(),"value":secret}),
        )),
        "basic" => Ok(Some(
            json!({"mode":"basic","username":field(app,"username"),"password":secret}),
        )),
        "oauth" => Ok(Some(
            json!({"mode":"oauth","access_token":"","refresh_token":null,"expires_at":null,"client_secret":if secret.is_empty(){Value::Null}else{json!(secret)}}),
        )),
        "bearer" | "api_key" => {
            Err("Enter the replacement credential, or choose Keep unchanged.".into())
        }
        _ => Err("Choose a credential mode.".into()),
    }
}
fn config(app: &App) -> Result<Value, String> {
    let mut value = app.ui.connection_editor.config.clone();
    let name = field(app, "name").trim();
    if name.is_empty() {
        return Err("A connection needs a name.".into());
    }
    let project = field(app, "project")
        .parse::<u64>()
        .ok()
        .filter(|id| app.projects.contains_key(id))
        .ok_or("Choose a project.")?;
    let endpoint = field(app, "endpoint").trim();
    let url = url::Url::parse(endpoint).map_err(|_| "Enter an absolute HTTP or HTTPS endpoint.")?;
    if !["http", "https"].contains(&url.scheme()) {
        return Err("Enter an absolute HTTP or HTTPS endpoint.".into());
    }
    let kind = field(app, "kind");
    if !["mcp", "openapi"].contains(&kind) {
        return Err("Choose MCP or REST API.".into());
    }
    for key in ["read_policy", "write_policy", "unknown_policy"] {
        let policy = field(app, key);
        if !["allow", "approve", "deny"].contains(&policy) {
            return Err("Choose a policy for each access class.".into());
        }
        value[key] = json!(policy);
    }
    if field(app, "auth") == "oauth" {
        value["oauth"] = super::connection_oauth::config(app, &value["oauth"])?;
    } else if !["", "keep"].contains(&field(app, "auth")) {
        value["oauth"] = Value::Null;
    }
    value["name"] = json!(name);
    value["project_id"] = json!(project);
    value["endpoint"] = json!(endpoint);
    value["kind"] = json!(kind);
    if kind == "openapi" {
        let schema = app.ui.connection_editor.schema.text();
        if schema.len() > MAX_SCHEMA_BYTES {
            return Err("OpenAPI schema exceeds the 4 MiB limit.".into());
        }
        value["schema"] = serde_json::from_str(&schema)
            .map_err(|error| format!("OpenAPI schema is not valid JSON: {error}"))?;
    } else {
        value["schema"] = Value::Null;
    }
    Ok(value)
}
impl App {
    /// Seeds the draft from the saved connection `id`, or a blank one, and
    /// picks the step it opens on. Nothing changes while a saved connection
    /// has not loaded.
    /// Reloads the open draft from the saved connection on the same step, so
    /// a later Save draft cannot write back a policy that was replaced.
    pub fn reseed_connection_draft(&mut self, id: u64) {
        let tab = field(self, "tab").to_owned();
        self.seed_connection_draft(Some(id));
        self.ui.fields.insert("connection-edit:tab".into(), tab);
    }
    fn seed_connection_draft(&mut self, id: Option<u64>) {
        let existing = id
            .and_then(|id| self.ui.pages.get(&format!("connection:{id}")))
            .cloned();
        if id.is_some() && existing.is_none() {
            return;
        }
        let project = self.projects.keys().next().copied().unwrap_or_default();
        let config=existing.as_ref().map(|value|value["config"].clone()).unwrap_or_else(||json!({"name":"","project_id":project,"kind":"mcp","endpoint":"","schema":null,"read_policy":"allow","write_policy":"approve","unknown_policy":"approve","rules":{},"oauth":null}));
        self.ui.next_request += 1;
        self.ui.connection_editor = Draft {
            generation: self.ui.next_request,
            id,
            revision: existing
                .as_ref()
                .and_then(|value| value["revision"].as_u64())
                .unwrap_or_default(),
            schema: text_editor::Content::with_text(&if config["schema"].is_null() {
                String::new()
            } else {
                serde_json::to_string_pretty(&config["schema"]).unwrap_or_default()
            }),
            tools: existing
                .as_ref()
                .and_then(|value| value["tools"].as_array())
                .cloned()
                .unwrap_or_default(),
            config: config.clone(),
            ..Default::default()
        };
        self.ui
            .fields
            .retain(|key, _| !key.starts_with("connection-edit:"));
        for key in [
            "name",
            "endpoint",
            "kind",
            "read_policy",
            "write_policy",
            "unknown_policy",
        ] {
            self.ui.fields.insert(
                format!("connection-edit:{key}"),
                config[key].as_str().unwrap_or_default().into(),
            );
        }
        self.ui
            .fields
            .insert("connection-edit:auth".into(), "keep".into());
        self.ui
            .fields
            .insert("connection-edit:header".into(), "X-API-Key".into());
        self.ui.fields.insert(
            "connection-edit:project".into(),
            config["project_id"].to_string(),
        );
        super::connection_oauth::seed(self, &config["oauth"]);
        let tab = match &existing {
            Some(value)
                if !value["policy_proposal"].is_null()
                    || value["tested_revision"]
                        .as_u64()
                        .is_some_and(|tested| value["revision"].as_u64() == Some(tested)) =>
            {
                "policy"
            }
            Some(_) => "credentials",
            None => "service",
        };
        self.ui
            .fields
            .insert("connection-edit:tab".into(), tab.into());
    }
    pub fn connection_editor_edit(&mut self, edit: Edit) {
        match edit {
            Edit::OpenAt(id, tab) => {
                self.connection_editor_edit(Edit::Open(id));
                self.ui.fields.insert("connection-edit:tab".into(), tab);
            }
            Edit::ImportSchema => {}
            Edit::ImportUrl => {
                if self.ui.connection_editor.busy
                    || self.ui.connection_editor.file_busy
                    || field(self, "kind") != "openapi"
                    || !(matches!(self.ui.overlay, Some(Overlay::ConnectionEditor))
                        || self.ui.connection_editor.id.is_some())
                {
                    return;
                }
                let raw = field(self, "schema_url").trim();
                let url = url::Url::parse(raw)
                    .ok()
                    .filter(|url| ["http", "https"].contains(&url.scheme()));
                let Some(url) = url else {
                    self.ui.connection_editor.error =
                        "Enter an absolute HTTP or HTTPS schema URL.".into();
                    return;
                };
                let body = json!({"url":url.as_str()});
                let generation = self.ui.connection_editor.generation;
                self.ui.connection_editor.file_busy = true;
                self.ui.connection_editor.error.clear();
                self.ui.connection_editor.notice.clear();
                self.api(
                    Request::SchemaImport(generation),
                    "POST",
                    "api/connections/import",
                    Some(body),
                );
            }
            Edit::SchemaFile(epoch, generation, result) => {
                if epoch
                    != self
                        .backend
                        .epoch
                        .load(std::sync::atomic::Ordering::Relaxed)
                    || generation != self.ui.connection_editor.generation
                {
                    return;
                }
                self.ui.connection_editor.file_busy = false;
                match result {
                    Ok(Some(text)) => {
                        if field(self, "kind") == "openapi" {
                            self.ui.connection_editor.schema =
                                text_editor::Content::with_text(&text);
                            self.ui.connection_editor.notice =
                                "Schema imported. Review it before saving.".into();
                        }
                    }
                    Ok(None) => {}
                    Err(error) => self.ui.connection_editor.error = error,
                }
            }
            Edit::Open(id) => {
                self.seed_connection_draft(id);
                if id.is_none() || self.ui.connection_editor.id == id {
                    self.ui.overlay = Some(Overlay::ConnectionEditor);
                    self.ui.route = super::state::Route::Settings("connections".into());
                }
            }
            Edit::Load(id) => self.seed_connection_draft(Some(id)),
            Edit::Rule(key, value) => {
                let tool = field(self, "rule_tool").to_string();
                self.connection_editor_edit(Edit::ToolRule(tool, key, value));
            }
            Edit::UseSuggestions => {
                if self.ui.connection_editor.busy {
                    return;
                }
                let draft = &mut self.ui.connection_editor;
                for tool in &draft.tools {
                    let (Some(name), Some(suggested)) =
                        (tool["name"].as_str(), tool["suggested_access"].as_str())
                    else {
                        continue;
                    };
                    let rules = &mut draft.config["rules"];
                    if suggested == "unknown"
                        || rules[name]["access"].as_str().unwrap_or("unknown") != "unknown"
                    {
                        continue;
                    }
                    if rules[name].is_object() {
                        rules[name]["access"] = json!(suggested);
                    } else {
                        rules[name] = json!({ "access": suggested });
                    }
                }
            }
            Edit::ToolRule(tool, key, value) => {
                if self.ui.connection_editor.busy {
                    return;
                }
                if tool.is_empty()
                    || !self
                        .ui
                        .connection_editor
                        .tools
                        .iter()
                        .any(|candidate| candidate["name"].as_str() == Some(&tool))
                {
                    return;
                }
                if key == "access" && !["unknown", "read", "write"].contains(&value.as_str())
                    || key == "policy"
                        && !["inherit", "allow", "approve", "deny"].contains(&value.as_str())
                    || !["access", "policy"].contains(&key.as_str())
                {
                    return;
                }
                let rules = &mut self.ui.connection_editor.config["rules"];
                if rules[&tool].is_null() {
                    rules[&tool] = json!({"access":"unknown"});
                }
                if key == "policy" && value == "inherit" {
                    rules[&tool].as_object_mut().unwrap().remove("policy");
                } else {
                    rules[&tool][&key] = json!(value);
                }
            }
            Edit::Schema(action) => {
                if !self.ui.connection_editor.busy {
                    self.ui.connection_editor.schema.perform(action);
                }
            }
            Edit::Save => {
                if self.ui.connection_editor.busy
                    || self.ui.connection_editor.file_busy
                    || !matches!(self.ui.overlay, Some(Overlay::ConnectionEditor))
                {
                    return;
                }
                let config = match config(self) {
                    Ok(value) => value,
                    Err(error) => {
                        self.ui.connection_editor.error = error;
                        return;
                    }
                };
                let credential = if self.ui.connection_editor.id.is_some() {
                    match credential(self) {
                        Ok(value) => value,
                        Err(error) => {
                            self.ui.connection_editor.error = error;
                            return;
                        }
                    }
                } else {
                    None
                };
                let draft = &mut self.ui.connection_editor;
                draft.error.clear();
                draft.busy = true;
                let generation = draft.generation;
                let (method, path, mut body) = if let Some(id) = draft.id {
                    (
                        "PUT",
                        format!("api/connections/{id}"),
                        json!({"revision":draft.revision,"config":config}),
                    )
                } else {
                    ("POST", "api/connections".into(), config)
                };
                if let Some(credential) = credential {
                    body["credential"] = credential;
                }
                self.api(
                    Request::ConnectionSave(generation),
                    method,
                    &path,
                    Some(body),
                );
            }
        }
    }
}
fn pick<'a>(
    app: &'a App,
    key: &str,
    label: &'a str,
    choices: Vec<super::spawn::Choice>,
) -> Element<'a, Message> {
    let selected = choices
        .iter()
        .find(|choice| choice.id == field(app, key))
        .cloned();
    let key = format!("connection-edit:{key}");
    column![
        super::shell::txt(app.ui.design, label, 12.0),
        super::select::pick_list(choices, selected, move |choice| Message::Ui(Action::Field(
            key.clone(),
            choice.id
        )))
        .padding([4, 8])
        .text_size(12)
    ]
    .spacing(5)
    .into()
}
pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let draft = &app.ui.connection_editor;
    let projects = app
        .projects
        .values()
        .map(|project| super::spawn::Choice {
            id: project.id.to_string(),
            label: project.name.clone(),
        })
        .collect();
    let kinds = [("mcp", "MCP server"), ("openapi", "REST API")]
        .into_iter()
        .map(|(id, label)| super::spawn::Choice {
            id: id.into(),
            label: label.into(),
        })
        .collect();
    let mut body = column![
        forms::input(app, "connection-edit:name", "Name", "", false),
        pick(app, "project", "Project", projects),
        pick(app, "kind", "Kind", kinds),
        forms::input(app, "connection-edit:endpoint", "Endpoint", "", false)
    ]
    .spacing(12);
    if field(app, "kind") == "openapi" {
        body = body.push(forms::action(
            app,
            "Import OpenAPI file",
            Action::ConnectionEditor(Edit::ImportSchema),
            draft.busy || draft.file_busy,
        ));
        body = body
            .push(forms::input(
                app,
                "connection-edit:schema_url",
                "OpenAPI URL",
                "",
                false,
            ))
            .push(forms::action(
                app,
                "Import OpenAPI URL",
                Action::ConnectionEditor(Edit::ImportUrl),
                draft.busy || draft.file_busy || field(app, "schema_url").trim().is_empty(),
            ));
        body = body
            .push(super::shell::txt(d, "OpenAPI schema (JSON)", 12.0))
            .push(
                text_editor(&draft.schema)
                    .height(180)
                    .font(super::design::MONO)
                    .size(12)
                    .style(super::design::editor)
                    .on_action(|action| {
                        Message::Ui(Action::ConnectionEditor(Edit::Schema(action)))
                    }),
            );
    }
    if draft.id.is_some() {
        let modes = [
            ("keep", "Keep unchanged"),
            ("none", "None (clear stored credential)"),
            ("bearer", "Bearer token"),
            ("api_key", "API key header"),
            ("basic", "Basic"),
            ("oauth", "OAuth"),
        ]
        .into_iter()
        .map(|(id, label)| super::spawn::Choice {
            id: id.into(),
            label: label.into(),
        })
        .collect();
        body = body.push(pick(app, "auth", "Credentials", modes));
        match field(app, "auth") {
            "oauth" => {
                body = body.push(super::connection_oauth::fields(app));
            }
            "api_key" => {
                body = body
                    .push(forms::input(
                        app,
                        "connection-edit:header",
                        "Header name",
                        "X-API-Key",
                        false,
                    ))
                    .push(forms::input(
                        app,
                        "connection-edit:secret",
                        "API key",
                        "",
                        true,
                    ));
            }
            "basic" => {
                body = body
                    .push(forms::input(
                        app,
                        "connection-edit:username",
                        "Username",
                        "",
                        false,
                    ))
                    .push(forms::input(
                        app,
                        "connection-edit:secret",
                        "Password",
                        "",
                        true,
                    ));
            }
            "bearer" => {
                body = body.push(forms::input(
                    app,
                    "connection-edit:secret",
                    "Bearer token",
                    "",
                    true,
                ));
            }
            _ => {}
        }
    }
    body = body.push(super::shell::txt(d, "Default tool policies", 13.0));
    for (key, label) in [
        ("read_policy", "Read tools"),
        ("write_policy", "Write tools"),
        ("unknown_policy", "Unclassified tools"),
    ] {
        let choices = [
            ("allow", "Always allow"),
            ("approve", "Require approval"),
            ("deny", "Deny"),
        ]
        .into_iter()
        .map(|(id, label)| super::spawn::Choice {
            id: id.into(),
            label: label.into(),
        })
        .collect();
        body = body.push(pick(app, key, label, choices));
    }
    if !draft.tools.is_empty() {
        let tools = draft
            .tools
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .map(|name| super::spawn::Choice {
                id: name.into(),
                label: name.into(),
            })
            .collect();
        body = body.push(pick(app, "rule_tool", "Tool override", tools));
        let name = field(app, "rule_tool");
        if !name.is_empty() {
            let rule = &draft.config["rules"][name];
            for (key, label, values, current) in [
                (
                    "access",
                    "Access classification",
                    vec![
                        ("unknown", "Unclassified"),
                        ("read", "Read"),
                        ("write", "Write"),
                    ],
                    rule["access"].as_str().unwrap_or("unknown"),
                ),
                (
                    "policy",
                    "Tool policy",
                    vec![
                        ("inherit", "Use default"),
                        ("allow", "Always allow"),
                        ("approve", "Require approval"),
                        ("deny", "Deny"),
                    ],
                    rule["policy"].as_str().unwrap_or("inherit"),
                ),
            ] {
                let choices: Vec<_> = values
                    .into_iter()
                    .map(|(id, label)| super::spawn::Choice {
                        id: id.into(),
                        label: label.into(),
                    })
                    .collect();
                let selected = choices.iter().find(|choice| choice.id == current).cloned();
                body = body.push(
                    column![
                        super::shell::txt(d, label, 12.0),
                        super::select::pick_list(choices, selected, move |choice| Message::Ui(
                            Action::ConnectionEditor(Edit::Rule(key.into(), choice.id))
                        ))
                        .padding([4, 8])
                        .text_size(12)
                    ]
                    .spacing(5),
                );
            }
        }
        body=body.push(super::shell::txt(d,"Schema suggestions do not classify a tool. Choose its access explicitly; Use default follows that access class's policy.",11.0).color(d.color("muted")));
    }
    if !draft.notice.is_empty() {
        body = body.push(super::shell::txt(d, &draft.notice, 12.0).color(d.color("green")));
    }
    if !draft.error.is_empty() {
        body = body.push(super::shell::txt(d, &draft.error, 12.0).color(d.color("red")));
    }
    body=body.push(super::shell::txt(d,"Saving stores the service configuration. Credentials, testing, policies, and activation are separate steps.",12.0).color(d.color("muted")));
    body.push(forms::action(
        app,
        if draft.busy {
            "Saving…"
        } else {
            "Save draft"
        },
        Action::ConnectionEditor(Edit::Save),
        draft.busy,
    ))
    .into()
}
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    #[test]
    fn schema_url_import_updates_only_its_current_draft_without_saving_the_connection() {
        let (mut app, _) = App::boot();
        app.connection_editor_edit(Edit::Open(None));
        app.ui
            .fields
            .insert("connection-edit:kind".into(), "openapi".into());
        app.ui.fields.insert(
            "connection-edit:schema_url".into(),
            "file:///tmp/schema".into(),
        );
        let before = app.ui.next_request;
        app.connection_editor_edit(Edit::ImportUrl);
        assert_eq!(app.ui.next_request, before);
        app.ui.fields.insert(
            "connection-edit:schema_url".into(),
            "http://127.0.0.1:46330/schema".into(),
        );
        app.connection_editor_edit(Edit::ImportUrl);
        let pending = app.ui.next_request - 1;
        assert!(app.ui.connection_editor.file_busy);
        app.connection_editor_edit(Edit::Save);
        assert_eq!(app.ui.next_request - 1, pending);
        app.api_result(pending, Ok(std::sync::Arc::new(json!({"openapi":"3.0.3"}))));
        assert!(!app.ui.connection_editor.file_busy);
        assert!(app.ui.connection_editor.schema.text().contains("3.0.3"));
        assert_eq!(app.ui.next_request - 1, pending);
        assert!(app.ui.connection_editor.id.is_none());
        app.connection_editor_edit(Edit::ImportUrl);
        let pending = app.ui.next_request - 1;
        app.connection_editor_edit(Edit::Open(None));
        app.api_result(pending, Ok(std::sync::Arc::new(json!({"openapi":"stale"}))));
        assert_eq!(app.ui.connection_editor.schema.text(), "");
    }
    #[test]
    fn schema_file_cancel_and_stale_replies_preserve_the_active_draft() {
        let (mut app, _) = App::boot();
        app.connection_editor_edit(Edit::Open(None));
        app.ui
            .fields
            .insert("connection-edit:kind".into(), "openapi".into());
        app.ui.connection_editor.schema = text_editor::Content::with_text("original");
        let epoch = app.backend.epoch.load(std::sync::atomic::Ordering::Relaxed);
        let generation = app.ui.connection_editor.generation;
        app.connection_editor_edit(Edit::SchemaFile(epoch, generation, Ok(None)));
        assert_eq!(app.ui.connection_editor.schema.text(), "original");
        app.connection_editor_edit(Edit::SchemaFile(
            epoch.wrapping_add(1),
            generation,
            Ok(Some("stale".into())),
        ));
        assert_eq!(app.ui.connection_editor.schema.text(), "original");
        app.connection_editor_edit(Edit::SchemaFile(
            epoch,
            generation,
            Ok(Some("imported".into())),
        ));
        assert_eq!(app.ui.connection_editor.schema.text(), "imported");
        app.connection_editor_edit(Edit::Open(None));
        let current = app.ui.connection_editor.generation;
        app.connection_editor_edit(Edit::SchemaFile(
            epoch,
            generation,
            Ok(Some("old dialog".into())),
        ));
        assert_eq!(app.ui.connection_editor.generation, current);
        assert_eq!(app.ui.connection_editor.schema.text(), "");
    }
    #[test]
    fn a_tool_rule_edits_the_named_tool_and_ignores_unknown_ones() {
        let (mut app, _) = App::boot();
        app.ui.connection_editor.tools = vec![json!({"name":"get"})];
        app.ui.connection_editor.config["rules"] = json!({});
        app.connection_editor_edit(Edit::ToolRule("get".into(), "access".into(), "read".into()));
        app.connection_editor_edit(Edit::ToolRule("get".into(), "policy".into(), "deny".into()));
        app.connection_editor_edit(Edit::ToolRule(
            "nope".into(),
            "access".into(),
            "read".into(),
        ));
        assert_eq!(
            app.ui.connection_editor.config["rules"],
            json!({"get":{"access":"read","policy":"deny"}})
        );
    }
    #[test]
    fn the_document_summary_counts_http_operations() {
        assert_eq!(document_summary("  "), "No document yet");
        assert_eq!(document_summary("{nope"), "Not valid JSON");
        assert_eq!(
            document_summary(
                r#"{"paths":{"/a":{"get":{},"POST":{},"parameters":[]},"/b":{"delete":{}}}}"#
            ),
            "3 operations · 1 KB"
        );
    }
    #[test]
    fn suggestions_classify_only_unclassified_tools_and_keep_their_overrides() {
        let (mut app, _) = App::boot();
        app.ui.connection_editor.tools = vec![
            json!({"name":"get","suggested_access":"read"}),
            json!({"name":"put","suggested_access":"write"}),
            json!({"name":"odd","suggested_access":"unknown"}),
            json!({"name":"set","suggested_access":"write"}),
        ];
        app.ui.connection_editor.config["rules"] =
            json!({"put":{"access":"unknown","policy":"deny"},"set":{"access":"read"}});
        app.connection_editor_edit(Edit::UseSuggestions);
        assert_eq!(
            app.ui.connection_editor.config["rules"],
            json!({"get":{"access":"read"},"put":{"access":"write","policy":"deny"},"set":{"access":"read"}})
        );
    }
    #[test]
    fn reseeding_keeps_the_open_step_and_adopts_the_saved_rules() {
        let (mut app, _) = App::boot();
        app.ui.pages.insert(
            "connection:5".into(),
            json!({"id":5,"revision":2,"config":{"name":"S","project_id":1,"kind":"mcp","endpoint":"http://127.0.0.1:9","schema":null,"read_policy":"allow","write_policy":"approve","unknown_policy":"approve","rules":{"get":{"access":"read","policy":"deny"}},"oauth":null},"tools":[{"name":"get"}]}),
        );
        app.connection_editor_edit(Edit::Load(5));
        app.ui.connection_editor.config["rules"] = json!({});
        app.ui
            .fields
            .insert("connection-edit:tab".into(), "policy".into());
        app.reseed_connection_draft(5);
        assert_eq!(app.ui.fields["connection-edit:tab"], "policy");
        assert_eq!(
            app.ui.connection_editor.config["rules"]["get"]["policy"],
            "deny"
        );
    }
    #[test]
    fn tool_rules_change_only_the_selected_override_and_inherit_removes_policy() {
        let (mut app, _) = App::boot();
        app.connection_editor_edit(Edit::Open(None));
        app.ui.connection_editor.tools = vec![
            json!({"name":"get","suggested_access":"read"}),
            json!({"name":"put"}),
        ];
        app.ui.connection_editor.config["rules"] =
            json!({"put":{"access":"write","policy":"deny"}});
        app.ui
            .fields
            .insert("connection-edit:rule_tool".into(), "get".into());
        app.connection_editor_edit(Edit::Rule("policy".into(), "allow".into()));
        assert_eq!(
            app.ui.connection_editor.config["rules"]["get"]["access"],
            "unknown"
        );
        app.connection_editor_edit(Edit::Rule("access".into(), "read".into()));
        app.connection_editor_edit(Edit::Rule("policy".into(), "inherit".into()));
        assert!(app.ui.connection_editor.config["rules"]["get"]
            .get("policy")
            .is_none());
        assert_eq!(
            app.ui.connection_editor.config["rules"]["put"],
            json!({"access":"write","policy":"deny"})
        );
        app.ui
            .fields
            .insert("connection-edit:rule_tool".into(), "missing".into());
        app.connection_editor_edit(Edit::Rule("access".into(), "read".into()));
        assert!(app.ui.connection_editor.config["rules"]
            .get("missing")
            .is_none());
    }
    #[test]
    fn credential_changes_are_explicit_and_keep_omits_secrets() {
        let (mut app, _) = App::boot();
        app.ui
            .fields
            .insert("connection-edit:secret".into(), "fixture-only".into());
        assert_eq!(credential(&app).unwrap(), None);
        app.ui
            .fields
            .insert("connection-edit:auth".into(), "none".into());
        assert_eq!(credential(&app).unwrap(), Some(json!({"mode":"none"})));
        app.ui
            .fields
            .insert("connection-edit:auth".into(), "bearer".into());
        assert_eq!(
            credential(&app).unwrap(),
            Some(json!({"mode":"bearer","token":"fixture-only"}))
        );
        app.ui.fields.remove("connection-edit:secret");
        assert!(credential(&app).is_err());
        app.ui
            .fields
            .insert("connection-edit:auth".into(), "keep".into());
        assert_eq!(credential(&app).unwrap(), None);
    }
    #[test]
    fn edits_preserve_policy_and_oauth_and_rejected_revisions_keep_the_draft() {
        let (mut app, _) = App::boot();
        app.projects.insert(
            4,
            pm_protocol::domain::Project {
                id: 4,
                bucket_id: 1,
                name: "Fixture".into(),
                path: String::new(),
                permission_mode: pm_protocol::domain::PermissionMode::Default,
                default_agent: None,
                model_profile_id: None,
                worker_id: None,
                allowed_worker_ids: Vec::new(),
                worker_paths: Vec::new(),
            },
        );
        let original = json!({"name":"Service","project_id":4,"kind":"mcp","endpoint":"http://127.0.0.1:9000","schema":null,"read_policy":"deny","write_policy":"approve","unknown_policy":"deny","rules":{"get":{"access":"read","policy":"approve"}},"oauth":{"client_id":"fixture"}});
        app.ui.pages.insert(
            "connection:8".into(),
            json!({"id":8,"revision":7,"config":original}),
        );
        app.connection_editor_edit(Edit::Open(Some(8)));
        app.ui
            .fields
            .insert("connection-edit:name".into(), "Edited".into());
        let next = config(&app).unwrap();
        assert_eq!(next["rules"], original["rules"]);
        assert_eq!(next["oauth"], original["oauth"]);
        assert_eq!(next["read_policy"], "deny");
        app.connection_editor_edit(Edit::Save);
        let request = app.ui.next_request - 1;
        app.api_result(request, Err("revision conflict".into()));
        assert_eq!(app.ui.connection_editor.revision, 7);
        assert_eq!(field(&app, "name"), "Edited");
        assert!(!app.ui.connection_editor.busy);
        assert_eq!(app.ui.connection_editor.error, "revision conflict");
        app.connection_editor_edit(Edit::Save);
        let request = app.ui.next_request - 1;
        let _ = app.ui_update(Action::CloseOverlay);
        app.api_result(
            request,
            Ok(std::sync::Arc::new(
                json!({"id":8,"revision":8,"config":next}),
            )),
        );
        assert!(app.ui.overlay.is_none());
        assert_eq!(app.ui.pages["connection:8"]["revision"], 7);
        app.connection_editor_edit(Edit::Open(Some(8)));
        app.ui.fields.insert(
            "connection-action-message:8".into(),
            "Old test result".into(),
        );
        app.ui
            .fields
            .insert("connection-action-error:8".into(), "Old failure".into());
        app.connection_editor_edit(Edit::Save);
        app.api_result(
            app.ui.next_request - 1,
            Ok(std::sync::Arc::new(
                json!({"id":8,"revision":8,"config":original}),
            )),
        );
        assert!(!app.ui.fields.contains_key("connection-action-message:8"));
        assert!(!app.ui.fields.contains_key("connection-action-error:8"));
        assert!(!app
            .ui
            .fields
            .keys()
            .any(|key| key.starts_with("connection-edit:")));
    }
    #[test]
    fn blank_configuration_cannot_be_saved_and_duplicate_submissions_do_not_queue() {
        let (mut app, _) = App::boot();
        app.connection_editor_edit(Edit::Open(None));
        let before = app.ui.next_request;
        app.connection_editor_edit(Edit::Save);
        assert_eq!(app.ui.next_request, before);
        assert!(!app.ui.connection_editor.error.is_empty());
        app.ui.connection_editor.busy = true;
        app.connection_editor_edit(Edit::Save);
        assert_eq!(app.ui.next_request, before);
    }
}

const CRUMBS_SIZE: f32 = 11.0;
const CRUMBS_GAP: f32 = 10.0;
const HEAD_GAP: f32 = 16.0;
const HEAD_TITLE_SIZE: f32 = 20.0;
const BAR_PADDING: [f32; 2] = [11.0, 14.0];
const BAR_GAP: f32 = 14.0;
const TABS_GAP: f32 = 14.0;
const TAB_PADDING: [f32; 2] = [8.0, 14.0];
const TAB_SIZE: f32 = 12.0;
const TAB_NOTE_SIZE: f32 = 11.0;
const TAB_BAR: f32 = 2.0;
const PANEL_TAB_SIZE: f32 = 11.0;
const PANEL_TAB_PADDING: [f32; 2] = [8.0, 9.0];
const PANEL_TABS_INSET: f32 = 6.0;
const PANEL_HEAD_PADDING: [f32; 2] = [10.0, 14.0];
const PANEL_KICKER_SIZE: f32 = 10.0;
const PANEL_TITLE_SIZE: f32 = 14.0;
const PANEL_NOTE_SIZE: f32 = 11.0;
const PANEL_NOTE_PADDING: [f32; 2] = [7.0, 14.0];
const PANEL_BODY_PADDING: f32 = 14.0;
const PANEL_LEDE_SIZE: f32 = 12.0;
const PANEL_LEDE_MARGIN: [f32; 2] = [2.0, 12.0];
const PANEL_FOOT_PADDING: [f32; 2] = [10.0, 14.0];
const MARK_SIZE: f32 = 16.0;
const MARK_TEXT: f32 = 9.0;
const MARK_PADDING: f32 = 3.0;
const CARD_PADDING: [f32; 2] = [16.0, 18.0];
const CARD_TITLE_SIZE: f32 = 14.0;
const CARD_LEDE_GAP: [f32; 2] = [3.0, 14.0];
const KIND_PADDING: [f32; 2] = [10.0, 12.0];
const KIND_GAP: f32 = 10.0;
const KIND_MIN: f32 = 200.0;
const FIELD_MIN: f32 = 240.0;
const FIELD_GAPS: [f32; 2] = [12.0, 16.0];
const FIELD_LABEL_SIZE: f32 = 10.0;
const FIELD_INPUT_PADDING: [f32; 2] = [5.0, 9.0];
const FIELD_INPUT_SIZE: f32 = 12.0;
const SETTINGS_NAV_WIDTH: f32 = 236.0;
const SEG_SIZE: f32 = 11.0;
const SEG_PADDING: [f32; 2] = [4.0, 11.0];
const SEG_HEIGHT: f32 = 24.5;
const TEST_PADDING: [f32; 2] = [10.0, 12.0];
const TEST_RADIUS: f32 = 3.0;
const TEST_GAP: f32 = 14.0;
/// `.cx-test`'s row gap when its note wraps under the heading.
const TEST_WRAP_GAP: f32 = 8.0;
const PANEL_TEST_BUTTON_GAP: f32 = 12.0;
/// `.cx-lede` is capped at 70ch.
const LEDE_CHARS: f32 = 70.0;
/// `.cx-fields-three` and the 14px under it.
const POLICY_COLUMNS: usize = 3;
const POLICY_GAP: f32 = 14.0;
/// The inline Test connection button sits in the note's last line box,
/// about a pixel under the text when it wraps.
const POLICY_NOTE_WRAP_GAP: f32 = 1.0;

/// Columns a CSS `repeat(auto-fit, minmax(min, 1fr))` grid makes of `width`.
pub fn auto_fit(width: f32, min: f32, gap: f32, items: usize) -> usize {
    let fits = ((width + gap) / (min + gap)).floor().max(1.0) as usize;
    fits.min(items.max(1))
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Service,
    Credentials,
    Policy,
}

/// The gap between a `.cx-field` label and its control.
pub(super) const FIELD_GAP: f32 = 4.0;
const MORE_FIELDS_GAP: f32 = 10.0;
const ARGUMENTS_ROWS: f32 = 3.0;
const SCHEMA_ROWS: f32 = 6.0;
const REPLACE_SUMMARY_SIZE: f32 = 12.0;
const MORE_TOP: f32 = 14.0;
const HTTP_METHODS: [&str; 8] = [
    "get", "put", "post", "delete", "patch", "head", "options", "trace",
];
const BYTES_PER_KB: usize = 1024;

/// "12 operations · 34 KB", or why the pasted document cannot be counted.
fn document_summary(text: &str) -> String {
    if text.trim().is_empty() {
        return "No document yet".into();
    }
    let Ok(document) = serde_json::from_str::<Value>(text) else {
        return "Not valid JSON".into();
    };
    let operations: usize = document["paths"]
        .as_object()
        .into_iter()
        .flat_map(|paths| paths.values())
        .filter_map(Value::as_object)
        .map(|item| {
            item.keys()
                .filter(|key| HTTP_METHODS.contains(&key.to_lowercase().as_str()))
                .count()
        })
        .sum();
    let size = (text.len() as f64 / BYTES_PER_KB as f64).round().max(1.0);
    format!(
        "{operations} {} · {size} KB",
        if operations == 1 {
            "operation"
        } else {
            "operations"
        }
    )
}
const PRE_SIZE: f32 = 11.0;
const PRE_PADDING: f32 = 10.0;
const SMALL_NOTE_SIZE: f32 = 11.0;
const TEST_LIST_GAP: f32 = 18.0;
const TOOL_SELECT_TEXT: f32 = 12.0;
const TOOL_SELECT_CHROME: f32 = 34.0;
const TOOL_NAME_SIZE: f32 = 14.0;
const TOOL_HEAD_GAP: f32 = 10.0;

pub(super) fn labeled<'a>(
    d: design::Design,
    label: &str,
    control: Element<'a, Message>,
) -> Element<'a, Message> {
    wizard_field(d, label, control)
}

/// A `.cx-field select` with a placeholder for no choice.
pub(super) fn field_select<'a>(
    app: &App,
    choices: Vec<super::spawn::Choice>,
    selected: &str,
    placeholder: &str,
    on_select: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let current = choices.iter().find(|choice| choice.id == selected).cloned();
    super::kit::native_select(
        super::select::pick_list(choices, current, move |choice| on_select(choice.id))
            .placeholder(placeholder.to_owned())
            .width(Fill)
            .font(d.font())
            .text_size(FIELD_INPUT_SIZE)
            .text_line_height(iced::widget::text::LineHeight::Relative(1.5))
            .padding(select_padding())
            .style(design::field_select)
            .menu_style(design::menu),
        d,
    )
}

/// Chromium indents a select's text 4px past its padding.
fn select_padding() -> iced::Padding {
    const MENULIST_INSET: f32 = 4.0;
    let padding = design::inside_border(FIELD_INPUT_PADDING, 1.0);
    iced::Padding {
        left: padding.left + MENULIST_INSET,
        ..padding
    }
}

/// A three-row `.cx-field textarea` in the monospace face, with its grip.
pub(super) fn field_editor<'a>(
    d: design::Design,
    content: &'a text_editor::Content,
    on_action: impl Fn(text_editor::Action) -> Message + 'a,
) -> Element<'a, Message> {
    field_editor_rows(d, content, ARGUMENTS_ROWS, on_action)
}

/// [`field_editor`] showing `rows` lines.
fn field_editor_rows<'a>(
    d: design::Design,
    content: &'a text_editor::Content,
    rows: f32,
    on_action: impl Fn(text_editor::Action) -> Message + 'a,
) -> Element<'a, Message> {
    iced::widget::stack![
        text_editor(content)
            .height(rows * FIELD_INPUT_SIZE * 1.5 + 2.0 * (FIELD_INPUT_PADDING[0] + 1.0))
            .font(design::MONO)
            .size(FIELD_INPUT_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(1.5))
            .padding(design::inside_border(FIELD_INPUT_PADDING, 1.0))
            .style(design::field_editor)
            .on_action(on_action),
        container(super::kit::native_glyph(d, super::kit::NativeGlyph::Grip))
            .width(Fill)
            .height(Fill)
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::alignment::Vertical::Bottom)
            .padding(super::kit::GRIP_INSET),
    ]
    .into()
}

/// A `pre` block on the page background.
pub(super) fn pre<'a>(d: design::Design, value: String) -> Element<'a, Message> {
    container(
        super::shell::txt(d, value, PRE_SIZE)
            .font(design::MONO)
            .color(d.color("text")),
    )
    .padding(PRE_PADDING)
    .width(Fill)
    .style(move |_| iced::widget::container::Style {
        background: Some(d.color("bg").into()),
        border: iced::Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-field").into(),
        },
        ..Default::default()
    })
    .into()
}

/// The width inside the setup card.
fn editor_inner(app: &App) -> f32 {
    let pad = app.ui.design.padding("page-pad");
    super::sheet::page_width(app)
        - SETTINGS_NAV_WIDTH
        - pad.left
        - pad.right
        - 2.0
        - 2.0 * CARD_PADDING[1]
}

/// `.cx-more`: a muted note above more fields, 14px under what precedes it.
pub(super) fn more<'a>(
    app: &App,
    note: &str,
    cells: Vec<(Element<'a, Message>, bool)>,
    inner: f32,
) -> Element<'a, Message> {
    let d = app.ui.design;
    column![
        super::shell::txt(d, note.to_owned(), SMALL_NOTE_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(1.5))
            .color(d.color("muted")),
        grid(
            cells,
            auto_fit(inner, FIELD_MIN, FIELD_GAPS[1], 3),
            FIELD_GAPS
        ),
    ]
    .spacing(MORE_FIELDS_GAP)
    .into()
}

fn wizard_field<'a>(
    d: design::Design,
    label: &str,
    control: Element<'a, Message>,
) -> Element<'a, Message> {
    column![
        super::shell::txt(d, d.label(label), FIELD_LABEL_SIZE)
            .font(d.font())
            .line_height(iced::widget::text::LineHeight::Relative(1.5))
            .color(d.color("muted")),
        control,
    ]
    .spacing(4)
    .into()
}

fn wizard_input<'a>(app: &App, key: &str) -> Element<'a, Message> {
    let d = app.ui.design;
    let full = format!("connection-edit:{key}");
    super::field_ring::field_ring(
        super::controls::input("", field(app, key))
            .font(d.font())
            .size(FIELD_INPUT_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(1.5))
            .padding(design::inside_border(FIELD_INPUT_PADDING, 1.0))
            .style(design::field_input)
            .width(Fill)
            .on_input(move |value| Message::Ui(Action::Field(full.clone(), value))),
    )
    .into()
}

fn wizard_secret<'a>(app: &App, key: &str) -> Element<'a, Message> {
    let d = app.ui.design;
    let full = format!("connection-edit:{key}");
    super::field_ring::field_ring(
        super::controls::input("", field(app, key))
            .secure(true)
            .font(d.font())
            .size(FIELD_INPUT_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(1.5))
            .padding(design::inside_border(FIELD_INPUT_PADDING, 1.0))
            .style(design::field_input)
            .width(Fill)
            .on_input(move |value| Message::Ui(Action::Field(full.clone(), value))),
    )
    .into()
}

/// `.cx-tabs`: each step's mark, label and summary, the open one underlined
/// in amber. The panel's compact strip drops the summaries, sets the labels
/// at 11px, and insets the row 6px on the panel tint.
fn tab_strip<'a>(
    d: design::Design,
    step: Step,
    tabs: [(Step, (Mark, String), &'static str, &'static str); 3],
    compact: bool,
) -> Element<'a, Message> {
    let mut strip = row![].spacing(2);
    for (tab, (state, note), label, key) in tabs {
        let on = tab == step;
        let mut face = row![
            mark(d, state),
            super::shell::txt(d, label, if compact { PANEL_TAB_SIZE } else { TAB_SIZE })
                .color(d.color(if on { "bright" } else { "muted" })),
        ]
        .spacing(7)
        .align_y(iced::Center);
        if !compact {
            face = face.push(super::shell::txt(d, note, TAB_NOTE_SIZE).color(d.color("muted")));
        }
        strip = strip.push(
            column![
                super::controls::button(face)
                    .padding(if compact {
                        PANEL_TAB_PADDING
                    } else {
                        TAB_PADDING
                    })
                    .style(|_, _| iced::widget::button::Style::default())
                    .on_press(Message::Ui(Action::Field(
                        "connection-edit:tab".into(),
                        key.into()
                    ))),
                container(space::horizontal())
                    .width(Fill)
                    .height(TAB_BAR)
                    .style(move |_| iced::widget::container::Style {
                        background: on.then(|| d.color("amber").into()),
                        ..Default::default()
                    }),
            ]
            .width(iced::Shrink),
        );
    }
    let strip: Element<'_, Message> = if compact {
        container(strip)
            .padding([0.0, PANEL_TABS_INSET])
            .width(Fill)
            .style(move |_| d.surface("panel"))
            .into()
    } else {
        strip.into()
    };
    column![
        strip,
        container(space::horizontal())
            .width(Fill)
            .height(1)
            .style(move |_| d.surface("line")),
    ]
    .into()
}

/// The setup editor as the session panel shows it: a kicker head with the
/// connection's state, the agent's note, compact step tabs, the open step at
/// panel width, and Save draft and Activate at the foot.
pub fn panel(app: &App, dismiss: Message) -> Element<'_, Message> {
    let d = app.ui.design;
    let draft = &app.ui.connection_editor;
    let Some(id) = draft.id else {
        return space::vertical().height(0).into();
    };
    let stored = app.ui.pages.get(&format!("connection:{id}"));
    let active = stored.is_some_and(|value| value["active"].as_bool() == Some(true));
    let tested = stored.is_some_and(|value| {
        value["tested_revision"]
            .as_u64()
            .is_some_and(|tested| value["revision"].as_u64() == Some(tested))
    });
    let verify_optional =
        stored.is_some_and(|value| value["config"]["kind"].as_str() == Some("openapi"));
    let step = match field(app, "tab") {
        "credentials" => Step::Credentials,
        "policy" => Step::Policy,
        _ => Step::Service,
    };
    let name = match field(app, "name") {
        "" => "Connection".to_owned(),
        name => name.to_owned(),
    };
    let title_font = d.weight(iced::font::Weight::Bold);
    let badge = if active && tested {
        super::cx::badge(d, "active", super::cx::Tone::Ok)
    } else if active {
        super::cx::badge(d, "active · unverified", super::cx::Tone::Pending)
    } else {
        super::cx::badge(d, "draft", super::cx::Tone::Muted)
    };
    let head = container(
        row![
            column![
                super::shell::txt(d, d.label("Connection setup"), PANEL_KICKER_SIZE)
                    .font(d.font())
                    .line_height(iced::widget::text::LineHeight::Relative(1.35))
                    .color(d.color("muted")),
                row![
                    super::shell::txt(d, name, PANEL_TITLE_SIZE)
                        .font(title_font)
                        .line_height(iced::widget::text::LineHeight::Relative(1.5))
                        .color(d.color("bright")),
                    badge,
                ]
                .spacing(super::ellipsis::width(" ", PANEL_TITLE_SIZE, title_font))
                .align_y(iced::Center),
            ],
            space::horizontal(),
            super::shell::btn(
                d,
                "Open page",
                Some(Message::Ui(Action::ConnectionEditor(Edit::OpenAt(
                    Some(id),
                    field(app, "tab").to_owned(),
                )))),
                false,
            ),
            super::shell::btn(d, "✕", Some(dismiss), false),
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .padding(PANEL_HEAD_PADDING)
    .width(Fill)
    .style(move |_| d.surface("panel"));
    let rule = |token: &'static str| {
        container(space::horizontal())
            .width(Fill)
            .height(1)
            .style(move |_| d.surface(token))
    };
    let note = container(
        super::shell::txt(d, "Prepared by this session's agent.", PANEL_NOTE_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(1.5))
            .color(d.color("info-text")),
    )
    .padding(PANEL_NOTE_PADDING)
    .width(Fill)
    .style(move |_| d.surface("info-bg"));
    let kind = if field(app, "kind") == "openapi" {
        "openapi"
    } else {
        "mcp"
    };
    let project_name = field(app, "project")
        .parse::<u64>()
        .ok()
        .and_then(|id| app.projects.get(&id))
        .map(|project| project.name.clone())
        .unwrap_or_default();
    let [service, credentials, policy] =
        tab_states(stored, kind, &draft.config["rules"], &project_name);
    let tabs = tab_strip(
        d,
        step,
        [
            (Step::Service, service, "Service", "service"),
            (Step::Credentials, credentials, "Credentials", "credentials"),
            (Step::Policy, policy, "Policy", "policy"),
        ],
        true,
    );
    let inner = app.ui.session_panel_width - 1.0 - 2.0 * PANEL_BODY_PADDING;
    let mut aside = None;
    let (_, lede, body) = match step {
        Step::Service => service_step(app, inner, true),
        Step::Credentials => credentials_step(app, inner, &mut aside, true),
        Step::Policy => {
            let (title, _, body) = policy_step(app, true, inner);
            let body = match stored
                .and_then(|value| super::connection_proposals::view(app, id, value, inner))
            {
                Some(review) => column![review, body].spacing(POLICY_GAP).into(),
                None => body,
            };
            (title, "What agents may do without asking.", body)
        }
    };
    let body = super::scroll_fade::fade(
        &app.ui.scroll_fade,
        "connection-panel",
        scrollable(
            column![
                container(
                    super::shell::txt(d, lede.to_owned(), PANEL_LEDE_SIZE)
                        .line_height(iced::widget::text::LineHeight::Relative(1.5))
                        .color(d.color("muted"))
                )
                .padding(iced::Padding {
                    top: PANEL_LEDE_MARGIN[0],
                    bottom: PANEL_LEDE_MARGIN[1],
                    ..Default::default()
                }),
                body,
            ]
            .padding(PANEL_BODY_PADDING),
        ),
    )
    .height(Fill);
    let busy = draft.busy || app.connection_busy(id);
    let activate: Element<'_, Message> = if active {
        super::forms::action_tone(
            app,
            "Disable",
            Action::ConnectionOperation(id, super::connection_actions::Operation::Active(false)),
            busy,
            super::forms::Tone::Danger,
        )
    } else {
        loud_button(
            d,
            "Activate",
            (!busy && (tested || verify_optional)).then(|| {
                Message::Ui(if tested {
                    Action::ConnectionOperation(
                        id,
                        super::connection_actions::Operation::Active(true),
                    )
                } else {
                    Action::Overlay(Overlay::ConnectionConfirm(
                        id,
                        super::connection_actions::Operation::Active(true),
                    ))
                })
            }),
        )
    };
    let foot = container(
        row![
            super::shell::btn(
                d,
                if draft.busy {
                    "Saving…"
                } else if active {
                    "Save changes"
                } else {
                    "Save draft"
                },
                (!draft.busy).then_some(Message::Ui(Action::ConnectionEditor(Edit::Save))),
                false,
            ),
            space::horizontal(),
            activate,
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .padding(PANEL_FOOT_PADDING)
    .width(Fill)
    .style(move |_| d.surface("panel"));
    column![
        head,
        rule("line"),
        note,
        rule("info-line"),
        tabs,
        container(body).height(Fill).style(move |_| d.surface("bg")),
        rule("line"),
        foot
    ]
    .height(Fill)
    .into()
}

/// The Service step: the kind of service, its name, project and endpoint.
/// The panel shows each kind by its title alone.
fn service_step(
    app: &App,
    inner: f32,
    panel: bool,
) -> (&'static str, &'static str, Element<'_, Message>) {
    let d = app.ui.design;
    let kind = if field(app, "kind") == "openapi" {
        "openapi"
    } else {
        "mcp"
    };
    let kinds = [
        (
            "mcp",
            "MCP server",
            "An HTTP MCP endpoint. Tools are discovered from the server.",
        ),
        (
            "openapi",
            "REST API",
            "An OpenAPI 3 document. Each operation becomes a tool.",
        ),
    ]
    .into_iter()
    .map(|(id, title, description)| {
        let on = kind == id;
        let mut face = column![super::shell::txt(d, title, d.px("base-font-size"))
            .font(d.weight(iced::font::Weight::Bold))
            .color(d.color("bright"))];
        if !panel {
            face = face.push(super::shell::txt(d, description, 11.0).color(d.color("muted")));
        }
        let card: Element<'_, Message> = super::controls::button(face)
            .padding(design::inside_border(KIND_PADDING, 1.0))
            .width(Fill)
            .style(move |_, _| iced::widget::button::Style {
                background: Some(d.color(if on { "selected-tint" } else { "bg" }).into()),
                border: iced::Border {
                    color: d.color(if on { "blue" } else { "line" }),
                    width: 1.0,
                    radius: d.px("radius-block").into(),
                },
                ..Default::default()
            })
            .on_press(Message::Ui(Action::Field(
                "connection-edit:kind".into(),
                id.into(),
            )))
            .into();
        (card, false)
    })
    .collect();
    let kind_columns = auto_fit(inner, KIND_MIN, KIND_GAP, 2);
    let projects = app
        .projects
        .values()
        .map(|project| super::spawn::Choice {
            id: project.id.to_string(),
            label: project.name.clone(),
        })
        .collect();
    let cells = vec![
        (wizard_field(d, "Name", wizard_input(app, "name")), false),
        (
            wizard_field(d, "Project", wizard_select(app, "project", projects)),
            false,
        ),
        (
            wizard_field(
                d,
                if kind == "mcp" {
                    "MCP endpoint"
                } else {
                    "API base URL"
                },
                wizard_input(app, "endpoint"),
            ),
            true,
        ),
    ];
    let mut cells = cells;
    let openapi = kind == "openapi";
    let draft = &app.ui.connection_editor;
    let schema_text = draft.schema.text();
    if openapi {
        cells.push((
            wizard_field(
                d,
                "OpenAPI document",
                column![
                    super::controls::input("", &document_summary(&schema_text))
                        .font(d.font())
                        .size(FIELD_INPUT_SIZE)
                        .line_height(iced::widget::text::LineHeight::Relative(1.5))
                        .padding(design::inside_border(FIELD_INPUT_PADDING, 1.0))
                        .style(design::field_input)
                        .width(Fill),
                    super::shell::txt(
                        d,
                        "Replace from a file, a URL, or pasted JSON. Changing it requires a new test.",
                        SMALL_NOTE_SIZE,
                    )
                    .color(d.color("muted")),
                ]
                .spacing(4)
                .into(),
            ),
            true,
        ));
    }
    let field_columns = auto_fit(inner, FIELD_MIN, FIELD_GAPS[1], 3);
    let mut body = column![
        container(grid(kinds, kind_columns, [KIND_GAP, KIND_GAP])).padding(iced::Padding {
            bottom: KIND_GAP + 4.0,
            ..Default::default()
        }),
        grid(cells, field_columns, FIELD_GAPS),
    ];
    if openapi {
        let open = match field(app, "replace-open") {
            "1" => true,
            "0" => false,
            _ => schema_text.trim().is_empty(),
        };
        let toggle = super::controls::button(
            super::shell::txt(
                d,
                format!("{} Replace document", if open { "▾" } else { "▸" }),
                REPLACE_SUMMARY_SIZE,
            )
            .color(d.color("muted")),
        )
        .padding(0)
        .style(|_, _| iced::widget::button::Style::default())
        .on_press(Message::Ui(Action::Field(
            "connection-edit:replace-open".into(),
            if open { "0" } else { "1" }.into(),
        )));
        let mut replace = column![toggle].spacing(MORE_FIELDS_GAP);
        if open {
            let working = draft.busy || draft.file_busy;
            let replace_cells = vec![
                (
                    wizard_field(d, "OpenAPI document URL", wizard_input(app, "schema_url")),
                    false,
                ),
                (
                    wizard_field(
                        d,
                        "Import OpenAPI file",
                        super::shell::btn(
                            d,
                            "Choose file…",
                            (!working)
                                .then(|| Message::Ui(Action::ConnectionEditor(Edit::ImportSchema))),
                            false,
                        ),
                    ),
                    false,
                ),
                (
                    row![super::shell::btn(
                        d,
                        "Import OpenAPI URL",
                        (!working && !field(app, "schema_url").trim().is_empty())
                            .then(|| Message::Ui(Action::ConnectionEditor(Edit::ImportUrl))),
                        false,
                    )]
                    .into(),
                    true,
                ),
                (
                    wizard_field(
                        d,
                        "OpenAPI JSON",
                        field_editor_rows(d, &draft.schema, SCHEMA_ROWS, |action| {
                            Message::Ui(Action::ConnectionEditor(Edit::Schema(action)))
                        }),
                    ),
                    true,
                ),
            ];
            replace = replace.push(grid(replace_cells, field_columns, FIELD_GAPS));
        }
        body = body.push(container(replace).padding(iced::Padding {
            top: MORE_TOP,
            ..Default::default()
        }));
    }
    (
        "Service",
        "What agents connect to, and which project may use it.",
        body.into(),
    )
}

/// The Policy step: the read, write and unclassified defaults side by side,
/// then the tools to classify once a test has discovered them.
fn policy_step(
    app: &App,
    panel: bool,
    width: f32,
) -> (&'static str, &'static str, Element<'_, Message>) {
    let d = app.ui.design;
    let draft = &app.ui.connection_editor;
    let options = || {
        [("allow", "Allow"), ("approve", "Approve"), ("deny", "Deny")]
            .into_iter()
            .map(|(id, label)| super::spawn::Choice {
                id: id.into(),
                label: label.into(),
            })
            .collect::<Vec<_>>()
    };
    let cells = [
        ("read_policy", "Reads"),
        ("write_policy", "Writes"),
        ("unknown_policy", "Unclassified"),
    ]
    .into_iter()
    .map(|(key, label)| {
        (
            wizard_field(d, label, wizard_select(app, key, options())),
            false,
        )
    })
    .collect();
    let mut body = column![grid(cells, POLICY_COLUMNS, FIELD_GAPS)].spacing(POLICY_GAP);
    if !draft.tools.is_empty() {
        body = body.push(tool_rules(app, panel, width));
    }
    if draft.tools.is_empty() {
        body = body.push(
            row![
                super::shell::txt(
                    d,
                    "No tools discovered yet. Test the connection to discover its tools, then classify them here.",
                    d.px("base-font-size"),
                )
                .color(d.color("muted")),
                super::shell::btn(
                    d,
                    "Test connection",
                    (!draft.busy).then(|| match draft.id {
                        Some(id) => Message::Ui(Action::ConnectionOperation(
                            id,
                            super::connection_actions::Operation::Test,
                        )),
                        None => Message::Ui(Action::ConnectionEditor(Edit::Save)),
                    }),
                    false,
                ),
            ]
            .spacing(6)
            .align_y(iced::Center)
            .wrap()
            .vertical_spacing(POLICY_NOTE_WRAP_GAP),
        );
    }
    (
        "Policy",
        "What agents may do without asking. A tool with no classification uses the unclassified default.",
        body.into(),
    )
}

/// The discovered tools as a filterable table of their classification and
/// effective policy, editing the draft rules that Save draft stores. The panel
/// shows the compact columns, the setup page adds description, suggestion and
/// override.
fn tool_rules(app: &App, panel: bool, width: f32) -> Element<'_, Message> {
    use super::cx::{Cell, Column, TableRow};
    let d = app.ui.design;
    let draft = &app.ui.connection_editor;
    let config = &draft.config;
    let query = field(app, "tool-query").trim().to_lowercase();
    let filter = match field(app, "tool-filter") {
        "" => "all",
        filter => filter,
    };
    let access_of = |tool: &Value| {
        config["rules"][tool["name"].as_str().unwrap_or_default()]["access"]
            .as_str()
            .unwrap_or("unknown")
            .to_owned()
    };
    let mut counts = [0usize; 4];
    for tool in &draft.tools {
        counts[0] += 1;
        match access_of(tool).as_str() {
            "read" => counts[2] += 1,
            "write" => counts[3] += 1,
            _ => counts[1] += 1,
        }
    }
    let shown: Vec<&Value> = draft
        .tools
        .iter()
        .filter(|tool| filter == "all" || access_of(tool) == filter)
        .filter(|tool| {
            query.is_empty()
                || tool["name"]
                    .as_str()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(&query)
                || tool["description"]
                    .as_str()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(&query)
        })
        .collect();
    let size = match field(app, "tool-size").parse::<usize>() {
        Ok(size) if super::cx::PAGE_SIZES.contains(&size) => size,
        _ => super::cx::PAGE_SIZES[0],
    };
    let pages = shown.len().div_ceil(size).max(1);
    let page = field(app, "tool-page")
        .parse::<usize>()
        .unwrap_or_default()
        .min(pages - 1);
    let set = |key: &str| {
        let key = format!("connection-edit:{key}");
        move |value: String| Message::Ui(Action::Field(key.clone(), value))
    };
    let chip = |label: &'static str, count: usize, id: &'static str| super::cx::Chip {
        label,
        count: Some(count),
        pressed: filter == id,
        on_press: Message::Ui(Action::Field(
            "connection-edit:tool-filter".into(),
            id.into(),
        )),
    };
    let chips = super::cx::chips(
        d,
        vec![
            chip("All", counts[0], "all"),
            chip("Unclassified", counts[1], "unknown"),
            chip("Read", counts[2], "read"),
            chip("Write", counts[3], "write"),
        ],
    );
    let suggestions = super::shell::btn(
        d,
        &format!("Use suggestions for all {}", counts[1]),
        (!draft.busy && counts[1] > 0)
            .then(|| Message::Ui(Action::ConnectionEditor(Edit::UseSuggestions))),
        false,
    );
    let filter_input = super::cx::filter_input(
        d,
        if panel {
            "Filter tools"
        } else {
            "Filter tools by name or description"
        },
        field(app, "tool-query"),
        Box::new(set("tool-query")),
    );
    let select_width = |longest: &str| {
        super::ellipsis::width(longest, TOOL_SELECT_TEXT, d.font()) + TOOL_SELECT_CHROME
    };
    let access_choices = || {
        ["unknown", "read", "write"]
            .into_iter()
            .map(|id| super::spawn::Choice {
                id: id.into(),
                label: id.into(),
            })
            .collect::<Vec<_>>()
    };
    let override_choices = || {
        [
            ("inherit", "use default"),
            ("allow", "allow"),
            ("approve", "approve"),
            ("deny", "deny"),
        ]
        .into_iter()
        .map(|(id, label)| super::spawn::Choice {
            id: id.into(),
            label: label.into(),
        })
        .collect::<Vec<_>>()
    };
    let rule = |name: &str, key: &'static str| {
        let name = name.to_owned();
        move |value: String| {
            Message::Ui(Action::ConnectionEditor(Edit::ToolRule(
                name.clone(),
                key.into(),
                value,
            )))
        }
    };
    let rows = shown
        .iter()
        .skip(page * size)
        .take(size)
        .map(|tool| {
            let name = tool["name"].as_str().unwrap_or_default();
            let suggested = tool["suggested_access"].as_str().unwrap_or("unknown");
            let (access, chosen, effective) = super::connection_detail::tool_policy(config, name);
            let classification = Cell::Widget {
                element: super::cx::inline_select(
                    d,
                    access_choices(),
                    access,
                    select_width("unknown"),
                    rule(name, "access"),
                ),
                width: select_width("unknown"),
            };
            let effective = Cell::Badges(vec![(
                effective.to_owned(),
                super::connection_detail::policy_tone(effective),
            )]);
            let cells = if panel {
                let hint = format!("suggested: {suggested}");
                let name_width = super::ellipsis::width(
                    name,
                    TOOL_NAME_SIZE,
                    d.weight(iced::font::Weight::Medium),
                )
                .max(super::ellipsis::width(&hint, SMALL_NOTE_SIZE, d.font()));
                vec![
                    Cell::Widget {
                        element: column![
                            super::shell::txt(d, name.to_owned(), TOOL_NAME_SIZE)
                                .font(d.weight(iced::font::Weight::Medium))
                                .color(d.color("bright"))
                                .wrapping(iced::widget::text::Wrapping::None),
                            super::shell::txt(d, hint, SMALL_NOTE_SIZE)
                                .color(d.color("muted"))
                                .wrapping(iced::widget::text::Wrapping::None),
                        ]
                        .into(),
                        width: name_width,
                    },
                    classification,
                    effective,
                ]
            } else {
                vec![
                    Cell::Name(name.to_owned()),
                    Cell::Clipped {
                        value: tool["description"].as_str().unwrap_or_default().to_owned(),
                        tone: "muted",
                        max: f32::INFINITY,
                    },
                    Cell::Text {
                        value: suggested.to_owned(),
                        tone: "muted",
                    },
                    classification,
                    Cell::Widget {
                        element: super::cx::inline_select(
                            d,
                            override_choices(),
                            chosen.unwrap_or("inherit"),
                            select_width("use default"),
                            rule(name, "policy"),
                        ),
                        width: select_width("use default"),
                    },
                    effective,
                ]
            };
            TableRow {
                cells,
                on_press: None,
            }
        })
        .collect();
    let column = |label: &'static str| Column {
        label,
        right: false,
    };
    let columns: Vec<Column> = if panel {
        ["Tool", "Classification", "Effective"]
            .into_iter()
            .map(column)
            .collect()
    } else {
        [
            "Tool",
            "Description",
            "Suggested",
            "Classification",
            "Override",
            "Effective",
        ]
        .into_iter()
        .map(column)
        .collect()
    };
    let page_key = "connection-edit:tool-page".to_owned();
    let on_page = move |page: usize| Message::Ui(Action::Field(page_key.clone(), page.to_string()));
    let pager = if panel {
        super::cx::compact_pager(d, shown.len(), size, page, "tools", on_page)
    } else {
        super::cx::pager(d, shown.len(), size, page, set("tool-size"), on_page)
    };
    let table = super::cx::table(d, &columns, rows, "No tools match.", width, Some(pager));
    let head: Element<'_, Message> = if panel {
        column![filter_input, chips].spacing(TOOL_HEAD_GAP).into()
    } else {
        row![filter_input, chips, space::horizontal(), suggestions]
            .spacing(TOOL_HEAD_GAP)
            .align_y(iced::Center)
            .into()
    };
    let mut body = column![head, table].spacing(TOOL_HEAD_GAP);
    if panel {
        body = body.push(super::shell::btn(
            d,
            &format!("Use suggestions for all {}", counts[1]),
            (!draft.busy && counts[1] > 0)
                .then(|| Message::Ui(Action::ConnectionEditor(Edit::UseSuggestions))),
            false,
        ));
    }
    body.into()
}

/// The Credentials and test step: authentication, its secrets, and the
/// test that checks them, with Test connection beside the step title.
fn credentials_step<'a>(
    app: &'a App,
    inner: f32,
    aside: &mut Option<Element<'a, Message>>,
    panel: bool,
) -> (&'static str, &'static str, Element<'a, Message>) {
    let d = app.ui.design;
    let draft = &app.ui.connection_editor;
    let test_button = || {
        super::shell::btn(
            d,
            if draft.busy {
                "Working…"
            } else {
                "Test connection"
            },
            (!draft.busy).then(|| match draft.id {
                Some(id) => Message::Ui(Action::ConnectionOperation(
                    id,
                    super::connection_actions::Operation::Test,
                )),
                None => Message::Ui(Action::ConnectionEditor(Edit::Save)),
            }),
            false,
        )
    };
    if !panel {
        *aside = Some(test_button());
    }
    let saved = draft
        .id
        .and_then(|id| app.ui.pages.get(&format!("connection:{id}")));
    let mode = match field(app, "auth") {
        "" | "keep" if !draft.config["oauth"].is_null() => "oauth",
        "" | "keep" => saved
            .and_then(|value| value["credential_mode"].as_str())
            .unwrap_or("none"),
        mode => mode,
    };
    let mut seg = row![];
    let modes = [
        ("none", "None"),
        ("bearer", "Bearer token"),
        ("api_key", "API key header"),
        ("basic", "Basic"),
        ("oauth", "OAuth"),
    ];
    for (index, (id, label)) in modes.into_iter().enumerate() {
        let on = mode == id;
        if index > 0 {
            seg = seg.push(
                container(space::horizontal())
                    .width(1)
                    .height(SEG_HEIGHT)
                    .style(move |_| d.surface("line")),
            );
        }
        seg = seg.push(
            super::controls::button(
                super::shell::txt(d, label, SEG_SIZE)
                    .line_height(iced::widget::text::LineHeight::Relative(1.5)),
            )
            .padding(SEG_PADDING)
            .style(move |_, _| iced::widget::button::Style {
                background: on.then(|| d.color("panel-2").into()),
                text_color: d.color(if on { "bright" } else { "muted" }),
                ..Default::default()
            })
            .on_press(Message::Ui(Action::Field(
                "connection-edit:auth".into(),
                id.into(),
            ))),
        );
    }
    let seg = container(seg)
        .padding(1)
        .width(Fill)
        .clip(true)
        .style(move |_| iced::widget::container::Style {
            border: iced::Border {
                color: d.color("line"),
                width: 1.0,
                radius: d.px("radius-field").into(),
            },
            ..Default::default()
        });
    let auth: Element<'_, Message> = if panel {
        field_select(
            app,
            modes
                .into_iter()
                .map(|(id, label)| super::spawn::Choice {
                    id: id.into(),
                    label: label.into(),
                })
                .collect(),
            mode,
            "",
            |mode| Message::Ui(Action::Field("connection-edit:auth".into(), mode)),
        )
    } else {
        seg.into()
    };
    let mut cells = vec![(wizard_field(d, "Authentication", auth), true)];
    match mode {
        "bearer" => cells.push((
            wizard_field(d, "Bearer token", wizard_secret(app, "secret")),
            false,
        )),
        "api_key" => {
            cells.push((
                wizard_field(d, "Header name", wizard_input(app, "header")),
                false,
            ));
            cells.push((
                wizard_field(d, "API key", wizard_secret(app, "secret")),
                false,
            ));
        }
        "basic" => {
            cells.push((
                wizard_field(d, "Username", wizard_input(app, "username")),
                false,
            ));
            cells.push((
                wizard_field(d, "Password", wizard_secret(app, "secret")),
                false,
            ));
        }
        "oauth" => {
            cells.push((super::connection_oauth::fields(app), true));
            if let (Some(id), Some(saved)) = (draft.id, saved) {
                cells.push((super::connection_oauth::actions(app, id, saved), true));
            }
        }
        _ => {}
    }
    let field_columns = auto_fit(inner, FIELD_MIN, FIELD_GAPS[1], 3);
    let size = d.px("base-font-size");
    let passed = saved.is_some_and(|value| {
        value["tested_revision"]
            .as_u64()
            .is_some_and(|tested| value["revision"].as_u64() == Some(tested))
    });
    let stale = !passed && saved.is_some_and(|value| !value["tested_revision"].is_null());
    let (fill, line, ink) = if passed {
        ("ok-bg", "ok-line", "ok-text")
    } else if stale {
        ("warn-bg", "warn-line", "warn-text")
    } else {
        ("bg", "line", "muted")
    };
    let strong = |value: &str| {
        super::shell::txt(d, value.to_owned(), size)
            .font(d.weight(iced::font::Weight::Bold))
            .color(d.color(if passed || stale { ink } else { "text" }))
    };
    let content: Element<'_, Message> = match saved.filter(|_| passed) {
        Some(value) => {
            let tools = value["tools"].as_array().map_or(0, Vec::len);
            let items = [
                "Endpoint reachable".to_owned(),
                if value["credential_set"].as_bool().unwrap_or(false) {
                    "Credentials accepted".to_owned()
                } else {
                    "No credentials needed".to_owned()
                },
                format!(
                    "{tools} {} discovered",
                    if tools == 1 { "tool" } else { "tools" }
                ),
            ];
            let mut stamp = format!("revision {}", value["revision"]);
            if let Some(at) = value["tested_at"].as_i64() {
                stamp.push_str(&format!(" · {} ago", super::format::ago(app.ui.now - at)));
            }
            let checks = iced::widget::Row::with_children(items.into_iter().map(|item| {
                super::shell::txt(d, format!("✓ {item}"), size)
                    .color(d.color(ink))
                    .into()
            }))
            .spacing(TEST_LIST_GAP)
            .wrap()
            .vertical_spacing(TEST_WRAP_GAP);
            if panel {
                column![strong("Test passed"), checks]
                    .spacing(TEST_WRAP_GAP)
                    .into()
            } else {
                row![
                    strong("Test passed"),
                    checks,
                    super::shell::txt(d, stamp, SMALL_NOTE_SIZE).color(d.color(ink)),
                ]
                .spacing(16)
                .align_y(iced::Center)
                .wrap()
                .vertical_spacing(TEST_WRAP_GAP)
                .into()
            }
        }
        None => row![
            strong(if stale {
                "Changed since the last test"
            } else {
                "Not tested yet"
            }),
            super::shell::txt(
                d,
                "Test the connection to check the credentials and discover its tools.",
                size,
            )
            .color(d.color(ink)),
        ]
        .spacing(16)
        .align_y(iced::Center)
        .wrap()
        .vertical_spacing(TEST_WRAP_GAP)
        .into(),
    };
    let test = container(content)
        .padding(design::inside_border(TEST_PADDING, 1.0))
        .width(Fill)
        .style(move |_| iced::widget::container::Style {
            background: Some(d.color(fill).into()),
            border: iced::Border {
                color: d.color(line),
                width: 1.0,
                radius: TEST_RADIUS.into(),
            },
            ..Default::default()
        });
    let mut body = column![grid(cells, field_columns, FIELD_GAPS), test].spacing(TEST_GAP);
    if panel {
        body = column![body, test_button()].spacing(PANEL_TEST_BUTTON_GAP);
    }
    if let (Some(id), Some(value)) = (draft.id, saved) {
        if value["config"]["kind"].as_str() == Some("openapi") {
            body = body.push(super::connection_actions::read_test(app, id, value, inner));
        }
    }
    (
        "Credentials and test",
        "Shared within the project and never shown to agents. One test checks them and discovers the tools.",
        body.into(),
    )
}

fn wizard_select<'a>(
    app: &App,
    key: &str,
    choices: Vec<super::spawn::Choice>,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let selected = choices
        .iter()
        .find(|choice| choice.id == field(app, key))
        .cloned();
    let full = format!("connection-edit:{key}");
    super::kit::native_select(
        super::select::pick_list(choices, selected, move |choice| {
            Message::Ui(Action::Field(full.clone(), choice.id))
        })
        .width(Fill)
        .font(d.font())
        .text_size(FIELD_INPUT_SIZE)
        .text_line_height(iced::widget::text::LineHeight::Relative(1.5))
        .padding(select_padding())
        .style(design::field_select)
        .menu_style(design::menu),
        d,
    )
}

/// Lays `cells` into rows of `columns`, each cell `width` wide; a wide
/// cell takes a row of its own.
fn grid<'a>(
    cells: Vec<(Element<'a, Message>, bool)>,
    columns: usize,
    gaps: [f32; 2],
) -> Element<'a, Message> {
    let mut rows = column![].spacing(gaps[0]);
    let mut current = row![].spacing(gaps[1]);
    let mut count = 0;
    for (cell, wide) in cells {
        if wide {
            if count > 0 {
                for _ in count..columns {
                    current = current.push(space::horizontal().width(Fill));
                }
                rows = rows.push(current);
                current = row![].spacing(gaps[1]);
                count = 0;
            }
            rows = rows.push(container(cell).width(Fill));
            continue;
        }
        current = current.push(container(cell).width(Fill));
        count += 1;
        if count == columns {
            rows = rows.push(current);
            current = row![].spacing(gaps[1]);
            count = 0;
        }
    }
    if count > 0 {
        for _ in count..columns {
            current = current.push(space::horizontal().width(Fill));
        }
        rows = rows.push(current);
    }
    rows.into()
}

/// `.cx-mark`: a step number in a 16px pill, at least as wide as it is tall.
/// A step tab's mark: its number, done, or how many tools need attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Step(u8),
    Done,
    Todo(usize),
}

/// Each step tab's mark and summary, from the saved connection and the draft's rules.
pub fn tab_states(
    saved: Option<&Value>,
    kind: &str,
    rules: &Value,
    project: &str,
) -> [(Mark, String); 3] {
    let tested = saved.is_some_and(|value| {
        value["tested_revision"]
            .as_u64()
            .is_some_and(|tested| value["revision"].as_u64() == Some(tested))
    });
    let tools: Vec<&Value> = saved
        .and_then(|value| value["tools"].as_array())
        .into_iter()
        .flatten()
        .collect();
    let unclassified = tools
        .iter()
        .filter(|tool| {
            rules[tool["name"].as_str().unwrap_or_default()]["access"]
                .as_str()
                .unwrap_or("unknown")
                == "unknown"
        })
        .count();
    let count = |n: usize| format!("{n} {}", if n == 1 { "tool" } else { "tools" });
    [
        (
            if saved.is_some() {
                Mark::Done
            } else {
                Mark::Step(1)
            },
            format!(
                "{} · {project}",
                if kind == "mcp" {
                    "MCP server"
                } else {
                    "REST API"
                }
            ),
        ),
        (
            if tested { Mark::Done } else { Mark::Step(2) },
            if tested {
                format!("Passed · {}", count(tools.len()))
            } else if saved.is_some_and(|value| !value["tested_revision"].is_null()) {
                "Changed since the last test".to_owned()
            } else {
                "Not tested".to_owned()
            },
        ),
        (
            if unclassified > 0 {
                Mark::Todo(unclassified)
            } else if !tools.is_empty() {
                Mark::Done
            } else {
                Mark::Step(3)
            },
            if tools.is_empty() {
                "No tools yet".to_owned()
            } else if unclassified > 0 {
                format!("{unclassified} unclassified")
            } else {
                "All classified".to_owned()
            },
        ),
    ]
}

/// `.cx-mark`: a 16px pill, at least as wide as it is tall, green when done
/// and amber when tools need attention.
fn mark<'a>(d: design::Design, mark: Mark) -> Element<'a, Message> {
    let (label, ink, line, fill, bold) = match mark {
        Mark::Step(step) => (step.to_string(), "muted", "line-strong", None, false),
        Mark::Done => ("✓".to_owned(), "green", "green", None, false),
        Mark::Todo(count) => (
            count.to_string(),
            "accent-ink",
            "amber",
            Some("amber"),
            true,
        ),
    };
    let font = if bold {
        d.weight(iced::font::Weight::Bold)
    } else {
        d.font()
    };
    let width =
        (super::ellipsis::width(&label, MARK_TEXT, font) + 2.0 * MARK_PADDING + 2.0).max(MARK_SIZE);
    container(
        super::shell::txt(d, label, MARK_TEXT)
            .font(font)
            .color(d.color(ink)),
    )
    .width(width)
    .height(MARK_SIZE)
    .align_x(iced::alignment::Horizontal::Center)
    .align_y(iced::Center)
    .style(move |_| iced::widget::container::Style {
        background: fill.map(|fill| d.color(fill).into()),
        border: iced::Border {
            color: d.color(line),
            width: 1.0,
            radius: (MARK_SIZE / 2.0).into(),
        },
        ..Default::default()
    })
    .into()
}

/// `.btn.btn-loud`: amber with bold ink, faded as a whole to 40% when
/// disabled, which composites both colors over the panel behind it.
pub(super) fn loud_button<'a>(
    d: design::Design,
    label: &str,
    message: Option<Message>,
) -> Element<'a, Message> {
    const DISABLED_OPACITY: f32 = 0.4;
    let size = d.px("btn-size");
    let enabled = message.is_some();
    let fade = move |color: iced::Color| {
        if enabled {
            color
        } else {
            design::over(color.scale_alpha(DISABLED_OPACITY), d.color("panel"))
        }
    };
    super::controls::button(
        iced::widget::text(d.btn_label(label))
            .size(size)
            .font(d.weight(iced::font::Weight::Bold))
            .line_height(iced::widget::text::LineHeight::Absolute(
                (size * 1.5).into(),
            )),
    )
    .padding(design::inside_border(d.padding("btn-pad"), 1.0))
    .style(move |_, _| iced::widget::button::Style {
        background: Some(fade(d.color("amber")).into()),
        text_color: fade(d.color("accent-ink")),
        border: iced::Border {
            color: fade(d.color("amber")),
            width: 1.0,
            radius: d.px("radius-btn").into(),
        },
        ..Default::default()
    })
    .on_press_maybe(message)
    .into()
}

/// The dashboard's connection setup page: crumbs, a head with the draft
/// badge, the save and activate bar, the three step tabs and the open step.
pub fn page(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let draft = &app.ui.connection_editor;
    let saved = draft.id.is_some();
    let stored = draft
        .id
        .and_then(|id| app.ui.pages.get(&format!("connection:{id}")));
    let active = stored.is_some_and(|value| value["active"].as_bool() == Some(true));
    let tested = stored.is_some_and(|value| {
        value["tested_revision"]
            .as_u64()
            .is_some_and(|tested| value["revision"].as_u64() == Some(tested))
    });
    let verify_optional =
        stored.is_some_and(|value| value["config"]["kind"].as_str() == Some("openapi"));
    let name = field(app, "name").to_owned();
    let step = match field(app, "tab") {
        "credentials" => Step::Credentials,
        "policy" => Step::Policy,
        _ => Step::Service,
    };
    let crumb_font = d.font();
    let crumbs = row![super::controls::button(
        super::shell::txt(d, "Connections", CRUMBS_SIZE)
            .font(crumb_font)
            .color(d.color("blue"))
    )
    .padding(0)
    .style(|_, _| iced::widget::button::Style::default())
    .on_press(Message::Ui(Action::Connection(
        super::connections::Edit::List
    ))),];
    let crumbs = if saved {
        crumbs
            .push(
                super::shell::txt(d, " / ", CRUMBS_SIZE)
                    .font(crumb_font)
                    .color(d.color("muted")),
            )
            .push(
                super::controls::button(
                    super::shell::txt(
                        d,
                        if name.is_empty() {
                            "Connection".to_owned()
                        } else {
                            name.clone()
                        },
                        CRUMBS_SIZE,
                    )
                    .font(crumb_font)
                    .color(d.color("blue")),
                )
                .padding(0)
                .style(|_, _| iced::widget::button::Style::default())
                .on_press(Message::Ui(Action::CloseOverlay)),
            )
            .push(
                super::shell::txt(d, " / Setup", CRUMBS_SIZE)
                    .font(crumb_font)
                    .color(d.color("muted")),
            )
    } else {
        crumbs.push(
            super::shell::txt(d, " / New connection", CRUMBS_SIZE)
                .font(crumb_font)
                .color(d.color("muted")),
        )
    };
    let head = row![
        super::shell::txt(
            d,
            if saved {
                format!(
                    "Set up {}",
                    if name.is_empty() { "Connection" } else { &name }
                )
            } else {
                "Add connection".to_owned()
            },
            HEAD_TITLE_SIZE,
        )
        .font(d.weight(iced::font::Weight::Bold))
        .line_height(iced::widget::text::LineHeight::Relative(1.5))
        .color(d.color("bright")),
        if active && tested {
            super::cx::badge(d, "active", super::cx::Tone::Ok)
        } else if active {
            super::cx::badge(d, "active · unverified", super::cx::Tone::Pending)
        } else {
            super::cx::badge(d, "draft", super::cx::Tone::Muted)
        },
        space::horizontal(),
    ]
    .spacing(12)
    .align_y(iced::Center);
    let head = match stored.and_then(|value| value["created_by_session"].as_u64()) {
        Some(session) => head.push(
            super::shell::txt(d, format!("Seeded by session #{session}"), 11.0)
                .color(d.color("muted")),
        ),
        None => head,
    };
    let note = if tested {
        "Tested at this revision."
    } else if verify_optional {
        "A test here only checks that the API answers. Its operations come from the document."
    } else {
        "Test the connection before activating it."
    };
    let activate: Element<'_, Message> = match draft.id {
        Some(id) if active => super::forms::action_tone(
            app,
            "Disable connection",
            Action::ConnectionOperation(id, super::connection_actions::Operation::Active(false)),
            draft.busy || app.connection_busy(id),
            super::forms::Tone::Danger,
        ),
        Some(id) => loud_button(
            d,
            "Activate connection",
            (!draft.busy && !app.connection_busy(id) && (tested || verify_optional)).then(|| {
                Message::Ui(if tested {
                    Action::ConnectionOperation(
                        id,
                        super::connection_actions::Operation::Active(true),
                    )
                } else {
                    Action::Overlay(Overlay::ConnectionConfirm(
                        id,
                        super::connection_actions::Operation::Active(true),
                    ))
                })
            }),
        ),
        None => loud_button(d, "Activate connection", None),
    };
    let bar = container(
        row![
            super::shell::txt(d, note, 11.0).color(d.color("muted")),
            space::horizontal(),
            super::shell::btn_quiet(d, "Close", Some(Message::Ui(Action::CloseOverlay))),
            super::shell::btn(
                d,
                if draft.busy {
                    "Saving…"
                } else if active {
                    "Save changes"
                } else {
                    "Save draft"
                },
                (!draft.busy).then_some(Message::Ui(Action::ConnectionEditor(Edit::Save))),
                false,
            ),
            activate,
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .padding(design::inside_border(BAR_PADDING, 1.0))
    .width(Fill)
    .style(move |_| iced::widget::container::Style {
        background: Some(d.color("panel").into()),
        border: iced::Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-block").into(),
        },
        shadow: d.shadow("shadow-sm"),
        ..Default::default()
    });
    let kind = if field(app, "kind") == "openapi" {
        "openapi"
    } else {
        "mcp"
    };
    let project_name = field(app, "project")
        .parse::<u64>()
        .ok()
        .and_then(|id| app.projects.get(&id))
        .map(|project| project.name.clone())
        .unwrap_or_default();
    let [service, credentials, policy] =
        tab_states(stored, kind, &draft.config["rules"], &project_name);
    let unclassified = match policy.0 {
        Mark::Todo(count) => count,
        _ => 0,
    };
    let tabs = [
        (Step::Service, service, "Service", "service"),
        (
            Step::Credentials,
            credentials,
            "Credentials and test",
            "credentials",
        ),
        (Step::Policy, policy, "Policy", "policy"),
    ];
    let tabs = tab_strip(d, step, tabs, false);
    let inner = editor_inner(app);
    let mut aside: Option<Element<'_, Message>> = None;
    let (title, lede, body): (&str, &str, Element<'_, Message>) = match step {
        Step::Service => service_step(app, inner, false),
        Step::Credentials => credentials_step(app, inner, &mut aside, false),
        Step::Policy => {
            if unclassified > 0 {
                aside = Some(super::cx::badge(
                    d,
                    &format!("{unclassified} unclassified"),
                    super::cx::Tone::Pending,
                ));
            }
            let (title, lede, body) = policy_step(app, false, inner);
            let review = draft.id.and_then(|id| {
                app.ui
                    .pages
                    .get(&format!("connection:{id}"))
                    .and_then(|value| super::connection_proposals::view(app, id, value, inner))
            });
            match review {
                Some(review) => (
                    title,
                    lede,
                    column![review, body].spacing(POLICY_GAP).into(),
                ),
                None => (title, lede, body),
            }
        }
    };
    let mut title_row = row![super::shell::txt(d, title, CARD_TITLE_SIZE)
        .font(d.weight(iced::font::Weight::Bold))
        .line_height(iced::widget::text::LineHeight::Relative(1.5))
        .color(d.color("bright"))]
    .spacing(8)
    .align_y(iced::Center);
    if let Some(aside) = aside {
        title_row = title_row.push(space::horizontal()).push(aside);
    }
    let lede_size = d.px("base-font-size");
    let card = container(column![
        title_row,
        container(
            container(super::shell::txt(d, lede, lede_size).color(d.color("muted")))
                .max_width(d.ch(lede_size) * LEDE_CHARS)
        )
        .padding(iced::Padding {
            top: CARD_LEDE_GAP[0],
            bottom: CARD_LEDE_GAP[1],
            ..Default::default()
        }),
        body,
    ])
    .padding(design::inside_border(CARD_PADDING, 1.0))
    .width(Fill)
    .style(move |_| iced::widget::container::Style {
        background: Some(d.color("panel").into()),
        border: iced::Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-block").into(),
        },
        ..Default::default()
    });
    let mut page = column![
        container(crumbs).padding(iced::Padding {
            bottom: CRUMBS_GAP,
            ..Default::default()
        }),
        container(head).padding(iced::Padding {
            bottom: HEAD_GAP,
            ..Default::default()
        }),
        container(bar).padding(iced::Padding {
            bottom: BAR_GAP,
            ..Default::default()
        }),
        container(tabs).padding(iced::Padding {
            bottom: TABS_GAP,
            ..Default::default()
        }),
        card,
    ];
    if !draft.error.is_empty() {
        page = page.push(super::shell::txt(d, &draft.error, 12.0).color(d.color("red")));
    }
    page.into()
}

#[cfg(test)]
mod wizard_tests {
    use super::Mark;
    use serde_json::json;

    #[test]
    fn tab_states_follow_the_saved_connection_and_draft_rules() {
        let [service, credentials, policy] = super::tab_states(None, "mcp", &json!({}), "Default");
        assert_eq!(service, (Mark::Step(1), "MCP server · Default".to_owned()));
        assert_eq!(credentials, (Mark::Step(2), "Not tested".to_owned()));
        assert_eq!(policy, (Mark::Step(3), "No tools yet".to_owned()));

        let saved = json!({"revision":4,"tested_revision":3,"tools":[{"name":"a"},{"name":"b"}]});
        let rules = json!({"a":{"access":"read"}});
        let [service, credentials, policy] =
            super::tab_states(Some(&saved), "openapi", &rules, "Default");
        assert_eq!(service.0, Mark::Done);
        assert_eq!(
            credentials,
            (Mark::Step(2), "Changed since the last test".to_owned())
        );
        assert_eq!(policy, (Mark::Todo(1), "1 unclassified".to_owned()));

        let tested = json!({"revision":4,"tested_revision":4,"tools":[{"name":"a"}]});
        let [_, credentials, policy] =
            super::tab_states(Some(&tested), "openapi", &rules, "Default");
        assert_eq!(credentials, (Mark::Done, "Passed · 1 tool".to_owned()));
        assert_eq!(policy, (Mark::Done, "All classified".to_owned()));
    }

    #[test]
    fn auto_fit_grids_count_columns_like_css() {
        assert_eq!(super::auto_fit(916.0, 240.0, 16.0, 3), 3);
        assert_eq!(super::auto_fit(916.0, 200.0, 10.0, 2), 2);
        assert_eq!(super::auto_fit(300.0, 240.0, 16.0, 3), 1);
    }
}
