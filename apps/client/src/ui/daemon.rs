use super::{
    forms, kit,
    shell::txt,
    spawn::Choice,
    state::{Action, Request},
};
use crate::{App, Message};
use iced::{
    widget::{column, row},
    Element,
};
use serde::Deserialize;

#[derive(Clone, Deserialize)]
pub struct Setting {
    pub key: String,
    pub value: String,
    pub default: String,
    pub set: bool,
    #[serde(default)]
    pub secret: bool,
    #[serde(default)]
    pub options: Vec<String>,
    pub choices_url: Option<String>,
    pub description: String,
}
const MIN_NUMERIC_SETTING: i64 = 1;

fn numeric_draft(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

impl Setting {
    fn is_boolean(&self) -> bool {
        matches!(self.default.as_str(), "true" | "false")
    }

    fn is_numeric(&self) -> bool {
        !self.default.is_empty() && self.default.bytes().all(|byte| byte.is_ascii_digit())
    }

    fn numeric_step(&self) -> (i64, &'static str) {
        match self.key.as_str() {
            "supervisor.max_children" => (1, "sessions"),
            "mobile.access_token_ttl_minutes" | "mobile.enrollment_token_ttl_minutes" => {
                (5, "minutes")
            }
            "mobile.refresh_token_ttl_days" => (1, "days"),
            "mobile.socket_ticket_ttl_seconds" => (5, "seconds"),
            "push.dedupe_window_hours" => (1, "hours"),
            _ => (1, ""),
        }
    }

    fn stepped_value(&self, draft: &str, increase: bool) -> i64 {
        let (step, _) = self.numeric_step();
        let delta = if increase { step } else { -step };
        numeric_draft(draft)
            .unwrap_or(MIN_NUMERIC_SETTING)
            .saturating_add(delta)
            .max(MIN_NUMERIC_SETTING)
    }

    fn accepts_selection(&self, value: &str) -> bool {
        if self.is_boolean() {
            matches!(value, "true" | "false")
        } else {
            !self.secret && self.options.iter().any(|option| option == value)
        }
    }

    fn choices(&self) -> Vec<Choice> {
        let mut options = self.options.clone();
        if !options.contains(&self.value) {
            options.insert(0, self.value.clone());
        }
        options
            .into_iter()
            .map(|id| Choice {
                label: if id.is_empty() {
                    "not set".into()
                } else {
                    id.clone()
                },
                id,
            })
            .collect()
    }
}

impl App {
    fn daemon_settings_refreshing(&self) -> bool {
        self.ui
            .requests
            .values()
            .any(|request| matches!(request, Request::Page(key) if key == "daemon"))
    }

    pub fn cancel_setting(&mut self, key: String) {
        if self.daemon_settings_refreshing()
            || self
                .ui
                .requests
                .values()
                .any(|request| matches!(request, Request::Setting(other) if other == &key))
        {
            return;
        }
        self.ui.fields.remove(&format!("setting:{key}"));
        self.ui.fields.remove(&format!("setting-status:{key}"));
    }

    pub fn step_setting(&mut self, key: String, increase: bool) {
        if self.daemon_settings_refreshing()
            || self
                .ui
                .requests
                .values()
                .any(|request| matches!(request, Request::Setting(other) if other == &key))
        {
            return;
        }
        let Some(setting) = settings(self)
            .into_iter()
            .find(|setting| setting.key == key && setting.is_numeric())
        else {
            return;
        };
        let field = format!("setting:{key}");
        let value = setting.stepped_value(forms::value(self, &field, &setting.value), increase);
        self.ui.fields.insert(field, value.to_string());
        self.ui.fields.remove(&format!("setting-status:{key}"));
        self.write_setting(key, false);
    }

    pub fn select_setting(&mut self, key: String, value: String) {
        if self.daemon_settings_refreshing()
            || self
                .ui
                .requests
                .values()
                .any(|request| matches!(request, Request::Setting(other) if other == &key))
        {
            return;
        }
        let Some(setting) = settings(self)
            .into_iter()
            .find(|setting| setting.key == key)
        else {
            return;
        };
        if !setting.accepts_selection(&value) || setting.value == value {
            return;
        }
        let reset = value.is_empty();
        self.ui.fields.insert(format!("setting:{key}"), value);
        self.ui.fields.remove(&format!("setting-status:{key}"));
        self.write_setting(key, reset);
    }

    pub fn discard_failed_selection(&mut self, key: &str) {
        if settings(self).iter().any(|setting| {
            setting.key == key && (setting.is_boolean() || !setting.options.is_empty())
        }) {
            self.ui.fields.remove(&format!("setting:{key}"));
        }
    }

    pub fn write_setting(&mut self, key: String, reset: bool) {
        if self.daemon_settings_refreshing()
            || self
                .ui
                .requests
                .values()
                .any(|r| matches!(r, Request::Setting(other) if other == &key))
        {
            return;
        }
        let settings = settings(self);
        let Some(setting) = settings.iter().find(|setting| setting.key == key) else {
            return;
        };
        let field = format!("setting:{key}");
        let draft = self.ui.fields.get(&field).map(String::as_str);
        let Some(value) = setting_write(setting, draft, reset) else {
            if !reset && setting.is_numeric() && draft.is_some() {
                self.ui.fields.remove(&field);
            }
            return;
        };
        let path = format!("api/settings/{}", super::approvals::segment(&key));
        self.api(
            Request::Setting(key),
            "PUT",
            &path,
            Some(serde_json::json!({"value":value})),
        );
    }
    pub fn load_setting_choices(&mut self, key: String) {
        let settings = settings(self);
        if let Some(path) = settings
            .iter()
            .find(|s| s.key == key)
            .and_then(|s| s.choices_url.as_deref())
        {
            if !path.starts_with("/api/") || path.contains('\\') {
                self.ui.fields.insert(
                    format!("setting-status:{key}"),
                    "The controller returned an invalid choices path.".into(),
                );
                return;
            }
            self.api(
                Request::Page(format!("setting-choices:{key}")),
                "GET",
                path.trim_start_matches('/'),
                None,
            );
        }
    }
}
fn setting_write(setting: &Setting, draft: Option<&str>, reset: bool) -> Option<Option<String>> {
    if reset {
        return setting.set.then_some(None);
    }
    let draft = draft?;
    if setting.is_numeric() {
        let normalized = numeric_draft(draft)?.max(MIN_NUMERIC_SETTING).to_string();
        return (normalized != setting.value).then_some(Some(normalized));
    }
    if (setting.secret && draft.is_empty()) || (!setting.secret && draft == setting.value) {
        return None;
    }
    Some(Some(draft.to_owned()))
}
fn settings(app: &App) -> Vec<Setting> {
    app.ui
        .pages
        .get("daemon")
        .and_then(|p| p.get("settings"))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}
fn category(key: &str) -> &str {
    if key.starts_with("spawn.") {
        "Agent terminal"
    } else if key.starts_with("updates.") {
        "Updates"
    } else if key.starts_with("supervisor.") {
        "Supervisors"
    } else if key.starts_with("voice.") {
        "Voice"
    } else if key.starts_with("mobile.") || key.starts_with("push.") {
        "Mobile app"
    } else {
        "General"
    }
}
fn title(key: &str) -> String {
    match key {
        "spawn.fullscreen" => "Fullscreen alternate screen for Claude Code",
        "spawn.truecolor" => "24-bit truecolor",
        "spawn.program_status" => "Program Status (OSC 7501) reports",
        "updates.check_enabled" => "Check for controller updates automatically",
        "supervisor.max_children" => "Concurrent children per supervisor",
        "mobile.access_token_ttl_minutes" => "Access token lifetime",
        "mobile.refresh_token_ttl_days" => "Refresh token lifetime",
        "mobile.enrollment_token_ttl_minutes" => "Enrollment token lifetime",
        "mobile.socket_ticket_ttl_seconds" => "Socket ticket lifetime",
        "push.dedupe_window_hours" => "Push deduplication window",
        "push.events" => "Push notification events",
        "push.scope" => "Push notification recipient scope",
        "push.gateway.url" => "Push gateway relay URL",
        _ => {
            return key
                .split_once('.')
                .map(|(_, tail)| tail)
                .unwrap_or(key)
                .replace('_', " ")
        }
    }
    .into()
}
fn matches_filter(setting: &Setting, query: &str) -> bool {
    query.is_empty()
        || [&setting.key, &title(&setting.key), &setting.description]
            .into_iter()
            .any(|text| text.to_lowercase().contains(query))
}

fn config_command(setting: &Setting) -> String {
    let value = if setting.secret {
        "<value>"
    } else {
        &setting.value
    };
    format!("pm config set {} {value}", setting.key)
}

/// The dashboard's descriptions under each settings category.
fn category_note(category: &str) -> Option<&'static str> {
    match category {
        "Agent terminal" => Some("How spawned agents see their terminal"),
        "Supervisors" => Some("Session concurrency limits"),
        "Voice" => Some("What the microphone reasons with and speaks through"),
        "Mobile app" => Some("Token lifetimes and push delivery"),
        _ => None,
    }
}

