//! A saved connection's page, as the dashboard lays it out: crumbs, the head
//! with its actions, the facts grid, the tools table and the connection's calls.

use super::connection_actions::Operation;
use super::cx::{self, Cell, Chip, Column, TableRow, Tone};
use super::design::Design;
use super::shell::txt;
use super::state::Action;
use crate::{App, Message};
use iced::widget::{column, container, row, space, Column as Stack, Row};
use iced::{Border, Element, Fill};
use serde_json::Value;

const CRUMBS_SIZE: f32 = 11.0;
const CRUMBS_GAP: f32 = 10.0;
const HEAD_TITLE_SIZE: f32 = 20.0;
const HEAD_GAP: f32 = 12.0;
const HEAD_BADGE_GAP: f32 = 12.0;
const HEAD_MARGIN: f32 = 16.0;
const FACT_MIN: f32 = 210.0;
const FACT_GAP: f32 = 1.0;
const FACT_PADDING: [f32; 2] = [9.0, 12.0];
const FACT_LABEL_SIZE: f32 = 9.0;
const FACT_VALUE_GAP: f32 = 2.0;
const FACTS: usize = 5;
const TOOLS_MARGIN: f32 = 24.0;
const SMALL_SIZE: f32 = 11.0;
const LINE: f32 = 1.5;
/// Chromium's select padding, border and arrow beside the widest option.
const INLINE_SELECT_CHROME: f32 = 30.8;
const SETTINGS_NAV_WIDTH: f32 = 236.0;

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn tested(value: &Value) -> bool {
    value["tested_revision"]
        .as_u64()
        .is_some_and(|revision| value["revision"].as_u64() == Some(revision))
}

/// The page's content width inside the settings column.
pub fn available(app: &App) -> f32 {
    let pad = app.ui.design.padding("page-pad");
    super::sheet::page_width(app) - SETTINGS_NAV_WIDTH - pad.left - pad.right
}

/// A tool's classification and the policy that applies to it.
pub fn tool_policy<'a>(config: &'a Value, name: &str) -> (&'a str, Option<&'a str>, &'a str) {
    let rule = &config["rules"][name];
    let access = rule
        .get("access")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let chosen = rule.get("policy").and_then(Value::as_str);
    let effective = chosen.unwrap_or_else(|| {
        text(
            config,
            match access {
                "read" => "read_policy",
                "write" => "write_policy",
                _ => "unknown_policy",
            },
        )
    });
    (access, chosen, effective)
}

pub fn policy_tone(policy: &str) -> Tone {
    match policy {
        "allow" => Tone::Ok,
        "approve" => Tone::Pending,
        _ => Tone::Bad,
    }
}

fn small<'a>(d: Design, value: impl Into<String>) -> iced::widget::Text<'a> {
    txt(d, value.into(), SMALL_SIZE)
        .line_height(iced::widget::text::LineHeight::Relative(LINE))
        .color(d.color("muted"))
}

fn field<'a>(app: &'a App, key: &str) -> &'a str {
    app.ui
        .fields
        .get(key)
        .map(String::as_str)
        .unwrap_or_default()
}

fn set(key: String) -> impl Fn(String) -> Message {
    move |value| Message::Ui(Action::Field(key.clone(), value))
}

pub fn page<'a>(app: &'a App, id: u64, value: &'a Value) -> Element<'a, Message> {
    let d = app.ui.design;
    let config = &value["config"];
    let name = match text(config, "name") {
        "" => format!("Connection {id}"),
        name => name.to_owned(),
    };
    let width = available(app);
    let mut body = column![crumbs(d, &name), head(app, id, value, &name)];
    if let Some(banner) = super::connection_proposals::banner(app, id, value) {
        body = body.push(container(banner).padding(iced::Padding {
            bottom: HEAD_MARGIN,
            ..Default::default()
        }));
    }
    body = body.push(facts(app, value, width));
    for (key, tone) in [
        (format!("connection-action-error:{id}"), "red"),
        (format!("connection-action-message:{id}"), "muted"),
    ] {
        if let Some(line) = app.ui.fields.get(&key) {
            body = body.push(
                container(txt(d, line.clone(), d.px("base-font-size")).color(d.color(tone)))
                    .padding(iced::Padding {
                        top: HEAD_MARGIN,
                        ..Default::default()
                    }),
            );
        }
    }
    body.push(space::vertical().height(TOOLS_MARGIN))
        .push(tools(app, id, value, width))
        .push(cx::section_gap())
        .push(super::connection_calls::on_connection(app, id, width))
        .into()
}

