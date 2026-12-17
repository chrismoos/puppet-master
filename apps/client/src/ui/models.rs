use super::{
    design::{self, Design},
    forms,
    model_presets::{self, Preset, SaveBlock},
    shell::txt,
    state::{Action, Overlay},
};
use crate::{App, Message};
use iced::{
    widget::{button, column, container, row, space, Column},
    Border, Element, Fill,
};
use pm_protocol::domain::{ClientMsg, ModelDialect, ModelProfile};

#[derive(Debug, Clone)]
pub enum Edit {
    Create,
    Save(u64),
    ToggleReplace(u64),
    CancelNew,
}

#[derive(Clone)]
pub struct PendingProfile {
    pub key: String,
    pub id: Option<u64>,
    pub endpoints: Vec<PendingEndpoint>,
}

#[derive(Clone)]
pub enum PendingEndpoint {
    Set {
        dialect: ModelDialect,
        model: String,
        base_url: String,
        background_model: String,
    },
    Delete {
        dialect: ModelDialect,
    },
}

impl PendingProfile {
    fn commands(self, id: u64) -> Vec<ClientMsg> {
        self.endpoints
            .into_iter()
            .map(|endpoint| match endpoint {
                PendingEndpoint::Set {
                    dialect,
                    model,
                    base_url,
                    background_model,
                } => ClientMsg::SetModelProfileEndpoint {
                    profile_id: id,
                    dialect,
                    model,
                    base_url,
                    background_model,
                },
                PendingEndpoint::Delete { dialect } => ClientMsg::DeleteModelProfileEndpoint {
                    profile_id: id,
                    dialect,
                },
            })
            .collect()
    }
}

struct Draft {
    name: String,
    preset: Preset,
    model: String,
    custom: Vec<(ModelDialect, String)>,
    pasted_key: String,
    writes: Vec<model_presets::EndpointWrite>,
    block: Option<SaveBlock>,
    dirty: bool,
}

impl App {
    pub fn edit_model(&mut self, edit: Edit) {
        match edit {
            Edit::ToggleReplace(id) => {
                let flag = format!("model:{id}:replacing");
                if forms::value(self, &flag, "") == "1" {
                    self.ui.fields.remove(&flag);
                    self.ui.fields.remove(&format!("model:{id}:key"));
                } else {
                    self.ui.fields.insert(flag, "1".into());
                }
            }
            Edit::CancelNew => {
                self.ui.expanded.remove("model:new");
                self.ui
                    .fields
                    .retain(|field, _| !field.starts_with("model:new:"));
            }
            Edit::Create => self.create_profile(),
            Edit::Save(id) => self.save_profile(id),
        }
    }

    /// Sends the endpoints stashed for a create or a key update once that command has an id.
    pub fn flush_model_profile(&mut self, key: &str, created: Option<u64>) -> bool {
        let matches = self
            .ui
            .pending_profile
            .as_ref()
            .is_some_and(|pending| pending.key == key);
        if !matches {
            return false;
        }
        let pending = self.ui.pending_profile.take().expect("checked");
        let Some(id) = pending.id.or(created) else {
            if !pending.endpoints.is_empty() {
                self.status = "The profile was created, but its endpoints were not saved.".into();
            }
            return true;
        };
        if key == "model:new" {
            self.ui.expanded.remove("model:new");
        }
        let commands = pending.commands(id);
        if !commands.is_empty() {
            self.form_commands(key, commands);
        }
        true
    }

    fn create_profile(&mut self) {
        if self.form_busy("model:new") {
            return;
        }
        let draft = new_draft(self);
        if draft.block.is_some() {
            return;
        }
        let endpoints = endpoint_ops(None, &draft.writes);
        self.ui.pending_profile = Some(PendingProfile {
            key: "model:new".into(),
            id: None,
            endpoints,
        });
        self.form_command(
            "model:new",
            ClientMsg::CreateModelProfile {
                name: draft.name,
                api_key: (!draft.pasted_key.is_empty()).then_some(draft.pasted_key),
            },
        );
    }

    fn save_profile(&mut self, id: u64) {
        let Some(profile) = self.data.models.get(&id).cloned() else {
            return;
        };
        let prefix = format!("model:{id}");
        if self.form_busy(&prefix) {
            return;
        }
        let draft = existing_draft(self, &profile);
        if draft.block.is_some() || !draft.dirty {
            return;
        }
        let endpoints = endpoint_ops(Some(&profile), &draft.writes);
        let name_changed = draft.name != profile.name;
        let key = (!draft.pasted_key.is_empty()).then_some(draft.pasted_key);
        if name_changed || key.is_some() {
            self.ui.pending_profile = Some(PendingProfile {
                key: prefix.clone(),
                id: Some(id),
                endpoints,
            });
            self.form_command(
                &prefix,
                ClientMsg::UpdateModelProfile {
                    id,
                    name: name_changed.then_some(draft.name),
                    api_key: key,
                    clear_api_key: false,
                },
            );
            return;
        }
        let commands = PendingProfile {
            key: prefix.clone(),
            id: Some(id),
            endpoints,
        }
        .commands(id);
        self.form_commands(&prefix, commands);
    }
}

