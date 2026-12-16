use super::{
    design::{Appearance, UiTheme},
    state::{Action, Overlay, Request, Route},
};
use crate::{App, Message, Workspace};
use iced::Task;
use pm_protocol::domain::ClientMsg;
use std::sync::Arc;

impl App {
    pub fn note_scroll(&mut self, area: &'static str, offset: (f32, f32)) -> Task<Message> {
        if self
            .ui
            .scroll_fade
            .record(area, offset, super::state::now())
        {
            super::scroll_fade::settle_after(area, super::scroll_fade::HIDE_AFTER_MS)
        } else {
            Task::none()
        }
    }
    pub fn form_busy(&self, key: &str) -> bool {
        self.ui.commands.values().any(|tag| tag == key)
    }
    pub fn form_command(&mut self, key: &str, command: ClientMsg) {
        self.form_commands(key, vec![command]);
    }
    pub fn form_commands(&mut self, key: &str, commands: Vec<ClientMsg>) {
        if commands.is_empty() || self.form_busy(key) {
            return;
        }
        for command in commands {
            let seq = self.backend.command(command);
            self.ui.commands.insert(seq, key.into());
        }
    }
    pub fn form_result(&mut self, seq: u64, result: &Result<Option<u64>, String>) {
        if let Some(key) = self.ui.commands.remove(&seq) {
            match result {
                Ok(created) => {
                    self.flush_model_profile(&key, *created);
                    if !self.form_busy(&key) {
                        self.ui
                            .fields
                            .retain(|field, _| !field.starts_with(&format!("{key}:")));
                    }
                }
                Err(error) => {
                    if self
                        .ui
                        .pending_profile
                        .as_ref()
                        .is_some_and(|pending| pending.key == key)
                    {
                        self.ui.pending_profile = None;
                    }
                    self.status = error.clone();
                }
            }
        }
    }
    pub fn api(
        &mut self,
        kind: Request,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) {
        let id = self.ui.next_request;
        self.ui.next_request += 1;
        if let Request::Page(key) = &kind {
            self.ui.latest.insert(key.clone(), id);
        }
        self.ui.requests.insert(id, kind);
        self.backend.request(id, method.into(), path.into(), body);
    }
    pub fn api_result(
        &mut self,
        id: u64,
        result: Result<Arc<serde_json::Value>, crate::http_error::Failure>,
    ) {
        let Some(request) = self.ui.requests.remove(&id) else {
            return;
        };
        if matches!(request, Request::Activity) {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Request::ShareToken(forward, destination) = request {
            if self
                .data
                .forwards
                .get(&forward)
                .is_some_and(|share| share.url == destination)
            {
                match result
                    .map_err(|error| error.message)
                    .and_then(|value| super::share::token_url(&destination, &value))
                {
                    Ok(url) => self.open_external(&url),
                    Err(error) => self.status = format!("Could not open share: {error}"),
                }
            }
            return;
        }
        if let Request::TerminalHistory {
            terminal,
            generation,
            cursor,
        } = &request
        {
            if let Err(error) = &result {
                self.terminal_history_result(
                    *terminal,
                    *generation,
                    cursor.clone(),
                    Err(error.clone()),
                );
                return;
            }
        }
        if let Request::PaneOutput(key) = request {
            if self.session == Some(key.session)
                && self
                    .data
                    .layouts
                    .get(&key.session)
                    .and_then(|layout| {
                        crate::pane_layout::ended_output(&layout.json, key.session, &key.pane)
                    })
                    .as_ref()
                    == Some(&key)
            {
                let output = result.map_err(|error| error.message).and_then(|value| {
                    value
                        .as_str()
                        .map(|text| text.trim_end().to_owned())
                        .ok_or_else(|| "Invalid pane output response".into())
                });
                self.ui.pane_output.insert(key, output);
            }
            return;
        }
        if let Request::PaneMutation(..) = request {
            if let Err(error) = result {
                self.status = format!("Could not update pane: {}", error.message);
            }
            return;
        }
        if let Request::OpenShellPane(session) = request {
            if let Err(error) = result {
                self.ui.pending_pane_focus.remove(&session);
                self.status = format!("Could not open shell pane: {}", error.message);
            }
            return;
        }
        if let Request::OpenSharePane(session) = request {
            if let Err(error) = result {
                self.refresh_saved_layout(session);
                self.status = if matches!(error.status, Some(404 | 405)) {
                    "Update the controller to open shares in a pane.".into()
                } else {
                    format!("Could not open share: {}", error.message)
                };
            }
            return;
        }
        if let Request::SavePaneLayout(session) = request {
            if let Err(error) = result {
                self.refresh_saved_layout(session);
                self.status = format!("Could not save pane layout: {}", error.message);
            }
            return;
        }
        if let Request::WarmPreview(work) = &request {
            self.warm_preview_result(work.clone(), result);
            return;
        }
        if let Request::SpawnHarness(command, offer_install) = request {
            self.spawn_harness_result(
                id,
                *command,
                offer_install,
                result.map_err(|error| error.message).as_deref(),
            );
            return;
        }
        let connections = matches!(&request,Request::Page(key) if key=="connections");
        match result {
            Ok(value) => match request {
                Request::Activity => {}
                #[cfg(not(target_arch = "wasm32"))]
                Request::ShareToken(..) => {}
                Request::SpawnHarness(..)
                | Request::WarmPreview(_)
                | Request::SavePaneLayout(_)
                | Request::OpenShellPane(_)
                | Request::OpenSharePane(_)
                | Request::PaneMutation(..)
                | Request::PaneOutput(_) => {}
                Request::TerminalHistory {
                    terminal,
                    generation,
                    cursor,
                } => self.terminal_history_result(terminal, generation, cursor, Ok(value)),
                Request::ReviewMetadata(review, generation) => {
                    self.review_metadata_result(review, generation, (*value).clone())
                }
                Request::ReviewTree(review, generation, snapshot) => {
                    self.review_tree_result(review, generation, snapshot, (*value).clone())
                }
                Request::ReviewDetail(review, generation) => {
                    self.review_detail_result(review, generation, (*value).clone())
                }
                Request::ReviewImage(_, _, _) => {}
                Request::ReviewPreview(review, generation) => {
                    self.review_preview_result(review, generation, (*value).clone());
                }
                Request::ReviewDiff(review, generation) => {
                    self.review_diff_result(review, generation, (*value).clone())
                }
                Request::ReviewStack(review, generation) => {
                    self.review_stack_result(review, generation, &value)
                }
                Request::ReviewStackPreview(review, generation, path) => {
                    self.review_stack_preview_result(review, generation, path, Ok(&*value))
                }
                Request::SchemaImport(generation) => {
                    if generation == self.ui.connection_editor.generation {
                        self.ui.connection_editor.file_busy = false;
                        if self
                            .ui
                            .fields
                            .get("connection-edit:kind")
                            .map(String::as_str)
                            == Some("openapi")
                        {
                            self.ui.connection_editor.schema =
                                iced::widget::text_editor::Content::with_text(
                                    &serde_json::to_string_pretty(&*value).unwrap_or_default(),
                                );
                            self.ui.connection_editor.notice =
                                "Schema imported. Review it before saving.".into();
                        }
                    }
                }
                Request::ConnectionOAuth(id, revision, operation) => {
                    self.connection_oauth_result(id, revision, operation, (*value).clone())
                }
                Request::ConnectionProposal(id, proposal_id, accept) => {
                    let key = format!("connection:{id}");
                    let current = self
                        .ui
                        .pages
                        .get(&key)
                        .and_then(|value| value["revision"].as_u64())
                        .unwrap_or_default();
                    let replacement = self
                        .ui
                        .pages
                        .get(&key)
                        .and_then(|value| value["policy_proposal"]["id"].as_str())
                        .is_some_and(|id| id != proposal_id);
                    if !replacement
                        && value["revision"]
                            .as_u64()
                            .is_some_and(|revision| revision >= current)
                    {
                        self.ui.latest.remove(&key);
                        self.ui.pages.insert(key, (*value).clone());
                        if accept && self.ui.connection_editor.id == Some(id) {
                            self.reseed_connection_draft(id);
                        }
                    }
                    self.ui.fields.insert(
                        format!("connection-action-message:{id}"),
                        if accept {
                            "Proposal applied."
                        } else {
                            "Proposal dismissed."
                        }
                        .into(),
                    );
                    self.load_connections();
                }
                Request::ConnectionOperation(id, operation) => {
                    if let Some(result) = value.get("test_result") {
                        self.ui
                            .pages
                            .insert(format!("connection-test-result:{id}"), result.clone());
                    }
                    let key = format!("connection:{id}");
                    let latest = self
                        .ui
                        .pages
                        .get(&key)
                        .and_then(|value| value["revision"].as_u64())
                        .unwrap_or_default();
                    if value["revision"]
                        .as_u64()
                        .is_some_and(|revision| revision >= latest)
                    {
                        self.ui.latest.remove(&key);
                        self.ui.pages.insert(key, (*value).clone());
                    }
                    let message = match operation {
                        super::connection_actions::Operation::Test => "Connection test completed.",
                        super::connection_actions::Operation::Update => "",
                        super::connection_actions::Operation::ReadTool => {
                            "Read-tool test completed. Inspect the result."
                        }
                        super::connection_actions::Operation::Active(true) => {
                            "Connection activated. Agents can now use its tools."
                        }
                        super::connection_actions::Operation::Active(false) => {
                            "Connection disabled. Pending calls canceled."
                        }
                        super::connection_actions::Operation::Remove => "Connection removed.",
                    };
                    if value["test_result"]["isError"].as_bool() == Some(true) {
                        self.ui.fields.insert(
                            format!("connection-action-error:{id}"),
                            "Read-tool test returned an error. Inspect the result.".into(),
                        );
                    } else if !message.is_empty() {
                        self.ui
                            .fields
                            .insert(format!("connection-action-message:{id}"), message.into());
                    }
                    if matches!(self.ui.overlay,Some(Overlay::ConnectionConfirm(target,op)) if target==id&&op==operation)
                    {
                        self.ui.overlay = None;
                    }
                    if operation == super::connection_actions::Operation::Remove {
                        self.ui.fields.remove("connections:selected");
                    }
                    self.load_connections();
                }
                Request::ConnectionSave(generation) => {
                    if generation == self.ui.connection_editor.generation {
                        self.ui.connection_editor.busy = false;
                        if let Some(id) = value["id"].as_u64() {
                            self.ui
                                .pages
                                .insert(format!("connection:{id}"), (*value).clone());
                            self.ui
                                .fields
                                .insert("connections:selected".into(), id.to_string());
                            if matches!(self.ui.overlay, Some(Overlay::ConnectionEditor)) {
                                self.ui.overlay = None;
                            }
                            self.ui.pages.remove(&format!("connection-refusal:{id}"));
                            self.ui
                                .pages
                                .remove(&format!("connection-test-result:{id}"));
                            self.ui
                                .fields
                                .remove(&format!("connection-action-message:{id}"));
                            self.ui
                                .fields
                                .remove(&format!("connection-action-error:{id}"));
                            self.ui
                                .fields
                                .retain(|key, _| !key.starts_with("connection-edit:"));
                            self.load_connections();
                        } else {
                            self.ui.connection_editor.error="The save completed without a connection identity. Refresh before trying again.".into();
                        }
                    }
                }
                Request::Enrollment(version) => {
                    if version == self.ui.enrollment.version {
                        self.ui.enrollment.finish((*value).clone());
                    }
                }
                Request::Worker(id, operation) => {
                    self.ui.fields.remove(&format!("worker-error:{id}"));
                    if matches!(self.ui.overlay,Some(Overlay::WorkerConfirm(target,pending)) if target==id&&pending==operation)
                    {
                        self.ui.overlay = None;
                    }
                }
                Request::Decision(id, approve) => {
                    let status = value["status"].as_str().unwrap_or("unknown").to_owned();
                    self.ui.approval_decisions.insert(
                        id.clone(),
                        super::approvals::DecisionFeedback::Confirmed { approve, status },
                    );
                    self.load_approvals();
                    let path = format!(
                        "api/connection-approvals/{}",
                        super::approvals::segment(&id)
                    );
                    self.api(Request::Page(format!("approval:{id}")), "GET", &path, None);
                }
                Request::Setting(key) => {
                    self.ui.fields.remove(&format!("setting:{key}"));
                    self.ui
                        .fields
                        .insert(format!("setting-status:{key}"), "Saved.".into());
                    self.api(Request::Page("daemon".into()), "GET", "api/settings", None);
                    if key == "updates.check_enabled" {
                        self.api(Request::Build, "GET", "api/version", None);
                        self.api(Request::Page("about".into()), "GET", "api/version", None);
                    }
                }
                Request::RevokeDevice(_) => self.load_devices(),
                Request::Catalog(id) => self.catalog_http_result(id, None),
                Request::Directory(target, version) => {
                    self.directory_result(target, version, Some(&value))
                }
                Request::Build => {
                    self.data.build = (*value).clone();
                    self.ui
                        .client_update
                        .sync_controller_notes(&self.data.build);
                }
                Request::CheckVersion => {
                    self.ui.fields.remove("about:check-error");
                    self.data.build = (*value).clone();
                    self.ui.pages.insert("about".into(), (*value).clone());
                    self.ui
                        .client_update
                        .sync_controller_notes(&self.data.build);
                }
                Request::Preference {
                    key,
                    value,
                    revision,
                } => {
                    if revision == self.ui.preference_revision {
                        if let Some(value) = &value {
                            self.data.preferences.insert(key.clone(), value.to_string());
                        } else {
                            self.data.preferences.remove(&key);
                        }
                        self.apply_preferences();
                    }
                    if key == super::terminal_theme::USER_TERMINAL_THEME_KEY {
                        self.ui.fields.insert(
                            format!("preference-message:{key}"),
                            value
                                .as_ref()
                                .and_then(|v| v["name"].as_str())
                                .map(|name| format!("{name} applied and synced to your account."))
                                .unwrap_or_else(|| {
                                    "Built-in Puppet Master terminal theme restored and synced."
                                        .into()
                                }),
                        );
                        self.ui.terminal_picker.warnings.clear();
                        if value.is_none() {
                            self.ui.terminal_picker.imported = None;
                        }
                        self.ui.terminal_picker.selected = None;
                        self.apply_terminal_theme();
                    }
                    if key == "app.theme" {
                        let theme = value
                            .as_ref()
                            .and_then(|v| v.as_str())
                            .map(UiTheme::parse)
                            .unwrap_or_default();
                        self.ui.fields.insert(
                            format!("preference-message:{key}"),
                            if value.is_none() {
                                format!("{} theme restored and synced.", theme.label())
                            } else {
                                format!(
                                    "{} theme applied and synced to your account.",
                                    theme.label()
                                )
                            },
                        );
                    }
                }
                Request::Notifications => {
                    if let Some(minutes) = value
                        .get("pushWebIdleMinutes")
                        .and_then(serde_json::Value::as_u64)
                    {
                        self.data
                            .preferences
                            .insert("push.web_idle_minutes".into(), minutes.to_string());
                        self.ui.fields.remove("notifications:minutes");
                        self.ui.fields.remove("notifications:error");
                        self.ui.fields.insert(
                            "notifications:status".into(),
                            super::settings::idle_threshold_message(minutes),
                        );
                    } else {
                        self.ui.fields.insert(
                            "notifications:status".into(),
                            "Controller returned no idle threshold.".into(),
                        );
                    }
                }
                Request::Password => {
                    self.ui
                        .fields
                        .retain(|key, _| !key.starts_with("password:"));
                    self.ui.fields.insert(
                        "password:status".into(),
                        "Password changed. Your other browsers and devices were signed out.".into(),
                    );
                }
                Request::Page(key) => {
                    if self.ui.latest.get(&key) == Some(&id) {
                        self.ui.fields.remove(&format!("page-error:{key}"));
                        if key == "approvals" {
                            self.update_approval_alerts(&value);
                        }
                        if key == "about" {
                            self.ui.client_update.sync_controller_notes(&value);
                        }
                        let panel = key == "connection-calls"
                            || key == "connections"
                            || key.starts_with("connection:");
                        let approvals = key == "approvals";
                        self.ui.pages.insert(key, (*value).clone());
                        if approvals {
                            self.select_first_approval();
                        }
                        if panel {
                            self.sync_session_panel();
                        }
                    }
                }
                Request::ArgumentsDownload(_) => {}
                Request::Logout => {
                    #[cfg(not(target_arch = "wasm32"))]
                    super::session_store::clear(&self.address, &self.username);
                    self.clear_controller_state();
                }
            },
            Err(error) => {
                let connection = match &request {
                    Request::ConnectionOperation(id, _)
                    | Request::ConnectionProposal(id, _, _)
                    | Request::ConnectionOAuth(id, _, _) => Some(*id),
                    _ => None,
                };
                if matches!(&request, Request::ReviewTree(..)) {
                    return;
                }
                if let Request::ReviewMetadata(review, generation) = &request {
                    if self.ui.review.id == Some(*review)
                        && self.ui.review.generation == *generation
                    {
                        self.ui.review.error = error.to_string();
                    }
                    return;
                }
                if let Request::ReviewStack(review, generation) = &request {
                    self.review_stack_failed(*review, *generation, error.to_string());
                    return;
                }
                if let Request::ReviewStackPreview(review, generation, path) = &request {
                    self.review_stack_preview_result(
                        *review,
                        *generation,
                        path.clone(),
                        Err(error.to_string()),
                    );
                    return;
                }
                if let Request::ReviewPreview(review, generation) = &request {
                    if self.ui.review.id == Some(*review)
                        && self.ui.review.generation == *generation
                    {
                        self.ui.review.preview.busy = false;
                        self.ui.review.preview.error = error.to_string();
                    }
                    return;
                }
                if let Request::ReviewDetail(review, generation)
                | Request::ReviewDiff(review, generation) = &request
                {
                    if self.ui.review.id == Some(*review)
                        && self.ui.review.generation == *generation
                    {
                        self.ui.review.busy = false;
                        self.ui.review.error = error.to_string();
                        self.ui.review.dirty = false;
                    }
                    return;
                }
                if let Some(id) = connection {
                    if let Some(detail) = error.detail {
                        self.ui
                            .pages
                            .insert(format!("connection-refusal:{id}"), detail);
                    }
                }
                let error = error.message;
                if let Request::ConnectionOperation(id, _)
                | Request::ConnectionProposal(id, _, _)
                | Request::ConnectionOAuth(id, _, _) = &request
                {
                    self.ui
                        .fields
                        .insert(format!("connection-action-error:{id}"), error);
                } else if let Request::SchemaImport(generation) = &request {
                    if *generation == self.ui.connection_editor.generation {
                        self.ui.connection_editor.file_busy = false;
                        self.ui.connection_editor.error = error;
                    }
                } else if let Request::ConnectionSave(generation) = &request {
                    if *generation == self.ui.connection_editor.generation {
                        self.ui.connection_editor.busy = false;
                        self.ui.connection_editor.error = error;
                    }
                } else if let Request::Enrollment(version) = &request {
                    if *version == self.ui.enrollment.version {
                        self.ui.enrollment.fail(error);
                    }
                } else if let Request::Worker(id, _) = &request {
                    self.ui.fields.insert(format!("worker-error:{id}"), error);
                } else if let Request::Preference { key, .. } = &request {
                    self.ui
                        .fields
                        .insert(format!("preference-error:{key}"), error);
                } else if let Request::Directory(target, version) = &request {
                    self.directory_result(*target, *version, None);
                } else if let Request::Catalog(id) = &request {
                    self.catalog_http_result(*id, Some(error));
                } else if let Request::RevokeDevice(_) = &request {
                    self.ui
                        .fields
                        .insert(super::devices::ERROR_KEY.into(), error);
                } else if let Request::Setting(key) = &request {
                    self.discard_failed_selection(key);
                    if key == "updates.check_enabled" {
                        self.ui
                            .fields
                            .insert("about:check-error".into(), error.clone());
                    }
                    self.ui
                        .fields
                        .insert(format!("setting-status:{key}"), error);
                } else if let Request::Decision(id, _) = &request {
                    self.ui.approval_decisions.insert(
                        id.clone(),
                        super::approvals::DecisionFeedback::Unconfirmed(error),
                    );
                    self.load_approvals();
                    let path =
                        format!("api/connection-approvals/{}", super::approvals::segment(id));
                    self.api(Request::Page(format!("approval:{id}")), "GET", &path, None);
                } else if let Request::Page(key) = &request {
                    if self.ui.latest.get(key) == Some(&id) {
                        self.ui.fields.insert(format!("page-error:{key}"), error);
                    }
                } else if matches!(request, Request::CheckVersion) {
                    self.ui.fields.insert("about:check-error".into(), error);
                } else if matches!(request, Request::Password) {
                    self.ui.fields.insert("password:error".into(), error);
                } else if matches!(request, Request::Notifications) {
                    self.ui.fields.insert("notifications:error".into(), error);
                } else {
                    self.status = error;
                }
            }
        }
        if self.ui.review.dirty && !self.ui.review.busy && matches!(self.ui.route, Route::Review(_))
        {
            self.ui.review.dirty = false;
            self.refresh_review_metadata();
        }
        if connections && self.ui.connections_dirty {
            self.load_connections();
        }
    }
    pub fn apply_preferences(&mut self) {
        if self.online {
            super::appearance_cache::save(&self.data.preferences);
        }
        let theme = self
            .data
            .string("app.theme")
            .map(|s| UiTheme::parse(&s))
            .unwrap_or_default();
        let appearance = self
            .data
            .string("app.appearance")
            .map(|s| Appearance::parse(&s))
            .unwrap_or_default();
        self.ui.design.theme = theme;
        self.ui.appearance = appearance;
        self.ui.sidebar_style = self
            .data
            .string("app.sidebar_style")
            .map(|s| super::appearance::SidebarStyle::parse(&s))
            .unwrap_or_default();
        self.ui.design.dark = match appearance {
            Appearance::System => self.ui.system_dark,
            Appearance::Dark => true,
            Appearance::Light => false,
        };
        self.theme = self.ui.design.theme();
        let value = super::terminal_theme::current(
            self.data
                .preferences
                .get(super::terminal_theme::USER_TERMINAL_THEME_KEY)
                .map(|s| s.as_str()),
        );
        if value != self.ui.terminal_theme {
            self.ui.terminal_theme = value;
            self.apply_terminal_theme();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            *self.backend.theme.lock().unwrap() =
                Some(super::terminal_theme::native(self.shown_terminal_theme()));
        }
    }
    pub fn apply_terminal_theme(&self) {
        let theme = super::terminal_theme::native(self.shown_terminal_theme());
        let selection = super::terminal_theme::selection(self.shown_terminal_theme());
        #[cfg(not(target_arch = "wasm32"))]
        {
            *self.backend.theme.lock().unwrap() = Some(theme.clone());
        }
        for slot in self.slots.values() {
            *slot.selection.lock().unwrap() = Some(selection);
            if let Some(stream) = slot.stream.lock().unwrap().as_ref() {
                stream.set_theme(theme.clone());
            }
            slot.revision
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    pub(crate) fn preference_busy(&self, key: &str) -> bool {
        self.ui.requests.values().any(
            |request| matches!(request, Request::Preference { key: pending, .. } if pending == key),
        )
    }
    pub(crate) fn preference(&mut self, key: &str, path: &str, value: Option<serde_json::Value>) {
        if self.preference_busy(key) {
            return;
        }
        self.ui.fields.remove(&format!("preference-error:{key}"));
        self.ui.fields.remove(&format!("preference-message:{key}"));
        self.api(
            Request::Preference {
                key: key.into(),
                value: value.clone(),
                revision: self.ui.preference_revision,
            },
            if value.is_some() { "PUT" } else { "DELETE" },
            path,
            value,
        );
    }
    pub fn ui_update(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::Review(edit) => self.review_edit(edit),
            Action::ReviewImage(edit) => self.review_image_edit(edit),
            Action::ReviewViewer(edit) => self.review_viewer_edit(edit),
            Action::ReviewStack(edit) => return self.review_stack_edit(edit),
            Action::ReviewSearch(edit) => return self.review_search_edit(edit),
            Action::ReviewAction(super::review_actions::Edit::Body(id, action)) => {
                let editing = action.is_edit();
                self.review_action_edit(super::review_actions::Edit::Body(id, action));
                if editing {
                    return self.review_draft_debounce();
                }
            }
            Action::ReviewAction(edit @ super::review_actions::Edit::OpenReply(_)) => {
                self.review_action_edit(edit);
                if self
                    .ui
                    .review
                    .id
                    .is_some_and(|review| self.review_reply_open(review))
                {
                    return super::review_comments::focus_reply();
                }
            }
            Action::ReviewAction(edit) => self.review_action_edit(edit),
            Action::FlushReviewDrafts => self.flush_review_drafts(),
            Action::RetryReviewDrafts => self.retry_review_drafts(),
            Action::ReviewComment(
                edit @ (super::review_comments::Edit::Begin
                | super::review_comments::Edit::Preview { .. }),
            ) => {
                let preview = matches!(&edit, super::review_comments::Edit::Preview { .. });
                self.review_comment_edit(edit);
                if self
                    .ui
                    .review
                    .id
                    .is_some_and(|review| self.review_composer_open(review))
                {
                    if preview {
                        return super::review_document_view::focus_composer();
                    }
                    return super::review_comments::focus_composer();
                }
            }
            Action::ReviewComment(
                edit @ (super::review_comments::Edit::BeginAt { .. }
                | super::review_comments::Edit::PreviewAt { .. }),
            ) => {
                self.review_comment_edit(edit);
                if self
                    .ui
                    .review
                    .id
                    .is_some_and(|review| self.review_composer_open(review))
                {
                    return super::review_stack::focus_composer();
                }
            }
            Action::ReviewComment(super::review_comments::Edit::Body(action)) => {
                let editing = action.is_edit();
                self.review_comment_edit(super::review_comments::Edit::Body(action));
                if editing {
                    return self.review_draft_debounce();
                }
            }
            Action::ReviewComment(edit) => self.review_comment_edit(edit),
            Action::ConnectionOAuth(id, operation) => self.connection_oauth(id, operation),
            Action::ConnectionProposal(id, proposal, accept) => {
                self.decide_connection_proposal(id, proposal, accept)
            }
            Action::ConnectionArguments(id, action) => {
                self.ui
                    .connection_arguments
                    .entry(id)
                    .or_insert_with(|| iced::widget::text_editor::Content::with_text("{}"))
                    .perform(action);
            }
            Action::ConnectionOperation(id, operation) => self.connection_operation(id, operation),
            Action::ConnectionEditor(super::connection_editor::Edit::ImportSchema) => {
                return self.import_connection_schema()
            }
            Action::ConnectionEditor(edit) => self.connection_editor_edit(edit),
            Action::OpenConnectionCall(id) => self.open_connection_call(id),
            Action::RefreshConnectionCall(id) => self.load_connection_call(&id),
            Action::Connection(edit) => self.connection_edit(edit),
            Action::Enrollment(super::worker_enrollment::Edit::Copy(key, command)) => {
                self.ui.enrollment.copied = Some((key, super::state::now()));
                return iced::clipboard::write(command);
            }
            Action::Enrollment(edit) => self.enrollment_edit(edit),
            Action::Worker(id, operation) => self.worker_operation(id, operation),
            Action::TerminalTheme(super::terminal_picker::Edit::Import) => {
                return self.terminal_theme_file(false)
            }
            Action::TerminalTheme(super::terminal_picker::Edit::Export) => {
                return self.terminal_theme_file(true)
            }
            Action::TerminalTheme(edit) => self.terminal_picker_edit(edit),
            Action::RevokeDevice(id) => self.revoke_device(id),
            Action::DismissDeviceError => {
                self.ui.fields.remove(super::devices::ERROR_KEY);
            }
            Action::Directory(edit) => return self.directory_edit(edit),
            Action::Catalog(super::catalog::Edit::UploadIcon) => {
                return self.upload_bucket_icon();
            }
            Action::Catalog(edit) => {
                if matches!(
                    edit,
                    super::catalog::Edit::Open(_)
                        | super::catalog::Edit::Close
                        | super::catalog::Edit::Mode(_)
                ) {
                    self.ui.directories.clear();
                }
                self.catalog_edit(edit);
            }
            Action::Instruction(edit) => self.instruction_edit(edit),
            Action::Copy(value) => return iced::clipboard::write(value),
            Action::WriteSetting(key, reset) => self.write_setting(key, reset),
            Action::SelectSetting(key, value) => self.select_setting(key, value),
            Action::StepSetting(key, increase) => self.step_setting(key, increase),
            Action::CancelSetting(key) => self.cancel_setting(key),
            Action::SettingChoices(key) => self.load_setting_choices(key),
            Action::RefreshApprovals => self.load_approvals(),
            Action::Approval(id) => {
                self.dismiss_approval_alert(&id);
                if self.ui.route != Route::Approvals {
                    self.load_approvals();
                    self.ui.route = Route::Approvals;
                    self.activate_visible();
                }
                self.open_approval(id);
            }
            Action::DismissApprovalAlert(id) => self.dismiss_approval_alert(&id),
            Action::DecideApproval(id, approve) => self.decide_approval(id, approve),
            Action::ApprovalSession(id) => {
                self.select(id);
                if !self.sessions.contains_key(&id) {
                    self.request_session_lookup(id, true);
                }
            }
            Action::DownloadArguments(id) => self.download_arguments(id),
            Action::ArgumentsSaved(epoch, id, result) => {
                if epoch
                    == self
                        .backend
                        .epoch
                        .load(std::sync::atomic::Ordering::Relaxed)
                {
                    self.ui
                        .fields
                        .remove(&format!("argument-download-busy:{id}"));
                    if let Err(error) = result {
                        self.ui
                            .fields
                            .insert(format!("argument-download-error:{id}"), error);
                    }
                }
            }
            #[cfg(target_arch = "wasm32")]
            Action::EnableSystemNotifications => {
                return Task::perform(super::web_notifications::request_permission(), |_| {
                    Message::Ui(Action::SystemNotificationPermissionChecked)
                })
            }
            #[cfg(target_arch = "wasm32")]
            Action::SystemNotificationPermissionChecked => {}
            #[cfg(any(target_arch = "wasm32", target_os = "macos", target_os = "linux"))]
            Action::ToggleAlertSound => {
                let enabled = !super::alert_sound::sound_enabled();
                super::alert_sound::set_sound(enabled);
                self.revision += 1;
            }
            Action::NotificationStep(up) => {
                let stored = self
                    .data
                    .preferences
                    .get("push.web_idle_minutes")
                    .and_then(|stored| stored.parse::<u16>().ok())
                    .unwrap_or(super::settings::DEFAULT_IDLE_MINUTES);
                let current = super::forms::value(self, "notifications:minutes", "")
                    .trim()
                    .parse::<u16>()
                    .ok()
                    .filter(|minutes| *minutes <= super::settings::MAX_IDLE_MINUTES)
                    .unwrap_or(stored);
                let next = if up {
                    current
                        .saturating_add(1)
                        .min(super::settings::MAX_IDLE_MINUTES)
                } else {
                    current.saturating_sub(1)
                };
                self.ui
                    .fields
                    .insert("notifications:minutes".into(), next.to_string());
                return self.ui_update(Action::Notifications);
            }
            Action::Notifications => {
                if self
                    .ui
                    .requests
                    .values()
                    .any(|r| matches!(r, Request::Notifications))
                {
                    return Task::none();
                }
                let value = super::forms::value(
                    self,
                    "notifications:minutes",
                    self.data
                        .preferences
                        .get("push.web_idle_minutes")
                        .map(String::as_str)
                        .unwrap_or("3"),
                );
                let stored = self
                    .data
                    .preferences
                    .get("push.web_idle_minutes")
                    .and_then(|stored| stored.parse::<u16>().ok());
                match value
                    .trim()
                    .parse::<u16>()
                    .ok()
                    .filter(|v| *v <= super::settings::MAX_IDLE_MINUTES)
                {
                    Some(minutes) if Some(minutes) == stored => {
                        self.ui.fields.remove("notifications:minutes");
                    }
                    Some(minutes) => self.api(
                        Request::Notifications,
                        "PUT",
                        "api/user/settings/push-web-idle-minutes",
                        Some(serde_json::json!(minutes)),
                    ),
                    None => {}
                }
            }
            Action::Password => {
                if self
                    .ui
                    .requests
                    .values()
                    .any(|r| matches!(r, Request::Password))
                {
                    return Task::none();
                }
                let current = super::forms::value(self, "password:current", "").to_owned();
                let next = super::forms::value(self, "password:new", "").to_owned();
                let confirm = super::forms::value(self, "password:confirm", "");
                if let Some(error) = super::settings::password_problem(&current, &next, confirm) {
                    self.ui.fields.remove("password:status");
                    self.ui.fields.insert("password:error".into(), error.into());
                } else {
                    self.ui.fields.remove("password:status");
                    self.ui.fields.remove("password:error");
                    self.api(
                        Request::Password,
                        "POST",
                        "api/user/password",
                        Some(serde_json::json!({"currentPassword": current, "newPassword": next})),
                    );
                }
            }
            Action::SpawnField(field, value) => self.spawn_field(field, value),
            Action::SpawnPrompt(action) => self.ui.spawn.prompt.perform(action),
            Action::SpawnAdvanced => {
                self.ui.spawn.advanced = !self.ui.spawn.advanced;
                self.ui.spawn.chip_menu = None;
            }
            Action::SpawnChip(chip) => {
                self.ui.spawn.chip_menu = (self.ui.spawn.chip_menu != Some(chip)).then_some(chip);
            }
            Action::DismissSpawnChip => self.ui.spawn.chip_menu = None,
            Action::SpawnItemsApi(enabled) => self.ui.spawn.restrict_items_api = !enabled,
            Action::SpawnSubmit => self.submit_spawn(),
            Action::SpawnInstall => self.install_spawn_agent(),
            Action::SpawnCancelInstall => self.cancel_spawn_preflight(),
            Action::Field(key, value) => {
                if key == "workers:query" || key == "workers:size" {
                    self.ui.fields.remove("workers:page");
                }
                if (key.starts_with("connection-tools:") || key.starts_with("connection-calls:"))
                    && (key.ends_with(":query")
                        || key.ends_with(":filter")
                        || key.ends_with(":size"))
                {
                    if let Some((prefix, _)) = key.rsplit_once(':') {
                        self.ui.fields.remove(&format!("{prefix}:page"));
                    }
                }
                let enrollment = key.starts_with("enroll:");
                self.ui.fields.insert(key, value);
                if enrollment {
                    super::worker_enrollment::normalize_fields(self);
                }
            }
            Action::Expand(key) => {
                if !self.ui.expanded.remove(&key) {
                    self.ui.expanded.insert(key);
                }
            }
            Action::Model(edit) => self.edit_model(edit),
            Action::HoverCard(card, true) => {
                self.ui.hover_card = Some(card);
                self.ui.hover_card_generation += 1;
            }
            Action::HoverCard(card, false) => {
                if self.ui.hover_card == Some(card) {
                    self.ui.hover_card_generation += 1;
                    let generation = self.ui.hover_card_generation;
                    return Task::perform(super::state::hover_close_delay(), move |()| {
                        Message::Ui(Action::HoverCardExpire(generation))
                    });
                }
            }
            Action::HoverCardExpire(generation) => {
                if generation == self.ui.hover_card_generation {
                    self.ui.hover_card = None;
                }
            }
            Action::Scrolled(area, offset) => return self.note_scroll(area, offset),
            Action::ScrollSettle(area) => {
                if let Some(wait) = self.ui.scroll_fade.settle(area, super::state::now()) {
                    return super::scroll_fade::settle_after(area, wait);
                }
            }
            Action::Tick => {
                self.ui.now = super::state::now();
                self.ui.scroll_fade.sweep(self.ui.now);
                self.ui.file_drop.tick(self.ui.now);
                self.poll_spawn_install();
                self.flush_layout_edits(self.ui.now);
                self.flush_review_scroll();
                self.retry_review_scroll_restore();
                self.review_tree_tick();
                self.pump_warm_previews();
            }
            Action::SystemTheme(dark) => {
                if dark != self.ui.system_dark {
                    super::appearance_cache::save_system_dark(dark);
                }
                self.ui.system_dark = dark;
                self.apply_preferences();
            }
            Action::Theme(theme) => {
                if theme != self.ui.design.theme {
                    self.preference(
                        "app.theme",
                        "api/user/settings/ui-theme",
                        (theme != UiTheme::Midnight).then(|| serde_json::json!(theme.name())),
                    );
                }
            }
            Action::SidebarStyle(style) => {
                if style != self.ui.sidebar_style {
                    self.preference(
                        "app.sidebar_style",
                        "api/user/settings/sidebar-style",
                        Some(serde_json::json!(style.name())),
                    );
                }
            }
            Action::Appearance(appearance) => {
                if appearance != self.ui.appearance {
                    self.preference(
                        "app.appearance",
                        "api/user/settings/appearance",
                        (appearance != Appearance::System)
                            .then(|| serde_json::json!(appearance.name())),
                    );
                }
            }
            Action::CycleAppearance => {
                return self.ui_update(Action::Appearance(self.ui.appearance.next()))
            }
            Action::Settings(section) => {
                if section == "connections" {
                    self.load_connections();
                }
                if section == "mobile" {
                    self.load_devices();
                }
                if section == "instructions" {
                    self.prepare_instructions();
                }
                if section == "about" {
                    self.ui.pages.remove("about");
                    self.ui.fields.remove("page-error:about");
                    self.api(Request::Page("about".into()), "GET", "api/version", None);
                }
                if section == "workers" {
                    self.api(Request::Build, "GET", "api/version", None);
                }
                if section == "daemon" {
                    self.api(Request::Page("daemon".into()), "GET", "api/settings", None);
                }
                self.ui.terminal_picker.selected = None;
                self.ui.route = Route::Settings(section);
                self.apply_terminal_theme();
                self.ui.overlay = None;
                self.activate_visible();
            }
            Action::Logout => self.request_departure(super::departure::Destination::Logout),
            Action::Sessions => {
                if matches!(self.ui.route, Route::Review(_)) {
                    self.leave_review();
                    return Task::none();
                }
                self.ui.terminal_focus_pending = true;
                self.ui.route = Route::Sessions;
                self.ui.terminal_picker.selected = None;
                self.apply_terminal_theme();
                self.ui.overlay = None;
                self.activate_visible();
            }
            Action::Approvals => {
                self.load_approvals();
                self.ui.route = Route::Approvals;
                self.ui.overlay = None;
                self.activate_visible();
                self.select_first_approval();
            }
            Action::SpawnDialog(bucket) => {
                if self.ui.spawn.pending.is_none() {
                    self.ui.directories.clear();
                    self.prepare_spawn_dialog(bucket);
                }
                self.ui.overlay = Some(Overlay::Spawn(self.ui.spawn.bucket));
                return iced::widget::operation::focus(super::spawn::PROMPT_ID);
            }
            Action::Overlay(overlay) => {
                if let Overlay::Spawn(bucket) = overlay {
                    if self.ui.spawn.pending.is_some() {
                        self.ui.overlay = Some(Overlay::Spawn(self.ui.spawn.bucket));
                        return Task::none();
                    }
                    self.ui.directories.clear();
                    self.prepare_spawn(bucket);
                    // A click hides the ring on the Role chip this card focuses.
                    super::controls::keyboard_focus();
                }
                self.ui.overlay = Some(overlay);
            }
            Action::DismissSecurityNotice(index) => {
                if index < self.ui.security_notices.len() {
                    self.ui.security_notices.remove(index);
                }
            }
            Action::DismissAllAlerts => self.ui.alerts.clear(),
            Action::DismissStatus => self.status.clear(),
            Action::DismissSessionSetup(key) => {
                self.ui.expanded.insert(key);
            }
            Action::DismissSessionPanel(session) => {
                for key in super::session_panel::dismiss_keys(self, session) {
                    self.ui.expanded.insert(key);
                }
            }
            Action::AlertHover(hovered) => self.ui.alerts_hovered = hovered,
            Action::DismissAlert(session, kind)
            | Action::OpenAlert(session, kind)
            | Action::OpenAlertLink(session, kind, _) => {
                self.ui.alerts.retain(|card| {
                    card.session()
                        .is_none_or(|alert| alert.session_id != session || alert.kind != kind)
                });
                match action {
                    Action::OpenAlert(..) => self.select(session),
                    Action::OpenAlertLink(_, _, url) => self.open_link(&url),
                    _ => {}
                }
            }
            Action::CloseOverlay => {
                if matches!(self.ui.overlay, Some(Overlay::WorkerEnroll))
                    && self.ui.enrollment.result.is_some()
                {
                    self.ui.enrollment.refused = true;
                    return iced::Task::none();
                }
                self.dismiss_terminal_menu();
                if matches!(self.ui.overlay, Some(Overlay::Spawn(_))) {
                    self.cancel_spawn_preflight();
                }
                if matches!(self.ui.overlay, Some(Overlay::ConnectionEditor)) {
                    self.ui.next_request += 1;
                    self.ui.connection_editor = super::connection_editor::Draft {
                        generation: self.ui.next_request,
                        ..Default::default()
                    };
                    self.ui
                        .fields
                        .retain(|key, _| !key.starts_with("connection-edit:"));
                }
                if matches!(self.ui.overlay, Some(Overlay::WorkerEnroll)) {
                    self.ui.next_request += 1;
                    self.ui.enrollment = Default::default();
                    self.ui.enrollment.version = self.ui.next_request;
                    self.ui.fields.retain(|key, _| !key.starts_with("enroll:"));
                }
                self.ui.overlay = None;
            }
            Action::ToggleFocus => {
                self.ui.terminal_focus_pending = true;
                self.ui.focus = !self.ui.focus;
                self.activate_visible();
            }
            Action::ToggleSidebar => {
                self.ui.collapsed = !self.ui.collapsed;
                if self.ui.collapsed && self.ui.search_open {
                    self.close_session_search();
                    self.refresh_rows();
                }
                super::sidebar_width::save_collapsed(self.ui.collapsed);
            }
            Action::ToggleBucketGroup(id) => {
                if !self.ui.collapsed_buckets.remove(&id) {
                    self.ui.collapsed_buckets.insert(id);
                }
                super::sidebar_width::save_buckets(&self.ui.collapsed_buckets);
                self.revision += 1;
            }
            Action::ToggleSupervisor(id) => {
                if !self.ui.collapsed_supervisors.remove(&id) {
                    self.ui.collapsed_supervisors.insert(id);
                }
                super::sidebar_width::save_supervisors(&self.ui.collapsed_supervisors);
                self.revision += 1;
            }
            Action::OfflineWorkers(open) => self.ui.offline_workers_open = Some(open),
            Action::ToggleOlder => self.ui.older_open = !self.ui.older_open,
            Action::ToggleSearch => {
                if !self.ui.search_open {
                    self.ui.search_open = true;
                    self.ui.show_all_search_results = false;
                    self.ui.control_focus = true;
                    self.ui.terminal_focus_pending = false;
                    return iced::widget::operation::focus("session-search");
                }
                return self.ui_update(Action::ClearSessionSearch);
            }
            Action::ClearSessionSearch => {
                self.close_session_search();
                self.refresh_rows();
            }
            Action::Search(value) => {
                self.ui.search = value;
                self.ui.show_all_search_results = false;
                self.ui.search_index = 0;
                self.reset_session_search();
                self.refresh_rows();
                if !self.ui.search.trim().is_empty() {
                    self.ui.next_request += 1;
                    let id = self.ui.next_request;
                    self.ui.session_search.debounce = Some(id);
                    return Task::perform(super::session_search::debounce(), move |()| {
                        Message::Ui(Action::RunSessionSearch(id))
                    });
                }
                self.request_session_page(false);
            }
            Action::OpenSearchResult => {
                if let Some(choice) = self.search_choice(self.ui.search_index) {
                    return self.ui_update(Action::PickSearchChoice(choice));
                }
            }
            Action::HighlightSearchChoice(choice) => {
                if self.search_preview() {
                    if let Some(index) = self
                        .search_choices()
                        .iter()
                        .position(|item| *item == choice)
                    {
                        self.ui.search_index = index;
                    }
                }
            }
            Action::PickSearchChoice(choice) => {
                use super::session_search::Choice;
                match choice {
                    Choice::AllBuckets => return self.ui_update(Action::All),
                    Choice::NeedsYou => {
                        self.close_session_search();
                        self.ui.all = true;
                        self.ui.needs_scope = true;
                        self.remember_session();
                        self.refresh_rows();
                    }
                    Choice::Bucket(id) => return self.update_inner(Message::Bucket(id)),
                    Choice::Session(id) => self.open_search_result(id),
                    Choice::AllResults => return self.ui_update(Action::ShowAllSearchResults),
                }
            }
            Action::ShowAllSearchResults => {
                self.ui.show_all_search_results = true;
                self.ui.search_index = 0;
                if !self.ui.collapsed {
                    self.ui.search_open = false;
                    self.ui.terminal_focus_pending = true;
                }
            }
            Action::RunSessionSearch(id) if self.ui.session_search.debounce == Some(id) => {
                self.ui.session_search.debounce = None;
                self.request_session_page(false);
            }
            Action::RunSessionSearch(_) => {}
            Action::MoreSessionPage => self.request_session_page(true),
            Action::All => {
                if self.ui.search_open || self.ui.show_all_search_results {
                    self.close_session_search();
                }
                self.ui.needs_scope = false;
                self.active_session_lookup = None;
                self.ui.all = true;
                self.remember_session();
                self.refresh_rows();
            }
            Action::State(state) => {
                self.ui.state = if self.ui.state == state { None } else { state };
                self.refresh_rows();
            }
            Action::AgentTab => {
                if let Some(session) = self.session {
                    if let Some(pending) = self.ui.pending_shell.as_mut() {
                        if pending.session == session {
                            pending.select_on_arrival = false;
                        }
                    }
                    if self.session_memory.terminal_tabs.remove(&session).is_some() {
                        self.save_session_memory();
                    }
                    self.ui.route = Route::Sessions;
                    self.ui.terminal_focus_pending = true;
                    self.activate_visible();
                }
            }
            Action::Tab(id) => {
                if let (Some(terminal), Some(pending)) =
                    (self.terminals.get(&id), self.ui.pending_shell.as_mut())
                {
                    if pending.session == terminal.session_id {
                        pending.select_on_arrival = false;
                    }
                }
                self.ui.route = Route::Sessions;
                self.ui.terminal_focus_pending = true;
                self.select_terminal(id);
            }
            Action::PaneCollapse {
                session,
                pane,
                collapsed,
            } => {
                self.mutate_pane(session, pane, if collapsed { "collapse" } else { "expand" });
            }
            Action::PaneInput {
                session,
                pane,
                enabled,
            } => {
                self.mutate_pane(
                    session,
                    pane,
                    if enabled { "input-on" } else { "input-off" },
                );
            }
            #[cfg(any(target_arch = "wasm32", target_os = "macos", target_os = "linux"))]
            Action::ReloadPage(path) => {
                *self.page_reloads.entry(path).or_default() += 1;
            }
            Action::CloseWebPane(session, pane) => self.mutate_pane(session, pane, "stop"),
            Action::ConfirmStopPane => {
                if let Some(Overlay::StopPane { session, id, .. }) = self.ui.overlay.take() {
                    self.mutate_pane(session, id, "stop");
                }
            }
            Action::RestorePane(id) => {
                if let Some(session) = self.session {
                    self.mutate_pane(session, id, "restore");
                }
            }
            Action::SessionRole(id, role) => {
                if matches!(self.ui.overlay, Some(Overlay::SessionMenu(_))) {
                    self.ui.overlay = None;
                }
                if self.online && self.sessions.contains_key(&id) {
                    self.form_command(
                        &format!("session-apis:{id}"),
                        session_role_command(id, role),
                    );
                }
            }
            Action::SessionItemsApi(id, enabled) => {
                if matches!(self.ui.overlay, Some(Overlay::SessionMenu(_))) {
                    self.ui.overlay = None;
                }
                if self.online
                    && self.sessions.get(&id).is_some_and(|session| {
                        session.role == pm_protocol::domain::SessionRole::Worker
                    })
                {
                    self.form_command(
                        &format!("session-apis:{id}"),
                        ClientMsg::UpdateSessionApis {
                            session_id: id,
                            items_api: Some(enabled),
                            supervisor_api: None,
                            role: None,
                        },
                    );
                }
            }
            Action::ResumeSession(session_id) => {
                if self.resume_unavailable(session_id).is_none() {
                    self.ui.pending_resume = Some(
                        self.backend
                            .command(ClientMsg::ResumeSession { session_id }),
                    );
                    self.ui.overlay = None;
                }
            }
            Action::NewShell => self.start_shell(),
            Action::SplitShellBeside(pane, position) => {
                self.dismiss_terminal_menu();
                if self.shell_unavailable().is_none() {
                    self.split_shell(position, Some(crate::pane_layout::ShellTarget::Pane(pane)));
                }
            }
            Action::SplitShellAt(terminal, position) => {
                self.dismiss_terminal_menu();
                if self.shell_unavailable().is_none() {
                    self.split_shell(
                        position,
                        Some(crate::pane_layout::ShellTarget::Terminal(terminal)),
                    );
                }
            }
            Action::Command(command) => {
                self.backend.command(*command);
                self.ui.overlay = None;
            }
            Action::Confirm => {
                if let Some(Overlay::Confirm { action, .. }) = self.ui.overlay.take() {
                    self.backend.command(*action);
                }
            }
            Action::TerminalLink(terminal, href) => {
                let source = self
                    .terminals
                    .get(&terminal)
                    .map(|terminal| terminal.session_id);
                self.activate_reference(source, &href);
            }
            Action::SessionReference(session, href) => {
                self.activate_reference(Some(session), &href)
            }
            Action::Open(url) => self.open_external(&url),
            Action::OpenShareBeside(id, position) => {
                self.ui.overlay = None;
                self.open_share_pane(id, position);
            }
            Action::OpenShare(id) => {
                if matches!(self.ui.overlay, Some(Overlay::ShareMenu(..))) {
                    self.ui.overlay = None;
                }
                if self.ui.route == Route::Sessions && self.ui.overlay.is_none() {
                    self.ui.terminal_focus_pending = true;
                }
                if let Some(share) = self
                    .data
                    .forwards
                    .get(&id)
                    .filter(|share| !share.url.is_empty())
                {
                    let destination = share.url.clone();
                    #[cfg(target_arch = "wasm32")]
                    return Task::perform(
                        super::share::open((id.to_string(), destination)),
                        |result| Message::Ui(Action::ShareOpenResult(result)),
                    );
                    #[cfg(not(target_arch = "wasm32"))]
                    self.api(
                        Request::ShareToken(id, destination),
                        "POST",
                        &format!("api/forwards/{id}/token"),
                        None,
                    );
                }
            }
            #[cfg(target_arch = "wasm32")]
            Action::ShareOpenResult(Err(error)) => {
                self.status = format!("Could not open share: {error}")
            }
            #[cfg(target_arch = "wasm32")]
            Action::ShareOpenResult(Ok(())) => {}
            Action::CheckAllUpdates => {
                self.ui.fields.remove("about:check-error");
                self.api(Request::CheckVersion, "POST", "api/version/check", None);
                return self.check_client_update();
            }
            Action::RefreshVersion => {
                self.api(Request::Build, "GET", "api/version", None);
                self.api(Request::Page("about".into()), "GET", "api/version", None);
            }
            Action::SetControllerAutoCheck(enabled) => {
                const REENABLE_VERSION_REFRESH_MS: u64 = 800;
                if self.ui.requests.values().any(|request| {
                    matches!(request, Request::Setting(key) if key == "updates.check_enabled")
                }) {
                    return Task::none();
                }
                self.ui.fields.remove("about:check-error");
                self.api(
                    Request::Setting("updates.check_enabled".into()),
                    "PUT",
                    "api/settings/updates.check_enabled",
                    Some(serde_json::json!({
                        "value": if enabled { "true" } else { "false" }
                    })),
                );
                if enabled {
                    return Task::perform(crate::wait_ms(REENABLE_VERSION_REFRESH_MS), |()| {
                        Message::Ui(Action::RefreshVersion)
                    });
                }
            }
            Action::CheckClientUpdate => return self.check_client_update(),
            Action::SetClientAutoCheck(enabled) => {
                self.ui.client_update.set_auto_check(enabled);
                if enabled {
                    return self.check_client_update();
                }
            }
            Action::SetClientUpdateChannel(channel) => {
                self.ui.client_update.set_channel(&channel);
                if self.ui.client_update.auto_check {
                    return self.check_client_update();
                }
            }
            Action::StartClientUpdate => return self.start_client_update(),
            Action::CancelClientUpdate => self.ui.client_update.cancel(),
            Action::RelaunchClient => return self.relaunch_client(),
            Action::OpenClientDmg => {
                let base = crate::client_update::release_base_url();
                if let Some(url) = self
                    .ui
                    .client_update
                    .update_available()
                    .and_then(|rel| rel.dmg_url(&base))
                {
                    self.open_external(&url);
                }
            }
        }
        Task::none()
    }

    pub fn check_client_update(&mut self) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        {
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.ui.client_update.check_generation += 1;
            let generation = self.ui.client_update.check_generation;
            let channel = self.ui.client_update.channel.clone();
            self.ui.client_update.checking = true;
            self.ui.client_update.last_check_error = None;
            Task::perform(
                crate::client_update::fetch_client_release(channel),
                move |result| {
                    Message::ClientUpdate(crate::client_update::Event::CheckFinished {
                        generation,
                        checked_at_unix_ms: super::state::now(),
                        result,
                    })
                },
            )
        }
    }

    fn start_client_update(&mut self) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        {
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.ui.client_update.phase.is_busy() {
                return Task::none();
            }
            let Some(release) = self.ui.client_update.update_available().cloned() else {
                return Task::none();
            };
            let crate::client_update::Installability::WritableAppBundle { app_path } =
                self.ui.client_update.installability.clone()
            else {
                return Task::none();
            };
            self.ui.client_update.install_generation += 1;
            let generation = self.ui.client_update.install_generation;
            let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
            self.ui.client_update.cancel_install = Some(cancel_tx);
            let total = release
                .artifact_for_this_host()
                .and_then(|artifact| artifact.size_bytes);
            self.ui.client_update.phase = crate::client_update::InstallPhase::Downloading {
                downloaded: 0,
                total,
            };
            crate::client_update::start_download_and_install(
                generation, release, app_path, cancel_rx,
            )
            .map(Message::ClientUpdate)
        }
    }

