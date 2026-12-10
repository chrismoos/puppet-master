use super::{
    design::{self, Design},
    forms,
    shell::txt,
    state::{Action, Overlay},
};
use crate::{App, Message};
use iced::{
    widget::{column, container, row, space, Column},
    Border, Element, Fill,
};
use pm_protocol::domain::{ClientMsg, ModelDialect};

#[derive(Debug, Clone)]
pub enum Edit {
    Create,
    Save(u64),
    Endpoint(u64, ModelDialect),
    ClearKey(u64),
}
impl App {
    pub fn edit_model(&mut self, edit: Edit) {
        let (prefix, command) = match edit {
            Edit::Create => {
                let name = forms::value(self, "model:new:name", "").trim().to_string();
                if name.is_empty() {
                    self.status = "Enter a profile name".into();
                    return;
                }
                let key = self
                    .ui
                    .fields
                    .remove("model:new:key")
                    .filter(|s| !s.is_empty());
                (
                    "model:new".to_string(),
                    ClientMsg::CreateModelProfile { name, api_key: key },
                )
            }
            Edit::Save(id) => {
                let Some(model) = self.data.models.get(&id) else {
                    return;
                };
                let name = forms::value(self, &format!("model:{id}:name"), &model.name)
                    .trim()
                    .to_string();
                let key = self
                    .ui
                    .fields
                    .remove(&format!("model:{id}:key"))
                    .filter(|s| !s.is_empty());
                (
                    format!("model:{id}"),
                    ClientMsg::UpdateModelProfile {
                        id,
                        name: Some(name),
                        api_key: key,
                        clear_api_key: false,
                    },
                )
            }
            Edit::ClearKey(id) => (
                format!("model:{id}"),
                ClientMsg::UpdateModelProfile {
                    id,
                    name: None,
                    api_key: None,
                    clear_api_key: true,
                },
            ),
            Edit::Endpoint(id, dialect) => {
                let Some(model) = self.data.models.get(&id) else {
                    return;
                };
                let endpoint = model.endpoints.iter().find(|e| e.dialect == dialect);
                let prefix = format!("endpoint:{id}:{}", dialect.as_str());
                let text = |field: &str, default: &str| {
                    forms::value(self, &format!("{prefix}:{field}"), default).to_string()
                };
                let model = text(
                    "model",
                    endpoint.map(|e| e.model.as_str()).unwrap_or_default(),
                );
                let base_url = text(
                    "url",
                    endpoint.map(|e| e.base_url.as_str()).unwrap_or_default(),
                );
                let background_model = text(
                    "background",
                    endpoint
                        .map(|e| e.background_model.as_str())
                        .unwrap_or_default(),
                );
                (
                    prefix,
                    ClientMsg::SetModelProfileEndpoint {
                        profile_id: id,
                        dialect,
                        model,
                        base_url,
                        background_model,
                    },
                )
            }
        };
        self.form_command(&prefix, command);
    }
}
/// `.set-narrow-card`.
const NARROW_CARD: f32 = 560.0;
/// `.ui-sect` margin above the new profile card.
const SECTION_GAP: f32 = 26.0;

pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let mut content = column![super::kit::page_head(
        d,
        "Model profiles",
        super::kit::description(
            d,
            "A profile is one provider account: a credential plus one endpoint per API dialect. Attach it to a bucket or project, or pick it for a single spawn."
        ),
        None,
    )];
    if app.data.models.is_empty() {
        content = content.push(super::kit::empty(
            d,
            "No model profiles yet",
            "Without one, every agent uses its own account and endpoint. Add a profile to route agents through a different provider, a proxy, or a local model.",
            Vec::new(),
        ));
    }
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    let mut models: Vec<_> = app.data.models.values().collect();
    models.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    for model in models {
        rows.push(profile_row(app, model));
    }
    if !rows.is_empty() {
        content = content.push(super::kit::list(d, rows));
    }
    let field = |key: &str| forms::value(app, key, "").to_owned();
    let name = field("model:new:name");
    let busy = app.form_busy("model:new");
    let form = super::kit::form_card(
        d,
        Some("New profile"),
        vec![
            super::kit::field(
                d,
                "Name",
                super::kit::sized(
                    super::kit::input(d, "team-anthropic", &name, false, |value| {
                        Message::Ui(Action::Field("model:new:name".into(), value))
                    }),
                    super::kit::FIELD_MEDIUM,
                ),
                None,
            ),
            super::kit::field(
                d,
                "API key",
                super::kit::input(
                    d,
                    "Optional now, required before setting a base URL",
                    &field("model:new:key"),
                    true,
                    |value| Message::Ui(Action::Field("model:new:key".into(), value)),
                ),
                Some("Write-only. It can be replaced later but never read back."),
            ),
        ],
        vec![
            super::shell::btn_lg(
                d,
                "Create profile",
                (!busy && !name.trim().is_empty())
                    .then(|| Message::Ui(Action::Model(Edit::Create))),
                true,
            ),
            super::kit::hint_text(d, "Endpoints and models are set after you create it."),
        ],
        NARROW_CARD,
    );
    content = content.push(container(form).padding(iced::Padding {
        top: SECTION_GAP,
        ..Default::default()
    }));
    content.into()
}

const ROW_PADDING: [f32; 2] = [8.0, 14.0];
const ROW_GAP: f32 = 12.0;
const BODY_GAP: f32 = 12.0;
const ENDPOINT_PADDING: [f32; 2] = [10.0, 12.0];
const ENDPOINT_GAP: f32 = 8.0;
const ENDPOINT_RADIUS: f32 = 3.0;
const LEGEND_SIZE: f32 = 12.0;
const LEGEND_LINE: f32 = 18.0;
const LEGEND_INSET: f32 = 12.0;
const LEGEND_PADDING: f32 = 6.0;
const FIELD_LABEL_SIZE: f32 = 11.0;
const FIELD_GAP: f32 = 4.0;
const NOTE_SIZE: f32 = 11.0;
/// `.muted-line` keeps 4px above and below.
const MUTED_LINE_MARGIN: f32 = 4.0;

/// The dashboard's dialect names.
fn dialect_label(dialect: ModelDialect) -> &'static str {
    match dialect {
        ModelDialect::AnthropicMessages => "anthropic-messages",
        ModelDialect::OpenaiResponses => "openai-responses",
        ModelDialect::GoogleGenai => "google-genai",
    }
}

fn agent_name(agent: pm_protocol::domain::AgentKind) -> &'static str {
    use pm_protocol::domain::AgentKind;
    match agent {
        AgentKind::Codex => "Codex",
        AgentKind::Gemini => "Gemini",
        AgentKind::OpenCode => "OpenCode",
        AgentKind::Antigravity => "Antigravity",
        AgentKind::Grok => "Grok Build",
        _ => "Claude",
    }
}

/// `.field`: a small tracked label above a global-style control.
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

/// A text field in the global `input` style, bound to a form value.
fn global_input<'a>(
    app: &App,
    key: String,
    default: &str,
    placeholder: &str,
    secret: bool,
    enabled: bool,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let value = forms::value(app, &key, default).to_owned();
    let mut input = super::controls::input(placeholder, &value)
        .secure(secret)
        .font(d.font())
        .size(d.px("base-font-size"))
        .line_height(iced::widget::text::LineHeight::Relative(design::FIELD_LINE))
        .padding(design::inside_border(design::FIELD_PADDING, 1.0))
        .style(design::field_input)
        .width(Fill);
    if enabled {
        input = input.on_input(move |value| Message::Ui(Action::Field(key.clone(), value)));
    }
    super::field_ring::field_ring(input).into()
}