fn endpoint_ops(
    profile: Option<&ModelProfile>,
    writes: &[model_presets::EndpointWrite],
) -> Vec<PendingEndpoint> {
    let mut ops = Vec::new();
    for dialect in ModelDialect::ALL {
        let want = writes.iter().find(|write| write.dialect == *dialect);
        let stored = profile.and_then(|profile| {
            profile
                .endpoints
                .iter()
                .find(|endpoint| endpoint.dialect == *dialect)
        });
        match (want, stored) {
            (Some(write), Some(stored))
                if stored.base_url == write.base_url && stored.model == write.model => {}
            (Some(write), stored) => ops.push(PendingEndpoint::Set {
                dialect: *dialect,
                model: write.model.clone(),
                base_url: write.base_url.clone(),
                background_model: stored
                    .map(|endpoint| endpoint.background_model.clone())
                    .unwrap_or_default(),
            }),
            (None, Some(_)) => ops.push(PendingEndpoint::Delete { dialect: *dialect }),
            (None, None) => {}
        }
    }
    ops
}

fn stored_of(profile: &ModelProfile) -> Vec<model_presets::StoredEndpoint<'_>> {
    profile
        .endpoints
        .iter()
        .map(|endpoint| model_presets::StoredEndpoint {
            dialect: endpoint.dialect,
            base_url: endpoint.base_url.as_str(),
            model: endpoint.model.as_str(),
        })
        .collect()
}

fn field_text(app: &App, key: &str, default: &str) -> String {
    forms::value(app, key, default).trim().to_string()
}

fn custom_urls(
    app: &App,
    prefix: &str,
    profile: Option<&ModelProfile>,
) -> Vec<(ModelDialect, String)> {
    ModelDialect::ALL
        .iter()
        .copied()
        .map(|dialect| {
            let stored = profile
                .and_then(|profile| {
                    profile
                        .endpoints
                        .iter()
                        .find(|endpoint| endpoint.dialect == dialect)
                })
                .map(|endpoint| endpoint.base_url.clone())
                .unwrap_or_default();
            let value = field_text(app, &format!("{prefix}:url:{}", dialect.as_str()), &stored);
            (dialect, value)
        })
        .collect()
}

fn finish_draft(
    name: String,
    preset: Preset,
    model: String,
    custom: Vec<(ModelDialect, String)>,
    pasted_key: String,
    key_set: bool,
    stored_name: &str,
    endpoints: &[model_presets::StoredEndpoint<'_>],
    track_dirty: bool,
) -> Draft {
    let writes = model_presets::writes(preset, &model, &custom);
    let block = model_presets::save_block(&name, &writes, key_set, &pasted_key);
    let dirty = !track_dirty
        || model_presets::dirty(
            stored_name,
            &name,
            preset,
            &model,
            &custom,
            &pasted_key,
            endpoints,
        );
    Draft {
        name,
        preset,
        model,
        custom,
        pasted_key,
        writes,
        block,
        dirty,
    }
}

fn new_draft(app: &App) -> Draft {
    let preset = Preset::parse(forms::value(
        app,
        "model:new:preset",
        Preset::OpenRouter.id(),
    ));
    let custom = custom_urls(app, "model:new", None);
    finish_draft(
        field_text(app, "model:new:name", ""),
        preset,
        field_text(app, "model:new:model", ""),
        custom,
        field_text(app, "model:new:key", ""),
        false,
        "",
        &[],
        false,
    )
}

fn existing_draft(app: &App, profile: &ModelProfile) -> Draft {
    let stored = stored_of(profile);
    let detected = model_presets::detect(&stored);
    let stored_model = model_presets::shared_model(&stored);
    let prefix = format!("model:{}", profile.id);
    let preset = Preset::parse(forms::value(
        app,
        &format!("{prefix}:preset"),
        detected.id(),
    ));
    let replacing = forms::value(app, &format!("{prefix}:replacing"), "") == "1";
    let pasted_key = if replacing || !profile.key_set {
        field_text(app, &format!("{prefix}:key"), "")
    } else {
        String::new()
    };
    let custom = custom_urls(app, &prefix, Some(profile));
    finish_draft(
        field_text(app, &format!("{prefix}:name"), &profile.name),
        preset,
        field_text(app, &format!("{prefix}:model"), &stored_model),
        custom,
        pasted_key,
        profile.key_set,
        &profile.name,
        &stored,
        true,
    )
}

const ROW_PADDING: [f32; 2] = [8.0, 14.0];
const BODY_GAP: f32 = 12.0;
const FIELD_LABEL_SIZE: f32 = 11.0;
const FIELD_GAP: f32 = 4.0;
const NOTE_SIZE: f32 = 11.0;
const KEY_MASK: &str = "••••••••••••";

pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let creating = app.ui.expanded.contains("model:new");
    let mut content = column![super::kit::page_head(
        d,
        "Model profiles",
        super::kit::description(
            d,
            "Configure custom models hosted with a third-party provider or custom endpoints."
        ),
        Some(super::shell::btn(
            d,
            "New profile",
            Some(Message::Ui(Action::Expand("model:new".into()))),
            false,
        )),
    )];
    if app.data.models.is_empty() && !creating {
        content = content.push(super::kit::empty(
            d,
            "No model profiles yet",
            "Without one, every agent uses its own account and endpoint. Add a profile to route agents through a different provider, a proxy, or a local model.",
            Vec::new(),
        ));
    }
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    if creating {
        rows.push(new_card(app));
    }
    let mut models: Vec<_> = app.data.models.values().collect();
    models.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    for model in models {
        rows.push(profile_row(app, model));
    }
    if !rows.is_empty() {
        content = content.push(super::kit::list(d, rows));
    }
    content.into()
}