/// A setting's text field: committed on Enter or when focus leaves it.
fn setting_field<'a>(
    app: &App,
    setting: &Setting,
    blocked: bool,
    width: f32,
    centered: bool,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let commit = Message::Ui(Action::WriteSetting(setting.key.clone(), false));
    let key = format!("setting:{}", setting.key);
    let value =
        forms::value(app, &key, if setting.secret { "" } else { &setting.value }).to_owned();
    let placeholder = if !setting.secret {
        ""
    } else if setting.set {
        "stored"
    } else {
        "not set"
    };
    let mut input = super::controls::input(placeholder, &value)
        .secure(setting.secret)
        .font(d.font())
        .size(d.px("base-font-size"))
        .line_height(iced::widget::text::LineHeight::Relative(1.5))
        .on_input(move |value| Message::Ui(Action::Field(key.clone(), value)))
        .on_submit(commit.clone());
    input = if centered {
        input
            .padding(iced::Padding {
                top: 4.0,
                bottom: 4.0,
                ..Default::default()
            })
            .align_center()
            .style(kit::stepper_field)
    } else {
        input.padding(d.control_padding()).style(kit::input_style)
    };
    kit::sized(
        input.width(iced::Fill).commit_on_blur(
            commit,
            Message::Ui(Action::CancelSetting(setting.key.clone())),
            blocked,
        ),
        width,
    )
}