/// A `fieldset` whose legend sits on its top border, over the panel fill.
fn fieldset<'a>(d: Design, legend: &str, body: Column<'a, Message>) -> Element<'a, Message> {
    let frame = container(body.spacing(ENDPOINT_GAP))
        .padding(iced::Padding {
            top: ENDPOINT_PADDING[0] + LEGEND_LINE / 2.0,
            right: ENDPOINT_PADDING[1],
            bottom: ENDPOINT_PADDING[0],
            left: ENDPOINT_PADDING[1],
        })
        .width(Fill)
        .style(move |_| container::Style {
            border: Border {
                color: d.color("line"),
                width: 1.0,
                radius: ENDPOINT_RADIUS.into(),
            },
            ..Default::default()
        });
    let legend = container(
        container(
            txt(d, legend.to_owned(), LEGEND_SIZE)
                .font(design::MONO)
                .line_height(iced::widget::text::LineHeight::Absolute(LEGEND_LINE.into())),
        )
        .padding([0.0, LEGEND_PADDING])
        .style(move |_| d.surface("panel")),
    )
    .padding(iced::Padding {
        left: LEGEND_INSET,
        ..Default::default()
    });
    iced::widget::stack![
        container(frame).padding(iced::Padding {
            top: LEGEND_LINE / 2.0,
            ..Default::default()
        }),
        legend,
    ]
    .into()
}

fn endpoint_editor<'a>(
    app: &App,
    model: &pm_protocol::domain::ModelProfile,
    dialect: ModelDialect,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let id = model.id;
    let stored = model.endpoints.iter().find(|e| e.dialect == dialect);
    let key = format!("endpoint:{id}:{}", dialect.as_str());
    let agents: Vec<_> = app
        .data
        .agent_dialects
        .iter()
        .filter(|entry| entry.dialects.contains(&dialect))
        .collect();
    let background =
        agents.is_empty() || agents.iter().any(|entry| entry.supports_background_model);
    let draft_model = forms::value(
        app,
        &format!("{key}:model"),
        stored.map_or("", |e| e.model.as_str()),
    )
    .to_owned();
    let mut background_field = labeled(
        d,
        "background model",
        global_input(
            app,
            format!("{key}:background"),
            if background {
                stored.map_or("", |e| e.background_model.as_str())
            } else {
                ""
            },
            if background {
                "cheaper model for auxiliary work off the main loop"
            } else {
                "not applicable"
            },
            false,
            background,
        ),
    );
    if !background {
        let names: Vec<_> = agents.iter().map(|entry| agent_name(entry.agent)).collect();
        let subject = if names.is_empty() {
            "This agent".to_owned()
        } else {
            names.join(", ")
        };
        let verb = if names.len() > 1 { "have" } else { "has" };
        background_field = background_field.push(
            txt(d, format!("{subject} {verb} no small/fast model setting, so a background model would be ignored."), NOTE_SIZE)
                .color(d.color("muted")),
        );
    }
    let busy = app.form_busy(&key);
    let mut actions = row![super::shell::btn(
        d,
        if stored.is_some() {
            "Save endpoint"
        } else {
            "Add endpoint"
        },
        (!busy && !draft_model.trim().is_empty())
            .then(|| Message::Ui(Action::Model(Edit::Endpoint(id, dialect)))),
        true,
    )]
    .spacing(8);
    if stored.is_some() {
        actions = actions.push(super::forms::action_tone(
            app,
            "Remove",
            Action::Command(Box::new(ClientMsg::DeleteModelProfileEndpoint {
                profile_id: id,
                dialect,
            })),
            busy,
            forms::Tone::Danger,
        ));
    }
    fieldset(
        d,
        dialect_label(dialect),
        column![
            labeled(
                d,
                "model",
                global_input(
                    app,
                    format!("{key}:model"),
                    stored.map_or("", |e| e.model.as_str()),
                    "model the main reasoning loop uses",
                    false,
                    true,
                ),
            ),
            labeled(
                d,
                "base URL",
                global_input(
                    app,
                    format!("{key}:url"),
                    stored.map_or("", |e| e.base_url.as_str()),
                    "empty uses the agent's own endpoint and account",
                    false,
                    true,
                ),
            ),
            background_field,
            actions,
        ],
    )
}