fn labeled<'a>(
    d: Design,
    label: &str,
    control: impl Into<Element<'a, Message>>,
) -> Column<'a, Message> {
    column![
        txt(d, d.label(label), FIELD_LABEL_SIZE)
            .font(d.font())
            .color(d.color("muted")),
        control.into(),
    ]
    .spacing(FIELD_GAP)
}

fn global_input<'a>(
    app: &App,
    key: String,
    default: &str,
    placeholder: &str,
    secret: bool,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let value = forms::value(app, &key, default).to_owned();
    super::field_ring::field_ring(
        super::controls::input(placeholder, &value)
            .secure(secret)
            .font(d.font())
            .size(d.px("base-font-size"))
            .line_height(iced::widget::text::LineHeight::Relative(design::FIELD_LINE))
            .padding(design::inside_border(design::FIELD_PADDING, 1.0))
            .style(design::field_input)
            .on_input(move |value| Message::Ui(Action::Field(key.clone(), value)))
            .width(Fill),
    )
    .into()
}

fn preset_select<'a>(app: &App, key: String, selected: Preset) -> Element<'a, Message> {
    let d = app.ui.design;
    super::select::pick_list(Preset::ALL.to_vec(), Some(selected), move |preset| {
        Message::Ui(Action::Field(key.clone(), preset.id().to_string()))
    })
    .font(d.font())
    .text_size(d.px("base-font-size"))
    .text_line_height(iced::widget::text::LineHeight::Relative(design::FIELD_LINE))
    .padding(design::inside_border(design::FIELD_PADDING, 1.0))
    .width(Fill)
    .handle(iced::widget::pick_list::Handle::None)
    .style(design::field_select)
    .menu_style(design::menu)
    .into()
}

fn endpoint_fields<'a>(app: &App, prefix: &str, draft: &Draft) -> Element<'a, Message> {
    let d = app.ui.design;
    let mut body = column![row![
        container(labeled(
            d,
            "Endpoint",
            preset_select(app, format!("{prefix}:preset"), draft.preset),
        ))
        .width(Fill),
        container(labeled(
            d,
            "Model",
            global_input(app, format!("{prefix}:model"), &draft.model, "", false),
        ))
        .width(Fill),
    ]
    .spacing(BODY_GAP)]
    .spacing(BODY_GAP);
    if draft.preset == Preset::Custom {
        let mut urls = column![].spacing(8);
        for dialect in ModelDialect::ALL {
            let stored = draft
                .custom
                .iter()
                .find(|(stored, _)| stored == dialect)
                .map(|(_, url)| url.as_str())
                .unwrap_or("");
            urls = urls.push(labeled(
                d,
                model_presets::dialect_title(*dialect),
                global_input(
                    app,
                    format!("{prefix}:url:{}", dialect.as_str()),
                    stored,
                    "",
                    false,
                ),
            ));
        }
        body = body.push(urls);
    } else {
        let mut urls = column![].spacing(6);
        for url in draft.preset.urls() {
            urls = urls.push(
                row![
                    txt(d, model_presets::dialect_title(url.dialect), 12.0).color(d.color("muted")),
                    txt(d, url.base_url, 12.0)
                        .font(design::MONO)
                        .color(d.color("text")),
                ]
                .spacing(8),
            );
        }
        body = body.push(urls);
    }
    if let Some(hint) = draft.preset.hint() {
        body = body.push(txt(d, hint, NOTE_SIZE).color(d.color("muted")));
    }
    body.into()
}

