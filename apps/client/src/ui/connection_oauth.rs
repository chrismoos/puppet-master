use super::{forms, state::Action};
use crate::{App, Message};
use iced::{widget::column, Element};
use serde_json::{json, Value};
const FIELDS: [&str; 8] = [
    "grant",
    "token_auth_method",
    "authorization_url",
    "token_url",
    "client_id",
    "scopes",
    "redirect_uri",
    "registration_endpoint",
];
fn field<'a>(app: &'a App, key: &str) -> &'a str {
    app.ui
        .fields
        .get(&format!("connection-edit:oauth:{key}"))
        .map(String::as_str)
        .unwrap_or_default()
}
pub fn seed(app: &mut App, existing: &Value) {
    for key in FIELDS {
        let value = existing[key]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| match key {
                "grant" => "authorization_code".into(),
                "token_auth_method" => "none".into(),
                "redirect_uri" => {
                    let base = app
                        .data
                        .build
                        .get("publicUrl")
                        .and_then(Value::as_str)
                        .filter(|value| !value.trim().is_empty())
                        .unwrap_or(&app.address);
                    url::Url::parse(base)
                        .and_then(|url| url.join("api/connections/oauth/callback"))
                        .map(|url| url.to_string())
                        .unwrap_or_default()
                }
                _ => String::new(),
            });
        app.ui
            .fields
            .insert(format!("connection-edit:oauth:{key}"), value);
    }
}
pub fn config(app: &App, existing: &Value) -> Result<Value, String> {
    let grant = field(app, "grant");
    let auth = field(app, "token_auth_method");
    if !["authorization_code", "client_credentials"].contains(&grant) {
        return Err("Choose an OAuth grant.".into());
    }
    if !["none", "client_secret_post", "client_secret_basic"].contains(&auth) {
        return Err("Choose a token authentication method.".into());
    }
    if grant == "client_credentials" && auth == "none" {
        return Err(
            "Client credentials need a client secret sent in the Basic header or the form.".into(),
        );
    }
    let mut result = if existing.is_object() {
        existing.clone()
    } else {
        json!({})
    };
    for key in FIELDS {
        let value = field(app, key).trim();
        if [
            "authorization_url",
            "token_url",
            "redirect_uri",
            "registration_endpoint",
        ]
        .contains(&key)
            && !value.is_empty()
        {
            let url = url::Url::parse(value)
                .map_err(|_| format!("{key} must be an absolute HTTP or HTTPS URL."))?;
            if !["http", "https"].contains(&url.scheme()) {
                return Err(format!("{key} must be an absolute HTTP or HTTPS URL."));
            }
        }
        result[key] = if key == "registration_endpoint" && value.is_empty() {
            Value::Null
        } else {
            json!(value)
        };
    }
    Ok(result)
}
fn select<'a>(
    app: &'a App,
    key: &str,
    label: &'a str,
    options: &[(&str, &str)],
) -> Element<'a, Message> {
    let choices: Vec<_> = options
        .iter()
        .map(|(id, label)| super::spawn::Choice {
            id: (*id).into(),
            label: (*label).into(),
        })
        .collect();
    let selected = choices
        .iter()
        .find(|choice| choice.id == field(app, key))
        .cloned();
    let key = format!("connection-edit:oauth:{key}");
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
pub fn fields(app: &App) -> Element<'_, Message> {
    let mut body = column![
        select(
            app,
            "grant",
            "OAuth grant",
            &[
                ("authorization_code", "Authorization code (browser sign-in)"),
                (
                    "client_credentials",
                    "Client credentials (no browser sign-in)"
                )
            ]
        ),
        select(
            app,
            "token_auth_method",
            "Token authentication",
            &[
                ("none", "Public client (PKCE)"),
                ("client_secret_basic", "Client secret in Basic header"),
                ("client_secret_post", "Client secret in form")
            ]
        )
    ]
    .spacing(12);
    for (key, label) in [
        ("authorization_url", "Authorization URL"),
        ("token_url", "Token URL"),
        ("client_id", "Client ID"),
        ("scopes", "Scopes"),
        ("redirect_uri", "Redirect URI"),
        ("registration_endpoint", "Client registration endpoint"),
    ] {
        if key == "authorization_url" && field(app, "grant") == "client_credentials" {
            continue;
        }
        body = body.push(forms::input(
            app,
            format!("connection-edit:oauth:{key}"),
            label,
            "",
            false,
        ));
    }
    body.push(forms::input(
        app,
        "connection-edit:secret",
        "Client secret (optional for public clients)",
        "",
        true,
    ))
    .into()
}
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    #[test]
    fn sign_in_registers_when_needed_and_does_not_continue_after_failure() {
        use super::super::state::Request;
        let (mut app, _) = App::boot();
        app.address = "http://127.0.0.1:55983".into();
        app.ui.pages.insert("connection:8".into(),json!({"id":8,"revision":3,"config":{"oauth":{"client_id":"","grant":"authorization_code"}}}));
        app.connection_oauth(8, Operation::Start);
        let pending = app.ui.next_request - 1;
        assert!(matches!(
            app.ui.requests.get(&pending),
            Some(Request::ConnectionOAuth(8, 3, Operation::RegisterThenStart))
        ));
        app.api_result(pending, Err("registration refused".into()));
        assert_eq!(app.ui.next_request - 1, pending);
        app.connection_oauth(8, Operation::Start);
        let pending = app.ui.next_request - 1;
        app.api_result(pending,Ok(std::sync::Arc::new(json!({"id":8,"revision":4,"config":{"oauth":{"client_id":"registered-fixture","registered":true,"grant":"authorization_code"}}}))));
        assert!(app.ui.requests.values().any(|request| matches!(
            request,
            Request::ConnectionOAuth(8, 4, Operation::StartReady)
        )));
        assert!(!app.ui.requests.values().any(|request| matches!(
            request,
            Request::ConnectionOAuth(_, _, Operation::RegisterThenStart)
        )));
    }
    #[test]
    fn oauth_responses_reject_changed_connections_and_invalid_signin_urls() {
        let (mut app, _) = App::boot();
        app.ui.pages.insert(
            "connection:8".into(),
            json!({"id":8,"revision":3,"config":{"oauth":{}}}),
        );
        app.connection_oauth_result(8, 2, Operation::Discover, json!({"client_id":"stale"}));
        assert!(!app.ui.pages.contains_key("oauth-discovery:8"));
        app.connection_oauth_result(8, 3, Operation::Discover, json!({"client_id":"current"}));
        assert_eq!(app.ui.pages["oauth-discovery:8"]["client_id"], "current");
        app.connection_oauth_result(8, 3, Operation::Start, json!({"url":"javascript:void(0)"}));
        assert!(!app.ui.fields.contains_key("oauth-signin:8"));
        app.connection_oauth_result(
            8,
            3,
            Operation::Start,
            json!({"url":"http://127.0.0.1:46330/authorize"}),
        );
        assert!(app.ui.fields.contains_key("oauth-signin:8"));
        app.connection_oauth_result(
            8,
            2,
            Operation::RegisterThenStart,
            json!({"id":8,"revision":3,"config":{"oauth":{"registered":true}}}),
        );
        assert_eq!(
            app.ui.pages["connection:8"]["config"]["oauth"]["registered"],
            true
        );
    }
    #[test]
    fn oauth_defaults_preserve_metadata_and_validate_grant_authentication() {
        let (mut app, _) = App::boot();
        app.address = "http://127.0.0.1:55983".into();
        seed(&mut app, &Value::Null);
        let value = config(&app, &json!({"registered":true})).unwrap();
        assert_eq!(value["registered"], true);
        assert!(value["redirect_uri"]
            .as_str()
            .unwrap()
            .ends_with("/api/connections/oauth/callback"));
        assert_eq!(value["grant"], "authorization_code");
        app.ui.fields.insert(
            "connection-edit:oauth:grant".into(),
            "client_credentials".into(),
        );
        assert!(config(&app, &Value::Null).is_err());
        app.ui.fields.insert(
            "connection-edit:oauth:token_auth_method".into(),
            "client_secret_basic".into(),
        );
        assert!(config(&app, &Value::Null).is_ok());
        app.ui.fields.insert(
            "connection-edit:oauth:token_url".into(),
            "file:///tmp/token".into(),
        );
        assert!(config(&app, &Value::Null).is_err());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Discover,
    RegisterThenStart,
    StartReady,
    Start,
    ReviewDiscovery,
}
impl App {
    pub fn connection_oauth(&mut self, id: u64, mut operation: Operation) {
        if self.connection_busy(id) {
            return;
        }
        if operation == Operation::ReviewDiscovery {
            if let Some(value) = self.ui.pages.get(&format!("oauth-discovery:{id}")).cloned() {
                self.connection_editor_edit(super::connection_editor::Edit::Open(Some(id)));
                seed(self, &value);
                self.ui
                    .fields
                    .insert("connection-edit:auth".into(), "oauth".into());
            }
            return;
        }
        let Some(connection) = self.ui.pages.get(&format!("connection:{id}")) else {
            return;
        };
        let Some(revision) = connection["revision"].as_u64() else {
            return;
        };
        if !connection["deleted_at"].is_null() {
            return;
        }
        let oauth = &connection["config"]["oauth"];
        if operation != Operation::Discover && !oauth.is_object() {
            return;
        }
        if matches!(operation, Operation::Start | Operation::StartReady)
            && oauth["grant"].as_str() == Some("client_credentials")
        {
            return;
        }
        if operation == Operation::Start
            && (oauth["client_id"].as_str().is_none_or(str::is_empty)
                || oauth["registered"].as_bool() == Some(true))
        {
            operation = Operation::RegisterThenStart;
        }
        let redirect = oauth["redirect_uri"]
            .as_str()
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                url::Url::parse(&self.address)
                    .and_then(|url| url.join("api/connections/oauth/callback"))
                    .map(|url| url.to_string())
                    .unwrap_or_default()
            });
        let (suffix, body) = match operation {
            Operation::Discover => ("discover", json!({"redirect_uri":redirect})),
            Operation::RegisterThenStart => ("register", json!({"redirect_uri":redirect})),
            Operation::Start | Operation::StartReady => ("start", json!({})),
            Operation::ReviewDiscovery => return,
        };
        self.ui
            .fields
            .remove(&format!("connection-action-error:{id}"));
        self.ui
            .fields
            .remove(&format!("connection-action-message:{id}"));
        self.ui.fields.remove(&format!("oauth-signin:{id}"));
        self.api(
            super::state::Request::ConnectionOAuth(id, revision, operation),
            "POST",
            &format!("api/connections/{id}/oauth/{suffix}"),
            Some(body),
        );
    }
    pub fn connection_oauth_result(
        &mut self,
        id: u64,
        revision: u64,
        operation: Operation,
        value: Value,
    ) {
        let key = format!("connection:{id}");
        let current = self
            .ui
            .pages
            .get(&key)
            .and_then(|value| value["revision"].as_u64());
        let valid = if matches!(operation, Operation::RegisterThenStart) {
            current.is_some_and(|current| {
                value["revision"]
                    .as_u64()
                    .is_some_and(|revision| revision >= current)
            })
        } else {
            current == Some(revision)
        };
        if !valid {
            self.ui.fields.insert(
                format!("connection-action-error:{id}"),
                "Connection changed during OAuth setup. Refresh before continuing.".into(),
            );
            return;
        }
        match operation {
            Operation::Discover => {
                self.ui.pages.insert(format!("oauth-discovery:{id}"), value);
                self.ui.fields.insert(
                    format!("connection-action-message:{id}"),
                    "OAuth endpoints discovered. Review them and enter your client ID.".into(),
                );
            }
            Operation::RegisterThenStart => {
                self.ui.latest.remove(&key);
                self.ui.pages.insert(key, value);
                self.ui.fields.insert(
                    format!("connection-action-message:{id}"),
                    "OAuth client registered. You can start sign-in.".into(),
                );
                self.load_connections();
                if operation == Operation::RegisterThenStart {
                    self.connection_oauth(id, Operation::StartReady);
                }
            }
            Operation::Start | Operation::StartReady => {
                let url = value["url"]
                    .as_str()
                    .and_then(|value| url::Url::parse(value).ok())
                    .filter(|url| ["http", "https"].contains(&url.scheme()));
                if let Some(url) = url {
                    self.ui
                        .fields
                        .insert(format!("oauth-signin:{id}"), url.into());
                } else {
                    self.ui.fields.insert(
                        format!("connection-action-error:{id}"),
                        "Controller returned no valid OAuth sign-in URL.".into(),
                    );
                }
            }
            Operation::ReviewDiscovery => {}
        }
    }
}
/// The OAuth step's actions on a saved connection: discovery, sign-in,
/// and the note on how the client is identified.
pub fn actions<'a>(app: &'a App, id: u64, value: &'a Value) -> Element<'a, Message> {
    let d = app.ui.design;
    let busy = app.connection_busy(id);
    let oauth = &value["config"]["oauth"];
    let run = |operation| (!busy).then(|| Message::Ui(Action::ConnectionOAuth(id, operation)));
    let mut buttons = iced::widget::row![super::shell::btn(
        d,
        "Discover OAuth endpoints",
        run(Operation::Discover),
        false
    )]
    .spacing(ACTION_GAP);
    if app.ui.pages.contains_key(&format!("oauth-discovery:{id}")) {
        buttons = buttons.push(super::shell::btn(
            d,
            "Review discovered settings",
            run(Operation::ReviewDiscovery),
            false,
        ));
    }
    let client_credentials = oauth["grant"].as_str() == Some("client_credentials");
    let registered = oauth["registered"].as_bool() == Some(true);
    let client = oauth["client_id"].as_str().unwrap_or_default();
    if oauth.is_object() && !client_credentials {
        buttons = buttons.push(super::shell::btn(
            d,
            if client.is_empty() || registered {
                "Register and sign in"
            } else {
                "Sign in with OAuth"
            },
            run(Operation::Start),
            false,
        ));
    }
    if let Some(url) = app.ui.fields.get(&format!("oauth-signin:{id}")) {
        buttons = buttons.push(super::shell::btn(
            d,
            "Open sign-in",
            Some(Message::Ui(Action::Open(url.clone()))),
            false,
        ));
    }
    let note = if client_credentials {
        "Puppet Master requests a token with this client ID and secret whenever it needs one, with no sign-in. Test the connection to check them.".to_owned()
    } else if registered {
        format!("Registered automatically as client {client}. Signing in again registers a fresh client.")
    } else {
        "Without a client ID, sign-in registers this installation with the server automatically. Providers that do not offer that need the client ID they issued.".to_owned()
    };
    column![
        buttons,
        super::shell::txt(d, note, NOTE_SIZE).color(d.color("muted")),
    ]
    .spacing(super::connection_editor::FIELD_GAP)
    .into()
}

const ACTION_GAP: f32 = 6.0;
const NOTE_SIZE: f32 = 11.0;