/// The key line under a setting: its config key, which copies the command,
/// then where a changed value came from and how to reset it.
fn key_line<'a>(app: &App, setting: &Setting) -> Element<'a, Message> {
    let d = app.ui.design;
    let mut line = row![kit::key_button(
        d,
        setting.key.clone(),
        Message::Ui(Action::Copy(config_command(setting)))
    )]
    .align_y(iced::Center);
    if setting.set {
        let default = if setting.default.is_empty() {
            "empty"
        } else {
            &setting.default
        };
        let note = |text: String| {
            txt(d, text, 11.0)
                .line_height(iced::widget::text::LineHeight::Relative(1.5))
                .color(d.color("amber"))
        };
        line = line
            .push(note(format!(" · changed from {default} · ")))
            .push(
                super::controls::button(
                    txt(d, "reset", 11.0)
                        .line_height(iced::widget::text::LineHeight::Relative(1.5))
                        .color(d.color("muted")),
                )
                .padding(0)
                .style(|_, _| iced::widget::button::Style::default())
                .on_press(Message::Ui(Action::WriteSetting(setting.key.clone(), true))),
            );
    }
    line.wrap().into()
}

fn setting_control<'a>(app: &App, setting: &Setting, busy: bool) -> Element<'a, Message> {
    let d = app.ui.design;
    let blocked = busy || app.daemon_settings_refreshing();
    let value = forms::value(app, &format!("setting:{}", setting.key), &setting.value).to_owned();
    if setting.is_boolean() {
        let key = setting.key.clone();
        let next = (value != "true").to_string();
        return kit::switch(
            d,
            value == "true",
            (!blocked).then(|| Message::Ui(Action::SelectSetting(key, next))),
        );
    }
    if setting.is_numeric() {
        let (_, unit) = setting.numeric_step();
        return kit::stepper(
            d,
            setting_field(app, setting, blocked, kit::FIELD_SMALL, true),
            (!blocked).then(|| Message::Ui(Action::StepSetting(setting.key.clone(), false))),
            (!blocked).then(|| Message::Ui(Action::StepSetting(setting.key.clone(), true))),
            unit,
        );
    }
    if !setting.options.is_empty() {
        let choices = setting.choices();
        let selected = choices.iter().find(|choice| choice.id == value).cloned();
        let key = setting.key.clone();
        let control = super::select::pick_list(choices, selected, move |choice| {
            Message::Ui(Action::SelectSetting(key.clone(), choice.id))
        })
        .padding(d.control_padding())
        .font(d.font())
        .width(iced::Fill)
        .style(super::design::select)
        .menu_style(super::design::menu)
        .text_size(d.px("base-font-size"));
        return kit::sized(super::controls::gate(control, blocked), kit::FIELD_MEDIUM);
    }
    let mut controls = row![setting_field(
        app,
        setting,
        blocked,
        kit::FIELD_MEDIUM,
        false
    )]
    .spacing(8)
    .align_y(iced::Center);
    if setting.secret && setting.set {
        controls = controls.push(super::shell::btn(
            d,
            "Clear",
            (!blocked).then(|| Message::Ui(Action::WriteSetting(setting.key.clone(), true))),
            false,
        ));
    }
    if !setting.secret && setting.choices_url.is_some() {
        controls = controls.push(super::shell::btn(
            d,
            "List",
            (!blocked).then(|| Message::Ui(Action::SettingChoices(setting.key.clone()))),
            false,
        ));
    }
    if let Some(choices) = app
        .ui
        .pages
        .get(&format!("setting-choices:{}", setting.key))
        .and_then(|p| p.get("options"))
        .and_then(serde_json::Value::as_array)
    {
        let options: Vec<Choice> = choices
            .iter()
            .filter_map(|c| {
                Some(Choice {
                    id: c.get("id")?.as_str()?.into(),
                    label: c.get("name")?.as_str()?.into(),
                })
            })
            .collect();
        let available = format!("{} available", options.len());
        let key = setting.key.clone();
        controls = controls.push(kit::sized(
            super::select::pick_list(options, None, move |choice| {
                Message::Ui(Action::SelectSetting(key.clone(), choice.id))
            })
            .placeholder(available)
            .padding(d.control_padding())
            .font(d.font())
            .width(iced::Fill)
            .style(super::design::select)
            .menu_style(super::design::menu)
            .text_size(d.px("base-font-size")),
            kit::FIELD_SMALL,
        ));
    }
    controls.into()
}

pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let query = forms::value(app, "daemon:query", "").trim().to_lowercase();
    let filter = kit::sized(
        super::controls::input("Filter settings", forms::value(app, "daemon:query", ""))
            .font(d.font())
            .size(d.px("base-font-size"))
            .line_height(iced::widget::text::LineHeight::Relative(1.5))
            .padding(d.control_padding())
            .style(kit::input_style)
            .width(iced::Fill)
            .on_input(|value| Message::Ui(Action::Field("daemon:query".into(), value))),
        kit::FIELD_SMALL,
    );
    let mut page = column![kit::page_head(
        d,
        "Daemon",
        kit::description(
            d,
            "Controller-wide defaults and limits. A change applies to sessions spawned after it, and each one is also a pm config set key."
        ),
        Some(filter),
    )];
    if let Some(error) = app.ui.fields.get("page-error:daemon") {
        page = page.push(txt(d, error, 12.0).color(d.color("red")));
    }
    if !app.ui.pages.contains_key("daemon") {
        return page.push(txt(d, "Loading settings…", 13.0)).into();
    }
    let mut settings = settings(app);
    settings.retain(|setting| matches_filter(setting, &query));
    if settings.is_empty() && !query.is_empty() {
        return page
            .push(kit::empty(
                d,
                "No setting matches that filter",
                "Filter matches a setting's name, its description, or its config key.",
                vec![super::shell::btn(
                    d,
                    "Clear filter",
                    Some(Message::Ui(Action::Field(
                        "daemon:query".into(),
                        String::new(),
                    ))),
                    false,
                )],
            ))
            .into();
    }
    let mut first = true;
    for group in [
        "Agent terminal",
        "Supervisors",
        "Voice",
        "Mobile app",
        "General",
    ] {
        let items: Vec<_> = settings
            .iter()
            .filter(|setting| category(&setting.key) == group)
            .collect();
        if items.is_empty() {
            continue;
        }
        let rows = items
            .into_iter()
            .map(|setting| {
                let busy = app
                    .ui
                    .requests
                    .values()
                    .any(|r| matches!(r, Request::Setting(other) if other == &setting.key));
                let mut key = column![key_line(app, setting)];
                if let Some(message) = app
                    .ui
                    .fields
                    .get(&format!("setting-status:{}", setting.key))
                {
                    key = key.push(txt(d, message, 11.0).color(d.color("red")));
                }
                kit::list_row(
                    d,
                    kit::row_main(
                        d,
                        title(&setting.key),
                        setting.description.clone(),
                        Some(key.into()),
                    ),
                    setting_control(app, setting, busy),
                    setting.set,
                )
            })
            .collect();
        page = page.push(kit::section(
            d,
            group,
            category_note(group),
            kit::list(d, rows),
            first,
        ));
        first = false;
    }
    page.into()
}