    fn relaunch_client(&mut self) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        {
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let crate::client_update::InstallPhase::ReadyToRelaunch {
                app_path,
                backup_path,
                ..
            } = self.ui.client_update.phase.clone()
            else {
                return Task::none();
            };
            match crate::client_update::spawn_relaunch_helper(&app_path, backup_path.as_deref()) {
                Ok(()) => iced::exit(),
                Err(error) => {
                    self.ui.client_update.phase = crate::client_update::InstallPhase::Failed(error);
                    Task::none()
                }
            }
        }
    }
    pub fn select_terminal(&mut self, id: u64) {
        let Some(terminal) = self.terminals.get(&id) else {
            return;
        };
        let session = terminal.session_id;
        self.ui.terminal_focus_pending |=
            self.session == Some(session) && self.ui.route == Route::Sessions;
        let (panes, focused) = self.initial_panes(terminal);
        if self.session_memory.terminal_tabs.insert(session, id) != Some(id) {
            self.save_session_memory();
        }
        self.workspaces.insert(
            session,
            Workspace {
                panes,
                focused,
                hidden: Default::default(),
            },
        );
        self.reconcile();
    }
    fn activate_reference(&mut self, source: Option<u64>, href: &str) {
        if let Some(value) = href.strip_prefix("pm:session/") {
            let target = value
                .parse::<u64>()
                .ok()
                .filter(|_| value.bytes().all(|byte| byte.is_ascii_digit()));
            let bucket = |id| {
                self.sessions
                    .get(&id)
                    .and_then(|session| self.projects.get(&session.project_id))
                    .map(|project| project.bucket_id)
            };
            match (source.and_then(bucket), target.and_then(bucket), target) {
                (Some(source), Some(target_bucket), Some(target)) if source == target_bucket => {
                    self.select(target)
                }
                (Some(_), Some(_), _) => {
                    self.status = "Session is outside this source’s bucket.".into()
                }
                _ => self.status = "Session link is missing or inaccessible.".into(),
            }
        } else if href == "pm:spawn" || href.starts_with("pm:spawn?") {
            self.prefill_spawn_reference(source, href);
        } else if href.starts_with("pm:") {
            self.status = "This Puppet Master link is unavailable in the native client.".into();
        } else if valid_link_escapes(href) {
            self.open_link(href);
        }
    }

    fn open_link(&mut self, href: &str) {
        match self.review_link(href) {
            Some((review, target)) => {
                self.review_edit(super::reviews::Edit::OpenAt(review, target))
            }
            None => self.open_external(href),
        }
    }

    fn open_external(&mut self, url: &str) {
        open(url);
        if self.ui.route == Route::Sessions && self.ui.overlay.is_none() {
            self.ui.terminal_focus_pending = true;
        }
    }

    /// The review a link names when it is this controller's review page, or a
    /// review the client already knows, which covers a daemon that prints a
    /// public address other than the one the client connects to.
    fn review_link(&self, href: &str) -> Option<(u64, super::reviews::Target)> {
        if cfg!(target_arch = "wasm32") {
            return None;
        }
        let url = url::Url::parse(href).ok()?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        let (review, target) = crate::standalone_web_review(&format!("#{}", url.fragment()?))?;
        let controller = self
            .controller_page_url("")
            .and_then(|page| url::Url::parse(&page).ok());
        let ours = controller.is_some_and(|page| page.origin() == url.origin());
        (ours || self.data.reviews.contains_key(&review)).then_some((review, target))
    }

    fn prefill_spawn_reference(&mut self, source: Option<u64>, href: &str) {
        let source_project = source
            .and_then(|id| self.sessions.get(&id))
            .and_then(|session| self.projects.get(&session.project_id));
        let Some(bucket) = source_project.map(|project| project.bucket_id) else {
            self.status = "Spawn link source is missing or inaccessible.".into();
            return;
        };
        let query = href.split_once('?').map_or("", |(_, query)| query);
        let params = url::form_urlencoded::parse(query.as_bytes()).collect::<Vec<_>>();
        let param = |key: &str| {
            params
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_ref())
        };
        let project = param("project")
            .filter(|value| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|value| value.parse::<u64>().ok());
        if project.is_some_and(|id| {
            !self
                .projects
                .get(&id)
                .is_some_and(|project| project.bucket_id == bucket)
        }) {
            self.status =
                "Spawn link project is outside this source’s bucket or inaccessible.".into();
            return;
        }
        if self.ui.spawn.pending.is_some() {
            self.ui.overlay = Some(Overlay::Spawn(self.ui.spawn.bucket));
            return;
        }
        self.ui.directories.clear();
        self.prepare_spawn_dialog(bucket);
        if let Some(project) = project {
            self.spawn_field(super::spawn::Field::Project, project.to_string());
        }
        if let Some(prompt) = param("prompt") {
            self.ui.spawn.prompt = iced::widget::text_editor::Content::with_text(prompt);
        }
        self.ui.overlay = Some(Overlay::Spawn(bucket));
    }

    pub fn session_action_unavailable(&self, session_id: u64) -> Option<String> {
        if !self.online {
            return Some("Controller is offline".into());
        }
        let Some(session) = self.sessions.get(&session_id) else {
            return Some("Session is unavailable".into());
        };
        super::session_status::worker_unavailable(&self.data.workers, session.worker_id)
    }

    pub fn resume_unavailable(&self, session_id: u64) -> Option<String> {
        self.session_action_unavailable(session_id)
            .or_else(|| self.ui.pending_resume.map(|_| "Recovering session…".into()))
    }

    pub fn shell_unavailable(&self) -> Option<String> {
        let Some(session_id) = self.session else {
            return Some("Session is unavailable".into());
        };
        self.session_action_unavailable(session_id)
    }

    pub fn new_shell_unavailable(&self) -> Option<String> {
        if self.ui.pending_shell.is_some() {
            return Some("Creating shell…".into());
        }
        self.shell_unavailable()
    }

    pub fn start_shell(&mut self) {
        if self.new_shell_unavailable().is_some() {
            return;
        }
        if let Some(session) = self.session {
            let seq = self.backend.command(ClientMsg::CreateShell {
                session_id: session,
                title: String::new(),
            });
            self.ui.pending_shell = Some(super::state::PendingShell {
                seq,
                session,
                select_on_arrival: true,
                terminal: None,
            });
        }
    }
    fn split_shell(
        &mut self,
        position: crate::pane_tree::Position,
        target: Option<crate::pane_layout::ShellTarget>,
    ) -> bool {
        let Some(session) = self.session else {
            return false;
        };
        let Some(root) = self.layout_root(session) else {
            return false;
        };
        if self.ui.pending_pane_focus.contains_key(&session) {
            return true;
        }
        let focused = self
            .workspaces
            .get(&session)
            .and_then(|work| work.panes.get(work.focused))
            .and_then(crate::PaneView::terminal);
        let target = target.unwrap_or(crate::pane_layout::ShellTarget::Terminal(
            focused.unwrap_or(root.id),
        ));
        let saved = self
            .data
            .layouts
            .get(&session)
            .map(|layout| layout.json.as_str());
        let id = crate::pane_layout::next_shell_id(saved);
        let Some(body) = crate::pane_layout::open_shell(
            saved,
            &target,
            root.id,
            &id,
            position,
            crate::shell_tab(root),
        ) else {
            return false;
        };
        self.layout_edits.remove(&session);
        self.ui.pending_pane_focus.insert(session, id);
        self.api(
            Request::OpenShellPane(session),
            "POST",
            &format!("api/sessions/{session}/panes"),
            Some(body),
        );
        true
    }

    fn open_share_pane(&mut self, forward: u64, position: crate::pane_tree::Position) {
        let Some(session) = self
            .data
            .forwards
            .get(&forward)
            .map(|share| share.session_id)
        else {
            return;
        };
        let saved = self
            .data
            .layouts
            .get(&session)
            .map(|layout| layout.json.as_str());
        let id = crate::pane_layout::next_share_id(saved);
        let Some(mut body) = crate::pane_layout::open_beside_all(saved, &id, position) else {
            return;
        };
        body["forward"] = forward.into();
        self.layout_edits.remove(&session);
        self.api(
            Request::OpenSharePane(session),
            "POST",
            &format!("api/sessions/{session}/share-panes"),
            Some(body),
        );
    }

    pub fn created_terminal(&mut self, seq: u64, id: u64) {
        if let Some(pending) = self
            .ui
            .pending_shell
            .as_mut()
            .filter(|pending| pending.seq == seq)
        {
            pending.terminal = Some(id);
        }
    }
    pub fn finish_pending_shell(&mut self) {
        let Some(pending) = self.ui.pending_shell else {
            return;
        };
        let Some(id) = pending
            .terminal
            .filter(|id| self.terminals.contains_key(id))
        else {
            return;
        };
        self.ui.pending_shell = None;
        if pending.select_on_arrival {
            self.select_terminal(id);
        }
    }
}
fn session_role_command(session_id: u64, role: pm_protocol::domain::SessionRole) -> ClientMsg {
    let supervisor = role == pm_protocol::domain::SessionRole::Supervisor;
    ClientMsg::UpdateSessionApis {
        session_id,
        items_api: supervisor.then_some(true),
        supervisor_api: Some(supervisor),
        role: Some(role),
    }
}