fn crumbs<'a>(d: Design, name: &str) -> Element<'a, Message> {
    let font = d.font();
    container(row![
        super::controls::button(
            txt(d, "Connections", CRUMBS_SIZE)
                .font(font)
                .color(d.color("blue"))
        )
        .padding(0)
        .style(|_, _| iced::widget::button::Style::default())
        .on_press(Message::Ui(Action::Connection(
            super::connections::Edit::Back
        ))),
        txt(d, format!(" / {name}"), CRUMBS_SIZE)
            .font(font)
            .color(d.color("muted")),
    ])
    .padding(iced::Padding {
        bottom: CRUMBS_GAP,
        ..Default::default()
    })
    .into()
}

fn head<'a>(app: &'a App, id: u64, value: &'a Value, name: &str) -> Element<'a, Message> {
    let d = app.ui.design;
    let busy = app.connection_busy(id);
    let active = value["active"].as_bool().unwrap_or(false);
    let removed = !value["deleted_at"].is_null();
    let passed = tested(value);
    let openapi = value["config"]["kind"].as_str() == Some("openapi");
    let (state, tone) = if removed {
        ("removed", Tone::Muted)
    } else if active && passed {
        ("active", Tone::Ok)
    } else if active {
        ("active · unverified", Tone::Pending)
    } else {
        ("draft", Tone::Muted)
    };
    let mut line = row![
        txt(d, name.to_owned(), HEAD_TITLE_SIZE)
            .font(d.weight(iced::font::Weight::Bold))
            .line_height(iced::widget::text::LineHeight::Relative(LINE))
            .color(d.color("bright")),
        space::horizontal().width(HEAD_BADGE_GAP - HEAD_GAP),
        cx::badge(d, state, tone),
        cx::badge(d, if openapi { "REST" } else { "MCP" }, Tone::Info),
        space::horizontal(),
    ]
    .spacing(HEAD_GAP)
    .align_y(iced::Center);
    let link = app
        .controller_page_url(&format!("#/settings/connections/{id}"))
        .map(|url| Message::Ui(Action::Copy(url)));
    line = line.push(super::shell::btn(d, "Copy link", link, false));
    if !removed {
        let operate =
            |operation| (!busy).then(|| Message::Ui(Action::ConnectionOperation(id, operation)));
        line = line
            .push(super::shell::btn(
                d,
                "Test connection",
                operate(Operation::Test),
                false,
            ))
            .push(super::shell::btn(
                d,
                "Edit setup",
                Some(Message::Ui(Action::ConnectionEditor(
                    super::connection_editor::Edit::Open(Some(id)),
                ))),
                false,
            ));
        line = if active {
            line.push(super::forms::action_tone(
                app,
                "Disable",
                Action::ConnectionOperation(id, Operation::Active(false)),
                busy,
                super::forms::Tone::Danger,
            ))
        } else {
            let activation = if passed {
                Action::ConnectionOperation(id, Operation::Active(true))
            } else {
                Action::Overlay(super::state::Overlay::ConnectionConfirm(
                    id,
                    Operation::Active(true),
                ))
            };
            line.push(super::connection_editor::loud_button(
                d,
                "Activate",
                (!busy && (passed || openapi)).then(|| Message::Ui(activation)),
            ))
        };
        line = line.push(super::shell::btn_quiet_danger(
            d,
            "Remove",
            (!busy).then(|| {
                Message::Ui(Action::Overlay(super::state::Overlay::ConnectionConfirm(
                    id,
                    Operation::Remove,
                )))
            }),
        ));
    }
    container(line)
        .padding(iced::Padding {
            bottom: HEAD_MARGIN,
            ..Default::default()
        })
        .into()
}