#[cfg(test)]
mod tests {
    use super::Setting;

    #[test]
    fn cancel_discards_only_the_unsaved_field_and_sends_no_write() {
        let mut app = crate::App::boot().0;
        app.ui
            .fields
            .insert("setting:changed".into(), "draft".into());
        app.ui
            .fields
            .insert("setting-status:changed".into(), "Denied".into());
        app.ui.fields.insert("setting:other".into(), "keep".into());
        let _ = app.ui_update(super::Action::CancelSetting("changed".into()));
        assert!(!app.ui.fields.contains_key("setting:changed"));
        assert!(!app.ui.fields.contains_key("setting-status:changed"));
        assert_eq!(app.ui.fields["setting:other"], "keep");
        assert!(app.ui.requests.is_empty());
    }

    #[test]
    fn rejected_typed_setting_keeps_draft_and_reports_error() {
        let mut app = crate::App::boot().0;
        let key = "supervisor.max_children";
        app.ui.pages.insert(
            "daemon".into(),
            serde_json::json!({"settings":[{
                "key": key, "value": "8", "default": "8", "set": false, "description": "Limit"
            }]}),
        );
        app.ui.fields.insert(format!("setting:{key}"), "12".into());
        let _ = app.ui_update(super::Action::WriteSetting(key.into(), false));
        let id = *app
            .ui
            .requests
            .iter()
            .find_map(|(id, request)| {
                matches!(request, super::Request::Setting(other) if other == key).then_some(id)
            })
            .unwrap();
        app.api_result(id, Err(String::from("Denied").into()));
        assert_eq!(app.ui.fields[&format!("setting:{key}")], "12");
        assert_eq!(app.ui.fields[&format!("setting-status:{key}")], "Denied");
    }

    #[test]
    fn numeric_steps_use_reference_increments_and_drafts_require_decimal_digits() {
        let setting: super::Setting = serde_json::from_value(serde_json::json!({
            "key": "mobile.socket_ticket_ttl_seconds", "value": "10", "default": "10",
            "set": false, "description": ""
        }))
        .unwrap();
        assert_eq!(setting.numeric_step(), (5, "seconds"));
        assert_eq!(setting.stepped_value("10", true), 15);
        assert_eq!(setting.stepped_value("2", false), 1);
        assert_eq!(
            super::setting_write(&setting, Some(" 0 "), false),
            Some(Some("1".into()))
        );
        assert_eq!(super::setting_write(&setting, Some("invalid"), false), None);
        assert_eq!(super::setting_write(&setting, Some(" -4 "), false), None);
        assert_eq!(super::setting_write(&setting, Some("+4"), false), None);
        assert_eq!(
            super::setting_write(&setting, Some("0012"), false),
            Some(Some("12".into()))
        );
    }

    #[test]
    fn invalid_and_unchanged_numeric_drafts_revert_without_sending_a_write() {
        let mut app = crate::App::boot().0;
        let key = "supervisor.max_children";
        app.ui.pages.insert(
            "daemon".into(),
            serde_json::json!({"settings":[{"key":key,"value":"8","default":"8","set":false,"description":""}]}),
        );
        let field = format!("setting:{key}");
        for draft in ["-5", "abc", "0008"] {
            app.ui.fields.insert(field.clone(), draft.to_owned());
            app.write_setting(key.to_owned(), false);
            assert!(!app.ui.fields.contains_key(&field));
            assert!(app.ui.requests.is_empty());
        }
    }