fn valid_link_escapes(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.iter().enumerate().all(|(index, byte)| {
        *byte != b'%'
            || bytes
                .get(index + 1..index + 3)
                .is_some_and(|escape| escape.iter().all(u8::is_ascii_hexdigit))
    })
}

fn open(url: &str) {
    let Ok(url) = url::Url::parse(url) else {
        return;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return;
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(window) = web_sys::window() {
        let _ = window.open_with_url_and_target(url.as_str(), "_blank");
    }
    #[cfg(all(not(target_arch = "wasm32"), not(test)))]
    {
        let program = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(target_os = "windows") {
            "explorer"
        } else {
            "xdg-open"
        };
        let _ = std::process::Command::new(program)
            .arg(url.as_str())
            .spawn();
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod shell_tests {
    #[test]
    fn choosing_a_role_or_items_grant_closes_the_session_menu() {
        use super::super::state::{Action, Overlay};
        use pm_protocol::domain::SessionRole;
        let mut app = crate::App::boot().0;
        app.ui.overlay = Some(Overlay::SessionMenu(3));
        let _ = app.ui_update(Action::SessionRole(3, SessionRole::Supervisor));
        assert!(app.ui.overlay.is_none());
        app.ui.overlay = Some(Overlay::SessionMenu(3));
        let _ = app.ui_update(Action::SessionItemsApi(3, true));
        assert!(app.ui.overlay.is_none());
    }

    #[test]
    fn role_commands_preserve_worker_items_access_and_grant_supervisor_tools() {
        use pm_protocol::domain::{ClientMsg, SessionRole};
        assert!(matches!(
            super::session_role_command(8, SessionRole::Worker),
            ClientMsg::UpdateSessionApis {
                session_id: 8,
                items_api: None,
                supervisor_api: Some(false),
                role: Some(SessionRole::Worker)
            }
        ));
        assert!(matches!(
            super::session_role_command(8, SessionRole::Supervisor),
            ClientMsg::UpdateSessionApis {
                session_id: 8,
                items_api: Some(true),
                supervisor_api: Some(true),
                role: Some(SessionRole::Supervisor)
            }
        ));
    }

    #[test]
    fn exact_session_lookup_loads_an_older_session_without_overriding_a_new_selection() {
        use pm_protocol::domain::{ServerMsg, SessionState};
        use prost::Message;
        let (mut app, _) = crate::App::boot();
        let session = super::super::session_status::test_session(12, SessionState::Exited);
        let page = pm_protocol::wire::SessionPage {
            sessions: vec![session.into()],
            next_cursor: String::new(),
            total: 1,
        };
        let reply = |seq| ServerMsg::CommandResult {
            seq,
            result: Ok(None),
            data: page.encode_to_vec().into(),
        };
        app.session_lookups.insert(7, (12, true));
        app.active_session_lookup = Some(7);
        app.control(&reply(7));
        assert_eq!(app.session, Some(12));

        app.session_lookups.insert(8, (12, true));
        app.active_session_lookup = Some(8);
        app.select(3);
        app.control(&reply(8));
        assert_eq!(app.session, Some(3));
    }

    #[test]
    fn opening_search_from_the_collapsed_rail_preserves_its_width() {
        let mut app = crate::App::boot().0;
        app.ui.collapsed = true;
        app.ui.terminal_focus_pending = true;

        let _ = app.ui_update(super::Action::ToggleSearch);

        assert!(app.ui.search_open);
        assert!(app.ui.collapsed);
        assert!(app.ui.control_focus);
        assert!(!app.ui.terminal_focus_pending);
    }

    #[test]
    fn spawn_reference_prefills_without_submitting_and_rejects_cross_bucket_projects() {
        use crate::ui::session_status::test_session;
        use pm_protocol::domain::{PermissionMode, Project, SessionState};
        let mut app = crate::App::boot().0;
        for (id, bucket_id) in [(1, 1), (2, 1), (3, 3)] {
            app.projects.insert(
                id,
                Project {
                    id,
                    bucket_id,
                    name: id.to_string(),
                    path: String::new(),
                    permission_mode: PermissionMode::Inherit,
                    default_agent: None,
                    model_profile_id: None,
                    worker_id: None,
                    allowed_worker_ids: vec![],
                    worker_paths: vec![],
                },
            );
        }
        let mut session = test_session(7, SessionState::Idle);
        session.project_id = 1;
        app.sessions.insert(7, session);
        app.activate_reference(Some(7), "pm:spawn?project=3&prompt=deny");
        assert!(app.ui.overlay.is_none());
        app.activate_reference(Some(7), "pm:spawn?project=2&prompt=check+logs%0Aplease");
        assert!(matches!(app.ui.overlay, Some(super::Overlay::Spawn(1))));
        assert_eq!(app.ui.spawn.project, 2);
        assert_eq!(app.ui.spawn.prompt.text().trim_end(), "check logs\nplease");
        assert!(app.ui.spawn.pending.is_none());
        assert!(app.ui.spawn.harness_pending.is_none());
    }

    #[test]
    fn recovery_explains_why_it_is_unavailable() {
        use crate::ui::session_status::test_session;
        use pm_protocol::domain::SessionState;

        let mut app = crate::App::boot().0;
        let mut session = test_session(1, SessionState::Exited);
        session.worker_id = 42;
        app.sessions.insert(1, session);
        assert_eq!(
            app.resume_unavailable(1).as_deref(),
            Some("Controller is offline")
        );
        app.online = true;
        assert_eq!(
            app.resume_unavailable(1).as_deref(),
            Some("worker 42 is not registered")
        );
    }

    #[test]
    fn new_shell_is_blocked_when_the_sessions_worker_is_missing() {
        use crate::ui::session_status::test_session;
        use pm_protocol::domain::SessionState;

        let mut app = crate::App::boot().0;
        app.online = true;
        app.session = Some(1);
        let mut session = test_session(1, SessionState::Idle);
        session.worker_id = 42;
        app.sessions.insert(1, session);

        assert_eq!(
            app.shell_unavailable().as_deref(),
            Some("worker 42 is not registered")
        );
        let _ = app.ui_update(super::Action::NewShell);
        assert!(app.ui.pending_shell.is_none());
        let _ = app.ui_update(super::Action::ResumeSession(1));
        assert!(app.ui.pending_resume.is_none());
    }

    #[test]
    fn choosing_all_buckets_from_the_rail_closes_an_active_search() {
        use super::Action;
        use crate::ui::session_status::test_session;
        use pm_protocol::domain::SessionState;

        let mut app = crate::App::boot().0;
        app.sessions.insert(1, test_session(1, SessionState::Idle));
        app.ui.search_open = true;
        let _ = app.ui_update(Action::Search("missing".into()));
        assert!(app.rows.is_empty());

        let _ = app.ui_update(Action::All);
        assert!(!app.ui.search_open);
        assert!(app.ui.search.is_empty());
        assert_eq!(app.rows.first().map(|row| row.id), Some(1));
    }

    #[test]
    fn a_state_filter_keeps_the_supervisor_of_a_matching_worker() {
        use super::Action;
        use crate::ui::session_status::test_session;
        use pm_protocol::domain::{SessionRole, SessionState};

        let mut app = crate::App::boot().0;
        let mut supervisor = test_session(1, SessionState::Idle);
        supervisor.role = SessionRole::Supervisor;
        let mut blocked = test_session(2, SessionState::NeedsInput);
        blocked.spawned_by_session_id = Some(1);
        let mut quiet = test_session(3, SessionState::Idle);
        quiet.spawned_by_session_id = Some(1);
        let mut other = test_session(4, SessionState::Idle);
        other.role = SessionRole::Supervisor;
        for session in [supervisor, blocked, quiet, other] {
            app.sessions.insert(session.id, session);
        }
        let _ = app.ui_update(Action::State(Some(SessionState::NeedsInput)));
        let mut ids: Vec<_> = app.rows.iter().map(|row| row.id).collect();
        ids.sort();
        assert_eq!(ids, vec![1, 2]);
    }

    #[test]
    fn needs_you_scope_excludes_questions_owned_by_a_live_supervisor() {
        use super::Action;
        use crate::ui::{session_search::Choice, session_status::test_session};
        use pm_protocol::domain::{SessionRole, SessionState};

        let mut app = crate::App::boot().0;
        let mut supervisor = test_session(1, SessionState::Idle);
        supervisor.role = SessionRole::Supervisor;
        let mut child = test_session(2, SessionState::NeedsInput);
        child.spawned_by_session_id = Some(1);
        app.sessions.insert(1, supervisor);
        app.sessions.insert(2, child);
        app.sessions
            .insert(3, test_session(3, SessionState::NeedsInput));
        let _ = app.ui_update(Action::PickSearchChoice(Choice::NeedsYou));
        assert_eq!(
            app.rows.iter().map(|row| row.id).collect::<Vec<_>>(),
            vec![3]
        );

        assert!(app.session_memory.needs_scope);
        app.ui.needs_scope = false;
        app.restore_sidebar_scope();
        app.refresh_rows();
        assert_eq!(app.rows.len(), 1);

        let _ = app.ui_update(Action::All);
        assert_eq!(app.rows.len(), 3);
        assert!(!app.session_memory.needs_scope);
    }

    #[test]
    fn switcher_matches_bucket_names_and_can_activate_a_match() {
        use super::Action;
        use crate::ui::session_search::Choice;
        use pm_protocol::domain::{Bucket, PermissionMode};

        let mut app = crate::App::boot().0;
        for (id, name) in [(1, "Operations"), (2, "Engineering")] {
            app.buckets.insert(
                id,
                Bucket {
                    id,
                    name: name.into(),
                    position: 0,
                    permission_mode: PermissionMode::Inherit,
                    default_agent: None,
                    model_profile_id: None,
                    default_worker_id: 0,
                    allowed_worker_ids: vec![0],
                    is_default: id == 1,
                    icon: Default::default(),
                },
            );
        }
        app.ui.search_open = true;
        assert_eq!(app.search_choice(0), Some(Choice::AllBuckets));
        let _ = app.ui_update(Action::Search("  ENGINE  ".into()));
        assert_eq!(app.search_choices(), vec![Choice::Bucket(2)]);
        let _ = app.ui_update(Action::OpenSearchResult);
        assert_eq!(app.bucket, Some(2));
        assert!(!app.ui.search_open);
        assert!(app.ui.search.is_empty());
    }

    #[test]
    fn switcher_can_expand_ranked_results_without_clearing_the_query() {
        use super::Action;
        use crate::ui::{session_search::SWITCHER_SESSION_LIMIT, session_status::test_session};
        use pm_protocol::domain::SessionState;

        let mut app = crate::App::boot().0;
        app.ui.search_open = true;
        app.ui.search = "logs".into();
        let total = SWITCHER_SESSION_LIMIT + 3;
        for id in 1..=total as u64 {
            app.sessions
                .insert(id, test_session(id, SessionState::Idle));
            app.ui.session_search.record(id);
        }
        app.refresh_rows();
        assert_eq!(app.search_choice_count(), SWITCHER_SESSION_LIMIT + 1);
        app.ui.search_index = SWITCHER_SESSION_LIMIT;
        let _ = app.ui_update(Action::OpenSearchResult);

        assert!(!app.search_preview());
        assert!(!app.ui.search_open);
        assert!(app.ui.show_all_search_results);
        assert_eq!(app.search_choice_count(), total);
        assert_eq!(app.ui.search, "logs");
        assert_eq!(app.ui.session_search.rank(total as u64), Some(total - 1));
    }

    #[test]
    fn returning_to_the_same_query_ignores_the_earlier_debounce() {
        use super::Action;

        let mut app = crate::App::boot().0;
        app.online = true;
        let _ = app.ui_update(Action::Search("logs".into()));
        let earlier = app.ui.session_search.debounce.unwrap();
        let _ = app.ui_update(Action::Search("log".into()));
        let _ = app.ui_update(Action::Search("logs".into()));
        let current = app.ui.session_search.debounce.unwrap();

        let _ = app.ui_update(Action::RunSessionSearch(earlier));
        assert!(app.ui.session_search.pending.is_none());
        let _ = app.ui_update(Action::RunSessionSearch(current));
        assert!(app.ui.session_search.pending.is_some());
    }

    #[test]
    fn failed_session_page_can_retry_without_discarding_previous_results() {
        let mut app = crate::App::boot().0;
        app.online = true;
        app.ui.search = "logs".into();
        let search = &mut app.ui.session_search;
        search.record(42);
        search.cursor = "next".into();
        search.pending = Some(7);

        assert!(app.session_search_result(7, &Err("Disconnected".into()), &[]));
        assert_eq!(app.ui.session_search.error.as_deref(), Some("Disconnected"));
        let _ = app.ui_update(super::Action::MoreSessionPage);
        let search = &app.ui.session_search;
        assert!(search.pending.is_some());
        assert!(search.error.is_none());
        assert_eq!(search.cursor, "next");
        assert_eq!(search.rank(42), Some(0));
    }

    #[test]
    fn bucket_switch_restores_the_last_session_and_falls_back_if_it_was_removed() {
        use pm_protocol::domain::{PermissionMode, Project, SessionState};
        let (mut app, _) = crate::App::boot();
        for id in [1, 2] {
            app.projects.insert(
                id,
                Project {
                    id,
                    bucket_id: id,
                    name: String::new(),
                    path: String::new(),
                    permission_mode: PermissionMode::Default,
                    default_agent: None,
                    model_profile_id: None,
                    worker_id: None,
                    allowed_worker_ids: vec![],
                    worker_paths: vec![],
                },
            );
        }
        for (id, project) in [(1, 1), (2, 1), (3, 2)] {
            let mut session = super::super::session_status::test_session(id, SessionState::Idle);
            session.project_id = project;
            session.last_activity_at_unix_ms = id as i64;
            app.sessions.insert(id, session);
        }
        app.select(1);
        let _ = app.update_inner(crate::Message::Bucket(2));
        assert_eq!(app.session, Some(3));
        let _ = app.update_inner(crate::Message::Bucket(1));
        assert_eq!(app.session, Some(1));
        app.sessions.remove(&1);
        let _ = app.update_inner(crate::Message::Bucket(1));
        assert_eq!(app.session, Some(2));
    }

    #[test]
    fn a_replaced_search_cannot_publish_a_late_error() {
        let (mut app, _) = crate::App::boot();
        app.ui.session_search.pending = Some(7);
        app.reset_session_search();
        app.ui.session_search.pending = Some(8);
        app.control(&pm_protocol::domain::ServerMsg::CommandResult {
            seq: 7,
            result: Err("old query".into()),
            data: Default::default(),
        });
        assert_eq!(app.ui.session_search.pending, Some(8));
        assert!(app.ui.session_search.error.is_none());
        assert!(app.status.is_empty());
    }

    #[test]
    fn terminal_href_rejects_incomplete_percent_escapes() {
        assert!(super::valid_link_escapes("http://localhost/file%20name"));
        assert!(!super::valid_link_escapes("http://localhost/%"));
        assert!(!super::valid_link_escapes("http://localhost/%2x"));
    }

    #[test]
    fn dismiss_all_clears_session_alerts_but_leaves_security_notices() {
        use pm_protocol::domain::{
            Event, SecurityNotice, SecurityNoticeKind, ServerMsg, SessionAlert, SessionAlertKind,
        };
        let (mut app, _) = crate::App::boot();
        app.control(&ServerMsg::Event(Event::SecurityNotice(SecurityNotice {
            kind: SecurityNoticeKind::HostEnrolled,
            subject: "fixture".into(),
            detail: "A host registered".into(),
        })));
        for session_id in 1..=5 {
            app.control(&ServerMsg::Event(Event::SessionAlert(SessionAlert {
                session_id,
                kind: SessionAlertKind::Completed,
                notification: None,
            })));
        }
        assert_eq!(
            app.ui
                .alerts
                .iter()
                .filter_map(|card| card.session().map(|alert| alert.session_id))
                .collect::<Vec<_>>(),
            [5, 4, 3, 2, 1]
        );
        let _ = app.update(crate::Message::Ui(super::Action::DismissAllAlerts));
        assert!(app.ui.alerts.is_empty());
        assert_eq!(app.ui.security_notices.len(), 1);
    }

    #[test]
    fn removing_the_selected_session_keeps_its_view_until_another_is_selected() {
        use pm_protocol::domain::{Event, ServerMsg, SessionState};
        let (mut app, _) = crate::App::boot();
        app.ui.all = true;
        for id in [1, 2] {
            let session = super::super::session_status::test_session(id, SessionState::Idle);
            app.control(&ServerMsg::Event(Event::SessionChanged(session)));
        }
        app.select(1);
        app.control(&ServerMsg::Event(Event::SessionRemoved(1)));
        app.refresh();
        assert_eq!(app.session, Some(1));
        assert!(app.missing_session());
        assert!(app.focused_slot().is_none());
        app.select(2);
        assert!(!app.missing_session());
    }

    #[test]
    fn resume_waits_for_the_returned_session_and_ignores_other_command_results() {
        use pm_protocol::domain::{Event, ServerMsg, SessionState};
        let (mut app, _) = crate::App::boot();
        app.session = Some(1);
        app.ui.pending_resume = Some(7);
        let result = |seq, id| ServerMsg::CommandResult {
            seq,
            result: Ok(Some(id)),
            data: Default::default(),
        };
        app.control(&result(6, 3));
        assert_eq!(app.ui.pending_resume, Some(7));
        app.control(&result(7, 2));
        assert_eq!(app.session, Some(1));
        let session = super::super::session_status::test_session(2, SessionState::Idle);
        app.control(&ServerMsg::Event(Event::SessionChanged(session)));
        assert_eq!(app.session, Some(2));
        assert_eq!(app.ui.pending_session_selection, None);
    }

    #[test]
    fn controller_layout_places_a_pane_before_its_terminal_arrives_and_preserves_focus() {
        use pm_protocol::domain::{
            Event, ServerMsg, SessionLayout, Terminal, TerminalKind, TerminalRunState,
        };
        let (mut app, _) = crate::App::boot();
        app.session = Some(1);
        let terminal = |id, kind| {
            ServerMsg::Event(Event::TerminalChanged(Terminal {
                id,
                session_id: 1,
                kind,
                title: String::new(),
                cwd: String::new(),
                created_at_unix_ms: 0,
                generation: 1,
                state: TerminalRunState::Running,
                started_at_unix_ms: None,
                ended_at_unix_ms: None,
                exit_code: None,
                scrollback_available: false,
            }))
        };
        app.control(&terminal(1, TerminalKind::Agent));
        app.reconcile();
        app.control(&ServerMsg::Event(Event::SessionLayoutChanged(SessionLayout {
            session_id: 1,
            json: r#"{"tree":{"row":[{"pane":"agent"},{"pane":"shell"}]},"panes":{"shell":{"terminal_id":2}}}"#.into(),
        })));
        assert_eq!(app.workspaces[&1].panes.len(), 2);
        assert!(!app.slots.contains_key(&2));
        app.control(&terminal(2, TerminalKind::Shell));
        app.reconcile();
        assert!(!app.slots[&2]
            .input_locked
            .load(std::sync::atomic::Ordering::Relaxed));
        app.control(&ServerMsg::Event(Event::SessionLayoutChanged(SessionLayout {
            session_id: 1,
            json: r#"{"tree":{"row":[{"pane":"agent"},{"pane":"shell"}]},"panes":{"shell":{"terminal_id":2,"user_input":false}}}"#.into(),
        })));
        app.reconcile();
        assert!(app.slots[&2]
            .input_locked
            .load(std::sync::atomic::Ordering::Relaxed));
        assert!(!app.slots[&1]
            .input_locked
            .load(std::sync::atomic::Ordering::Relaxed));
        let work = &app.workspaces[&1];
        assert_eq!(work.panes.len(), 2);
        assert_eq!(
            work.panes.get(work.focused),
            Some(&crate::PaneView::Terminal(1))
        );
        app.session_memory.terminal_tabs.insert(1, 2);
        app.workspaces.remove(&1);
        app.reconcile();
        assert_eq!(app.layout_root(1).map(|root| root.id), Some(1));
        let work = &app.workspaces[&1];
        assert_eq!(work.panes.len(), 2);
        assert_eq!(
            work.panes.get(work.focused),
            Some(&crate::PaneView::Terminal(1))
        );
    }

    #[test]
    fn agent_tab_returns_to_the_ended_session_when_its_terminal_is_gone() {
        use crate::ui::session_status::test_session;
        use pm_protocol::domain::{SessionState, Terminal, TerminalKind, TerminalRunState};
        let mut app = crate::App::boot().0;
        app.session = Some(1);
        app.sessions
            .insert(1, test_session(1, SessionState::Exited));
        app.terminals.insert(
            2,
            Terminal {
                id: 2,
                session_id: 1,
                title: String::new(),
                cwd: String::new(),
                kind: TerminalKind::Shell,
                created_at_unix_ms: 0,
                generation: 1,
                state: TerminalRunState::Running,
                started_at_unix_ms: None,
                ended_at_unix_ms: None,
                exit_code: None,
                scrollback_available: false,
            },
        );
        let _ = app.ui_update(super::Action::Tab(2));
        assert!(app.ended_agent().is_none());
        let _ = app.ui_update(super::Action::AgentTab);
        assert_eq!(app.ended_agent().map(|session| session.id), Some(1));
    }

    #[test]
    fn pending_new_shell_blocks_duplicate_requests_until_failure() {
        use pm_protocol::domain::ServerMsg;
        let mut app = crate::App::boot().0;
        app.ui.pending_shell = Some(super::super::state::PendingShell {
            seq: 7,
            session: 1,
            select_on_arrival: true,
            terminal: None,
        });
        assert_eq!(
            app.new_shell_unavailable().as_deref(),
            Some("Creating shell…")
        );
        let _ = app.ui_update(super::Action::NewShell);
        assert_eq!(app.ui.pending_shell.map(|pending| pending.seq), Some(7));

        app.control(&ServerMsg::CommandResult {
            seq: 7,
            result: Err("Could not create shell".into()),
            data: Default::default(),
        });
        assert!(app.ui.pending_shell.is_none());
        assert_eq!(app.status, "Could not create shell");
    }

    #[test]
    fn delayed_shell_does_not_override_a_later_manual_tab_selection() {
        use pm_protocol::domain::{Terminal, TerminalKind, TerminalRunState};
        let mut app = crate::App::boot().0;
        app.session = Some(1);
        let shell = |id| Terminal {
            id,
            session_id: 1,
            kind: TerminalKind::Shell,
            title: String::new(),
            cwd: String::new(),
            created_at_unix_ms: 0,
            generation: 1,
            state: TerminalRunState::Running,
            started_at_unix_ms: None,
            ended_at_unix_ms: None,
            exit_code: None,
            scrollback_available: false,
        };
        app.ui.pending_shell = Some(super::super::state::PendingShell {
            seq: 7,
            session: 1,
            select_on_arrival: true,
            terminal: None,
        });
        app.terminals.insert(2, shell(2));
        let _ = app.ui_update(super::Action::Tab(2));
        app.created_terminal(7, 3);
        app.terminals.insert(3, shell(3));
        app.finish_pending_shell();

        assert!(app.ui.pending_shell.is_none());
        assert_eq!(app.session_memory.terminal_tabs.get(&1), Some(&2));
    }

    #[test]
    fn shell_focus_survives_acknowledgment_before_terminal_metadata() {
        use pm_protocol::domain::{Event, ServerMsg, Terminal, TerminalKind, TerminalRunState};
        let (mut app, _) = crate::App::boot();
        app.session = Some(1);
        app.ui.pending_shell = Some(super::super::state::PendingShell {
            seq: 7,
            session: 1,
            select_on_arrival: true,
            terminal: None,
        });
        app.control(&ServerMsg::CommandResult {
            seq: 7,
            result: Ok(Some(2)),
            data: Default::default(),
        });
        assert!(app.ui.pending_shell.is_some());
        assert!(!app.session_memory.terminal_tabs.contains_key(&1));
        app.control(&ServerMsg::Event(Event::TerminalChanged(Terminal {
            id: 2,
            session_id: 1,
            kind: TerminalKind::Shell,
            title: "New shell".into(),
            cwd: String::new(),
            created_at_unix_ms: 0,
            generation: 1,
            state: TerminalRunState::Running,
            started_at_unix_ms: None,
            ended_at_unix_ms: None,
            exit_code: None,
            scrollback_available: false,
        })));
        assert!(app.ui.pending_shell.is_none());
        assert_eq!(app.session_memory.terminal_tabs.get(&1), Some(&2));
        assert!(app.ui.terminal_focus_pending);
    }
}

#[cfg(test)]
mod tests {
    use super::super::state::{Action, Overlay, Request, Route};
    use crate::App;
    use pm_protocol::domain::SessionForward;

    const CONTROLLER: &str = "http://127.0.0.1:47710";

    fn app() -> App {
        let mut app = App::boot().0;
        app.address = CONTROLLER.into();
        app
    }

    #[test]
    fn a_review_link_from_this_controller_opens_the_review_in_the_client() {
        let mut app = app();
        app.activate_reference(
            None,
            &format!("{CONTROLLER}/#/review/9?file=src%2Fmain.rs&thread=12"),
        );
        assert_eq!(app.ui.route, Route::Review(9));
        assert_eq!(app.ui.review.file, "src/main.rs");
        assert_eq!(app.ui.review.requested_thread, Some(12));
    }

    #[test]
    fn a_review_link_elsewhere_opens_in_the_client_only_for_a_known_review() {
        let mut app = app();
        let link = "https://pm.example.test/#/review/9";
        assert!(app.review_link(link).is_none());
        app.data.reviews.insert(
            9,
            pm_protocol::domain::Review {
                id: 9,
                ..Default::default()
            },
        );
        assert_eq!(app.review_link(link).map(|(review, _)| review), Some(9));
    }

    #[test]
    fn other_controller_pages_are_not_review_links() {
        let app = app();
        for link in [
            format!("{CONTROLLER}/#/session/9"),
            format!("{CONTROLLER}/#/review/"),
            format!("{CONTROLLER}/review/9"),
            "ftp://127.0.0.1:47710/#/review/9".into(),
        ] {
            assert!(app.review_link(&link).is_none(), "{link}");
        }
    }

    fn share(id: u64, session_id: u64) -> SessionForward {
        SessionForward {
            id,
            session_id,
            worker_port: 5173,
            listener_port: 0,
            slug: "docs".into(),
            label: String::new(),
            scheme: "http".into(),
            created_at_unix_ms: 0,
            url: format!("{CONTROLLER}/forwards/{id}/"),
            target_reachable: None,
            source_path: String::new(),
        }
    }

    #[test]
    fn opening_a_share_beside_the_layout_asks_for_a_share_pane_in_its_session() {
        let mut app = app();
        app.data.forwards.insert(5, share(5, 3));
        app.ui.overlay = Some(Overlay::ShareMenu(5, iced::Point::ORIGIN));
        let _ = app.ui_update(Action::OpenShareBeside(
            5,
            crate::pane_tree::Position::Right,
        ));
        assert!(app.ui.overlay.is_none());
        assert!(app
            .ui
            .requests
            .values()
            .any(|request| matches!(request, Request::OpenSharePane(3))));
    }

    #[test]
    fn a_controller_without_share_panes_is_named_in_a_dismissable_notice() {
        let mut app = app();
        app.data.forwards.insert(5, share(5, 3));
        let _ = app.ui_update(Action::OpenShareBeside(
            5,
            crate::pane_tree::Position::Below,
        ));
        let id = *app.ui.requests.keys().max().unwrap();
        app.api_result(
            id,
            Err(crate::http_error::Failure {
                message: "Not Found".into(),
                status: Some(404),
                detail: None,
            }),
        );
        assert_eq!(
            app.status,
            "Update the controller to open shares in a pane."
        );
        let _ = app.ui_update(Action::DismissStatus);
        assert!(app.status.is_empty());
    }

    #[test]
    fn opening_external_links_restores_terminal_focus_in_sessions_view() {
        let mut app = app();
        app.ui.control_focus = true;
        app.ui.terminal_focus_pending = false;
        let _ = app.ui_update(Action::Open("https://example.test/docs".into()));
        assert!(app.ui.terminal_focus_pending);

        app.ui.terminal_focus_pending = false;
        let _ = app.ui_update(Action::OpenAlertLink(
            1,
            pm_protocol::domain::SessionAlertKind::Message,
            "https://example.test/preview".into(),
        ));
        assert!(app.ui.terminal_focus_pending);

        app.ui.terminal_focus_pending = false;
        app.data.forwards.insert(5, share(5, 3));
        app.ui.overlay = Some(Overlay::ShareMenu(5, iced::Point::ORIGIN));
        let _ = app.ui_update(Action::OpenShare(5));
        assert!(app.ui.overlay.is_none());
        assert!(app.ui.terminal_focus_pending);

        app.ui.terminal_focus_pending = false;
        app.ui.overlay = Some(Overlay::Shares);
        let _ = app.ui_update(Action::Open("https://example.test/modal".into()));
        assert!(!app.ui.terminal_focus_pending);
    }
}