fn save_bar<'a>(
    d: Design,
    draft: &Draft,
    busy: bool,
    save: Message,
    extra: Element<'a, Message>,
) -> Element<'a, Message> {
    let mut bar = row![].spacing(BODY_GAP).align_y(iced::Center);
    if draft.block == Some(SaveBlock::Key) {
        bar =
            bar.push(txt(d, model_presets::BASE_URL_NEEDS_KEY, NOTE_SIZE).color(d.color("muted")));
    }
    let enabled = !busy && draft.dirty && draft.block.is_none();
    bar = bar.push(space::horizontal());
    bar = bar.push(super::shell::btn(
        d,
        "Save profile",
        enabled.then_some(save),
        true,
    ));
    bar = bar.push(extra);
    bar.into()
}

fn key_box<'a>(app: &App, id: u64, key_set: bool) -> Element<'a, Message> {
    let d = app.ui.design;
    let prefix = format!("model:{id}");
    let replacing = forms::value(app, &format!("{prefix}:replacing"), "") == "1";
    let editing = !key_set || replacing;
    let control: Element<'_, Message> = if editing {
        let key = format!("{prefix}:key");
        let value = forms::value(app, &key, "").to_owned();
        super::controls::input(
            if key_set {
                "Paste a new key"
            } else {
                "Paste API key"
            },
            &value,
        )
        .secure(true)
        .font(d.font())
        .size(d.px("base-font-size"))
        .padding(design::FIELD_PADDING)
        .style(|theme, status| iced::widget::text_input::Style {
            background: iced::Color::TRANSPARENT.into(),
            border: Border::default(),
            ..design::input(theme, status)
        })
        .on_input(move |value| Message::Ui(Action::Field(key.clone(), value)))
        .width(Fill)
        .into()
    } else {
        container(
            txt(d, KEY_MASK, d.px("base-font-size"))
                .color(d.color("muted"))
                .font(d.font()),
        )
        .padding(design::FIELD_PADDING)
        .width(Fill)
        .align_y(iced::Center)
        .into()
    };
    let mut inner = row![control].align_y(iced::Center);
    if key_set {
        inner = inner.push(super::shell::btn_quiet(
            d,
            if replacing { "Cancel" } else { "Replace" },
            Some(Message::Ui(Action::Model(Edit::ToggleReplace(id)))),
        ));
    }
    container(inner)
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(d.color("bg").into()),
            border: Border {
                color: d.color("line"),
                width: 1.0,
                radius: d.px("radius-field").into(),
            },
            ..Default::default()
        })
        .into()
}

fn profile_row<'a>(app: &App, model: &ModelProfile) -> Element<'a, Message> {
    let d = app.ui.design;
    let id = model.id;
    let prefix = format!("model:{id}");
    let open = app.ui.expanded.contains(&prefix);
    let stored = stored_of(model);
    let detected = model_presets::detect(&stored);
    let stored_model = model_presets::shared_model(&stored);
    let key_state = if model.key_set {
        " · key set"
    } else {
        " · no key"
    };
    let mut summary = column![row![
        txt(d, model.name.clone(), d.px("base-font-size")).color(d.color("bright")),
        txt(d, key_state, d.px("base-font-size")).color(d.color("muted")),
    ]
    .spacing(0)];
    if !open {
        summary = summary.push(
            txt(
                d,
                model_presets::summary(detected, &stored_model),
                NOTE_SIZE,
            )
            .font(design::MONO)
            .color(d.color("muted")),
        );
    }
    let head = button(summary.spacing(2))
        .padding(ROW_PADDING)
        .width(Fill)
        .style(move |theme, status| {
            let d = Design::of(theme);
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: hot.then(|| d.color("hover-tint").into()),
                text_color: d.color("text"),
                ..Default::default()
            }
        })
        .on_press(Message::Ui(Action::Expand(prefix.clone())));
    if !open {
        return head.into();
    }
    let draft = existing_draft(app, model);
    let busy = app.form_busy(&prefix);
    let body = column![
        row![
            container(labeled(
                d,
                "Name",
                global_input(app, format!("{prefix}:name"), &model.name, "", false),
            ))
            .width(Fill),
            container(labeled(d, "API key", key_box(app, id, model.key_set))).width(Fill),
        ]
        .spacing(BODY_GAP),
        endpoint_fields(app, &prefix, &draft),
        save_bar(
            d,
            &draft,
            busy,
            Message::Ui(Action::Model(Edit::Save(id))),
            super::shell::btn_quiet_danger(
                d,
                "Delete",
                (!busy).then(|| {
                    Message::Ui(Action::Overlay(Overlay::Confirm {
                        title: format!("Delete {}?", model.name),
                        detail: "Existing bucket and project assignments will be cleared.".into(),
                        action: Box::new(ClientMsg::DeleteModelProfile { id }),
                    }))
                }),
            ),
        ),
    ]
    .spacing(BODY_GAP);
    column![
        head,
        container(space::horizontal())
            .width(Fill)
            .height(1)
            .style(move |_| d.surface("line")),
        container(body).padding(iced::Padding {
            top: BODY_GAP,
            right: ROW_PADDING[1],
            bottom: ROW_PADDING[1],
            left: ROW_PADDING[1],
        }),
    ]
    .into()
}