    #[test]
    fn choice_preserves_stored_value_and_only_submits_advertised_options() {
        let mut app = crate::App::boot().0;
        let key = "push.scope";
        app.ui.pages.insert(
            "daemon".into(),
            serde_json::json!({"settings":[{
                "key": key, "value": "legacy", "default": "default", "set": true,
                "options": ["default", "all"], "description": "Scope"
            }]}),
        );
        let setting = super::settings(&app).remove(0);
        assert_eq!(setting.choices()[0].id, "legacy");
        app.select_setting(key.into(), "unlisted".into());
        assert!(app.ui.requests.is_empty());
        app.select_setting(key.into(), "all".into());
        assert_eq!(app.ui.fields["setting:push.scope"], "all");
        assert!(app
            .ui
            .requests
            .values()
            .any(|request| { matches!(request, super::Request::Setting(other) if other == key) }));
    }

    #[test]
    fn switch_submits_immediately_and_rolls_back_when_rejected() {
        let (mut app, _) = crate::App::boot();
        let key = "spawn.truecolor";
        app.ui.pages.insert(
            "daemon".into(),
            serde_json::json!({"settings":[{
                "key": key, "value": "true", "default": "true", "set": false,
                "description": "Truecolor"
            }]}),
        );
        app.select_setting(key.into(), "false".into());
        let id = *app
            .ui
            .requests
            .iter()
            .find_map(|(id, request)| {
                matches!(request, super::Request::Setting(other) if other == key).then_some(id)
            })
            .unwrap();
        assert_eq!(app.ui.fields["setting:spawn.truecolor"], "false");
        app.select_setting(key.into(), "true".into());
        assert_eq!(app.ui.fields["setting:spawn.truecolor"], "false");
        app.api_result(id, Err(String::from("Denied").into()));
        assert!(!app.ui.fields.contains_key("setting:spawn.truecolor"));
        assert_eq!(app.ui.fields["setting-status:spawn.truecolor"], "Denied");
    }

    #[test]
    fn daemon_filter_covers_key_title_and_description_and_copy_redacts_secrets() {
        let mut setting: super::Setting = serde_json::from_value(serde_json::json!({
            "key": "push.gateway.url",
            "value": "private-value",
            "default": "",
            "set": true,
            "description": "Relay address",
            "secret": true
        }))
        .unwrap();
        assert!(super::matches_filter(&setting, "gateway.url"));
        assert!(super::matches_filter(&setting, "gateway relay"));
        assert!(super::matches_filter(&setting, "relay address"));
        assert!(!super::matches_filter(&setting, "private-value"));
        assert_eq!(
            super::config_command(&setting),
            "pm config set push.gateway.url <value>"
        );
        setting.secret = false;
        assert_eq!(
            super::config_command(&setting),
            "pm config set push.gateway.url private-value"
        );
    }

    #[test]
    fn an_empty_secret_draft_never_clears_a_stored_credential() {
        let setting = Setting {
            key: "credential".into(),
            value: String::new(),
            default: String::new(),
            set: true,
            secret: true,
            options: vec![],
            choices_url: None,
            description: String::new(),
        };
        assert_eq!(super::setting_write(&setting, None, false), None);
        assert_eq!(super::setting_write(&setting, Some(""), false), None);
        assert_eq!(
            super::setting_write(&setting, Some("replacement"), false),
            Some(Some("replacement".into()))
        );
        assert_eq!(super::setting_write(&setting, None, true), Some(None));
    }

    #[test]
    fn settings_without_optional_metadata_remain_editable() {
        let setting: Setting = serde_json::from_value(serde_json::json!({
            "key": "spawn.truecolor", "value": "true", "default": "false", "set": true,
            "description": "24-bit truecolor"
        }))
        .unwrap();
        assert!(!setting.secret);
        assert!(setting.options.is_empty());
        assert!(setting.choices_url.is_none());
        assert_eq!(setting.value, "true");
        assert_eq!(super::category(&setting.key), "Agent terminal");
    }
}