/// `.cx-facts`: equal cells on a 1px hairline grid, any unfilled cells
/// showing the grid color.
fn facts<'a>(app: &'a App, value: &'a Value, width: f32) -> Element<'a, Message> {
    let d = app.ui.design;
    let config = &value["config"];
    let credentials = if value["credential_set"].as_bool().unwrap_or(false) {
        match value["credential_mode"].as_str() {
            Some("bearer") => "Stored · Bearer token".to_owned(),
            Some("api_key") => "Stored · API key header".to_owned(),
            Some("basic") => "Stored · Basic".to_owned(),
            Some("oauth") => "Stored · OAuth".to_owned(),
            _ => "Stored".to_owned(),
        }
    } else {
        "None needed".to_owned()
    };
    let last_tested = if tested(value) {
        format!("Revision {} · passed", value["revision"])
    } else if !value["tested_revision"].is_null() {
        "Changed since the last test".to_owned()
    } else {
        "Not tested".to_owned()
    };
    let creator = value["created_by_session"].as_u64();
    let created = match creator {
        Some(session) => format!("Session #{session}"),
        None => "A user".to_owned(),
    };
    let project = config["project_id"]
        .as_u64()
        .and_then(|id| app.projects.get(&id))
        .map(|project| project.name.clone())
        .unwrap_or_default();
    let entries = [
        ("Endpoint", text(config, "endpoint").to_owned()),
        ("Project", project),
        ("Credentials", credentials),
        ("Last tested", last_tested),
        ("Created by", created),
    ];
    let inner = width - 2.0;
    let columns = super::connection_editor::auto_fit(inner, FACT_MIN, FACT_GAP, FACTS);
    let cell_width = (inner - FACT_GAP * (columns as f32 - 1.0)) / columns as f32;
    let label_font = d.font();
    let size = d.px("base-font-size");
    let mut grid = Stack::new().spacing(FACT_GAP);
    for chunk in entries.chunks(columns) {
        let mut line = Row::new().spacing(FACT_GAP);
        for (label, value) in chunk {
            let fitted =
                super::ellipsis::fit(value, size, d.font(), cell_width - 2.0 * FACT_PADDING[1]);
            let link = (*label == "Created by").then_some(creator).flatten();
            line = line.push(
                container(column![
                    txt(d, d.label(label), FACT_LABEL_SIZE)
                        .font(label_font)
                        .line_height(iced::widget::text::LineHeight::Relative(LINE))
                        .color(d.color("muted")),
                    container({
                        let shown = txt(d, fitted, size)
                            .line_height(iced::widget::text::LineHeight::Relative(LINE))
                            .color(d.color(if link.is_some() { "blue" } else { "bright" }))
                            .wrapping(iced::widget::text::Wrapping::None);
                        let shown: Element<'_, Message> = match link {
                            Some(session) => iced::widget::mouse_area(shown)
                                .on_press(Message::Session(session))
                                .interaction(iced::mouse::Interaction::Pointer)
                                .into(),
                            None => shown.into(),
                        };
                        shown
                    })
                    .padding(iced::Padding {
                        top: FACT_VALUE_GAP,
                        ..Default::default()
                    }),
                ])
                .padding(FACT_PADDING)
                .width(Fill)
                .style(move |_| d.surface("panel")),
            );
        }
        for _ in chunk.len()..columns {
            line = line.push(space::horizontal().width(Fill));
        }
        grid = grid.push(line);
    }
    container(grid)
        .padding(1)
        .width(Fill)
        .clip(true)
        .style(move |_| container::Style {
            background: Some(d.color("line-soft").into()),
            border: Border {
                color: d.color("line"),
                width: 1.0,
                radius: d.px("radius-block").into(),
            },
            ..Default::default()
        })
        .into()
}