/// A `.model-profile` row: its name and coverage, Delete, and its editor when open.
fn profile_row<'a>(app: &App, model: &pm_protocol::domain::ModelProfile) -> Element<'a, Message> {
    let d = app.ui.design;
    let id = model.id;
    let prefix = format!("model:{id}");
    let open = app.ui.expanded.contains(&prefix);
    let agents: Vec<_> = covered_agents(model, &app.data.agent_dialects)
        .into_iter()
        .map(agent_name)
        .collect();
    let coverage = if agents.is_empty() {
        "covers no agent yet".to_owned()
    } else {
        format!("covers {}", agents.join(", "))
    };
    let key_state = if model.key_set {
        "API key set"
    } else {
        "no API key"
    };
    let busy = app.form_busy(&prefix);
    let delete = super::shell::btn_quiet_danger(
        d,
        "Delete",
        (!busy).then(|| {
            Message::Ui(Action::Overlay(Overlay::Confirm {
                title: format!("Delete {}?", model.name),
                detail: "Existing bucket and project assignments will be cleared.".into(),
                action: Box::new(ClientMsg::DeleteModelProfile { id }),
            }))
        }),
    );
    let head = container(
        row![
            container(super::catalog_table::name_button(
                d,
                model.name.clone(),
                Some(format!("{coverage} · {key_state}")),
                Message::Ui(Action::Expand(prefix.clone())),
                super::catalog_table::NameFont::Page,
            ))
            .width(Fill),
            delete,
        ]
        .spacing(ROW_GAP)
        .align_y(iced::Center),
    )
    .padding(ROW_PADDING)
    .width(Fill);
    if !open {
        return head.into();
    }
    let name = forms::value(app, &format!("{prefix}:name"), &model.name).to_owned();
    let replacement = forms::value(app, &format!("{prefix}:key"), "").to_owned();
    let mut identity = row![
        container(labeled(
            d,
            "name",
            global_input(app, format!("{prefix}:name"), &model.name, "", false, true)
        ))
        .width(FIELD_WIDTH),
        super::shell::btn(
            d,
            "Rename",
            (!busy && !name.trim().is_empty() && name != model.name)
                .then(|| Message::Ui(Action::Model(Edit::Save(id)))),
            false,
        ),
        container(labeled(
            d,
            "replace API key",
            global_input(
                app,
                format!("{prefix}:key"),
                "",
                if model.key_set {
                    "key set — enter a new one to replace"
                } else {
                    "no key set"
                },
                true,
                true,
            ),
        ))
        .width(FIELD_WIDTH),
        super::shell::btn(
            d,
            "Replace key",
            (!busy && !replacement.trim().is_empty())
                .then(|| Message::Ui(Action::Model(Edit::Save(id)))),
            false,
        ),
    ]
    .spacing(BODY_GAP)
    .align_y(iced::alignment::Vertical::Bottom);
    if model.key_set {
        identity = identity.push(super::shell::btn(
            d,
            "Clear key",
            (!busy).then(|| Message::Ui(Action::Model(Edit::ClearKey(id)))),
            false,
        ));
    }
    let mut body = column![
        container(identity.wrap()).padding(iced::Padding {
            top: BODY_GAP,
            ..Default::default()
        }),
        container(
            txt(
                d,
                format!(
                    "Covers {}.",
                    if agents.is_empty() {
                        "no agent".to_owned()
                    } else {
                        agents.join(", ")
                    }
                ),
                d.px("base-font-size"),
            )
            .color(d.color("muted"))
        )
        .padding([MUTED_LINE_MARGIN, 0.0]),
    ]
    .spacing(BODY_GAP);
    for dialect in ModelDialect::ALL {
        body = body.push(endpoint_editor(app, model, *dialect));
    }
    column![
        head,
        container(space::horizontal())
            .width(Fill)
            .height(1)
            .style(move |_| d.surface("line")),
        container(body).padding(iced::Padding {
            top: 0.0,
            right: ROW_PADDING[1],
            bottom: ROW_PADDING[1],
            left: ROW_PADDING[1],
        }),
    ]
    .into()
}

/// A browser text field's default width, which the identity fields keep.
const FIELD_WIDTH: f32 = 208.0;

pub fn covered_agents(
    profile: &pm_protocol::domain::ModelProfile,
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
    fn dialects_read_as_the_dashboard_names_them() {
        use pm_protocol::domain::ModelDialect;
        let names: Vec<_> = ModelDialect::ALL
            .iter()
            .map(|d| super::dialect_label(*d))
            .collect();
        assert_eq!(
            names,
            ["anthropic-messages", "openai-responses", "google-genai"]
        );
    }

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