fn new_card(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let draft = new_draft(app);
    let busy = app.form_busy("model:new");
    column![
        container(txt(d, "New profile", d.px("base-font-size")).color(d.color("bright")))
            .padding(ROW_PADDING),
        container(space::horizontal())
            .width(Fill)
            .height(1)
            .style(move |_| d.surface("line")),
        container(
            column![
                row![
                    container(labeled(
                        d,
                        "Name",
                        global_input(app, "model:new:name".into(), "", "team-anthropic", false),
                    ))
                    .width(Fill),
                    container(labeled(
                        d,
                        "API key",
                        global_input(app, "model:new:key".into(), "", "Paste API key", true),
                    ))
                    .width(Fill),
                ]
                .spacing(BODY_GAP),
                endpoint_fields(app, "model:new", &draft),
                save_bar(
                    d,
                    &draft,
                    busy,
                    Message::Ui(Action::Model(Edit::Create)),
                    super::shell::btn(
                        d,
                        "Cancel",
                        (!busy).then_some(Message::Ui(Action::Model(Edit::CancelNew))),
                        false,
                    ),
                ),
            ]
            .spacing(BODY_GAP)
        )
        .padding(iced::Padding {
            top: BODY_GAP,
            right: ROW_PADDING[1],
            bottom: ROW_PADDING[1],
            left: ROW_PADDING[1],
        }),
    ]
    .into()
}

pub fn covered_agents(
    profile: &ModelProfile,
    dialects: &[pm_protocol::domain::AgentDialects],
) -> Vec<pm_protocol::domain::AgentKind> {
    dialects
        .iter()
        .filter(|agent| {
            agent.dialects.iter().any(|dialect| {
                profile
                    .endpoints
                    .iter()
                    .any(|endpoint| endpoint.dialect == *dialect)
            })
        })
        .map(|agent| agent.agent)
        .collect()
}

#[cfg(test)]
mod coverage_tests {
    #[test]
    fn profile_coverage_follows_advertised_dialects_without_requiring_a_stored_key() {
        use pm_protocol::domain::{
            AgentDialects, AgentKind, ModelDialect, ModelProfile, ModelProfileEndpoint,
        };
        let mut profile = ModelProfile {
            id: 1,
            name: "Provider account".into(),
            key_set: false,
            endpoints: vec![ModelProfileEndpoint {
                profile_id: 1,
                dialect: ModelDialect::AnthropicMessages,
                model: "main".into(),
                base_url: String::new(),
                background_model: String::new(),
            }],
            created_at_unix_ms: 0,
            updated_at_unix_ms: 0,
        };
        let dialects = vec![
            AgentDialects {
                agent: AgentKind::ClaudeCode,
                dialects: vec![ModelDialect::AnthropicMessages],
                supports_background_model: true,
            },
            AgentDialects {
                agent: AgentKind::Codex,
                dialects: vec![ModelDialect::OpenaiResponses],
                supports_background_model: false,
            },
        ];
        assert_eq!(
            super::covered_agents(&profile, &dialects),
            vec![AgentKind::ClaudeCode]
        );
        profile.endpoints.push(ModelProfileEndpoint {
            profile_id: 1,
            dialect: ModelDialect::OpenaiResponses,
            model: "main".into(),
            base_url: String::new(),
            background_model: String::new(),
        });
        assert_eq!(
            super::covered_agents(&profile, &dialects),
            vec![AgentKind::ClaudeCode, AgentKind::Codex]
        );
    }
}