fn tools<'a>(app: &'a App, id: u64, value: &'a Value, width: f32) -> Element<'a, Message> {
    let d = app.ui.design;
    let config = &value["config"];
    let all: Vec<&Value> = value["tools"].as_array().into_iter().flatten().collect();
    let query_key = format!("connection-tools:{id}:query");
    let filter_key = format!("connection-tools:{id}:filter");
    let page_key = format!("connection-tools:{id}:page");
    let size_key = format!("connection-tools:{id}:size");
    let query = field(app, &query_key).trim().to_lowercase();
    let filter = match field(app, &filter_key) {
        "" => "all",
        filter => filter,
    };
    let mut counts = [0usize; 5];
    for tool in &all {
        let (access, _, effective) = tool_policy(config, text(tool, "name"));
        counts[0] += 1;
        match effective {
            "allow" => counts[1] += 1,
            "approve" => counts[2] += 1,
            _ => counts[3] += 1,
        }
        if access == "unknown" {
            counts[4] += 1;
        }
    }
    let shown: Vec<&Value> = all
        .iter()
        .copied()
        .filter(|tool| {
            let (access, _, effective) = tool_policy(config, text(tool, "name"));
            let kept = match filter {
                "all" => true,
                "unknown" => access == "unknown",
                policy => effective == policy,
            };
            kept && format!("{} {}", text(tool, "name"), text(tool, "description"))
                .to_lowercase()
                .contains(&query)
        })
        .collect();
    let size = field(app, &size_key).parse().unwrap_or(cx::PAGE_SIZES[0]);
    let pages = shown.len().div_ceil(size).max(1);
    let page = field(app, &page_key)
        .parse::<usize>()
        .unwrap_or_default()
        .min(pages - 1);
    let chip = |label, count, id: &'static str| Chip {
        label,
        count: Some(count),
        pressed: filter == id,
        on_press: Message::Ui(Action::Field(filter_key.clone(), id.into())),
    };
    let chips = cx::chips(
        d,
        vec![
            chip("All", counts[0], "all"),
            chip("Allow", counts[1], "allow"),
            chip("Approve", counts[2], "approve"),
            chip("Deny", counts[3], "deny"),
            chip("Unclassified", counts[4], "unknown"),
        ],
    );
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
            ("", "use default"),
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
    let select_width = |longest: &str| {
        super::ellipsis::width(longest, SMALL_SIZE, d.font()) + INLINE_SELECT_CHROME
    };
    let rows = shown
        .iter()
        .skip(page * size)
        .take(size)
        .map(|tool| {
            let name = text(tool, "name").to_owned();
            let (access, chosen, effective) = tool_policy(config, &name);
            let summary = match (
                text(tool, "description"),
                tool.get("operation").filter(|value| !value.is_null()),
            ) {
                ("", Some(operation)) => format!(
                    "{} {}",
                    text(operation, "method").to_uppercase(),
                    text(operation, "path")
                ),
                (description, _) => description.to_owned(),
            };
            let classify = {
                let name = name.clone();
                let chosen = chosen.map(str::to_owned);
                move |access: String| {
                    Message::Ui(Action::Connection(super::connections::Edit::Rule(
                        id,
                        name.clone(),
                        access,
                        chosen.clone(),
                    )))
                }
            };
            let choose = {
                let name = name.clone();
                let access = access.to_owned();
                move |policy: String| {
                    Message::Ui(Action::Connection(super::connections::Edit::Rule(
                        id,
                        name.clone(),
                        access.clone(),
                        (!policy.is_empty()).then_some(policy),
                    )))
                }
            };
            TableRow {
                cells: vec![
                    Cell::Name(name.clone()),
                    Cell::Clipped {
                        value: summary,
                        tone: "muted",
                        max: f32::INFINITY,
                    },
                    Cell::Widget {
                        element: cx::inline_select(
                            d,
                            access_choices(),
                            access,
                            select_width("unknown"),
                            classify,
                        ),
                        width: select_width("unknown"),
                    },
                    Cell::Widget {
                        element: cx::inline_select(
                            d,
                            override_choices(),
                            chosen.unwrap_or_default(),
                            select_width("use default"),
                            choose,
                        ),
                        width: select_width("use default"),
                    },
                    Cell::Badges(vec![(effective.to_owned(), policy_tone(effective))]),
                ],
                on_press: None,
            }
        })
        .collect();
    let defaults = format!(
        "Defaults: reads {} · writes {} · unclassified {}",
        text(config, "read_policy"),
        text(config, "write_policy"),
        text(config, "unknown_policy")
    );
    let count = format!(
        "{} {}",
        all.len(),
        if all.len() == 1 { "tool" } else { "tools" }
    );
    let edit_defaults = super::shell::btn(
        d,
        "Edit defaults",
        Some(Message::Ui(Action::ConnectionEditor(
            super::connection_editor::Edit::OpenAt(Some(id), "policy".into()),
        ))),
        false,
    );
    let pager = cx::pager(d, shown.len(), size, page, set(size_key), move |page| {
        Message::Ui(Action::Field(page_key.clone(), page.to_string()))
    });
    column![
        cx::section_head_with(
            d,
            "Tools and policy",
            count,
            vec![small(d, defaults).into(), edit_defaults]
        ),
        cx::filter_row(
            d,
            "Filter tools by name or description",
            field(app, &query_key),
            Box::new(set(query_key.clone())),
            chips,
        ),
        cx::table(
            d,
            &[
                Column {
                    label: "Tool",
                    right: false
                },
                Column {
                    label: "Description",
                    right: false
                },
                Column {
                    label: "Classification",
                    right: false
                },
                Column {
                    label: "Override",
                    right: false
                },
                Column {
                    label: "Effective",
                    right: false
                },
            ],
            rows,
            if all.is_empty() {
                "No tools discovered yet. Test the connection to discover its tools."
            } else {
                "No tools match."
            },
            width,
            Some(pager),
        ),
    ]
    .into()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn a_rule_policy_overrides_the_default_for_its_classification() {
        let config = json!({"read_policy":"allow","write_policy":"approve","unknown_policy":"deny",
            "rules":{"get":{"access":"read"},"put":{"access":"write","policy":"allow"}}});
        assert_eq!(super::tool_policy(&config, "get"), ("read", None, "allow"));
        assert_eq!(
            super::tool_policy(&config, "put"),
            ("write", Some("allow"), "allow")
        );
        assert_eq!(
            super::tool_policy(&config, "other"),
            ("unknown", None, "deny")
        );
    }
}
