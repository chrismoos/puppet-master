use super::controls::button;
use super::{
    catalog::{Edit, Editor, Entity, Field, Mode},
    design, forms,
    shell::txt,
    spawn::Choice,
    state::Action,
};
use crate::{App, Message};
use iced::{
    widget::{column, container, row, scrollable, space},
    Border, Element, Fill,
};
use pm_protocol::domain::{AgentKind, PermissionMode};

fn action(edit: Edit) -> Action {
    Action::Catalog(edit)
}
fn control<'a>(
    app: &App,
    label: impl Into<String>,
    edit: Edit,
    busy: bool,
) -> Element<'a, Message> {
    let tone = match edit {
        Edit::Save | Edit::Open(Entity::NewBucket | Entity::NewProject) => forms::Tone::Primary,
        Edit::Delete => forms::Tone::Danger,
        _ => forms::Tone::Normal,
    };
    forms::action_tone(
        app,
        label.into(),
        action(edit),
        busy || app.ui.catalog.busy(),
        tone,
    )
}
fn choice(id: impl ToString, label: impl Into<String>) -> Choice {
    Choice {
        id: id.to_string(),
        label: label.into(),
    }
}
fn worker(app: &App, id: u64) -> String {
    app.data
        .workers
        .get(&id)
        .map(|w| {
            if id == 0 {
                format!("{} (local)", w.name)
            } else {
                w.name.clone()
            }
        })
        .unwrap_or_else(|| {
            if id == 0 {
                "local (disabled)".into()
            } else {
                format!("worker {id} (unavailable)")
            }
        })
}
fn profile(app: &App, id: Option<u64>) -> String {
    id.map(|id| {
        app.data
            .models
            .get(&id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| format!("profile {id} (unavailable)"))
    })
    .unwrap_or_else(|| "Agent account".into())
}
/// `.set-main .catalogs .set-page-head` margin below the head.
const CATALOG_HEAD_GAP: f32 = 14.0;
/// The settings navigation column beside the page.
const SETTINGS_NAV_WIDTH: f32 = 236.0;
/// `.catalogs.has-drawer`: the editor drawer and its gap.
const DRAWER_GAP: f32 = 22.0;
const DRAWER_WIDTH: f32 = 360.0;

/// The adapter's display name, as the dashboard's agent labels read.
fn agent_label(agent: Option<AgentKind>) -> &'static str {
    match agent {
        Some(AgentKind::Codex) => "Codex",
        Some(AgentKind::Gemini) => "Gemini",
        Some(AgentKind::OpenCode) => "OpenCode",
        Some(AgentKind::Antigravity) => "Antigravity",
        Some(AgentKind::Grok) => "Grok Build",
        _ => "Claude",
    }
}

pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let catalog = &app.ui.catalog;
    let buckets = catalog.mode == Mode::Buckets;
    let noun = if buckets { "bucket" } else { "project" };
    let mut main = column![
        row![
            super::settings::heading(
                app,
                "Projects",
                "Buckets group projects and carry the defaults each project inherits."
            ),
            super::shell::btn_lg(
                d,
                &format!("New {noun}"),
                (!(!buckets && app.buckets.is_empty()) && !catalog.busy()).then(|| {
                    Message::Ui(action(Edit::Open(if buckets {
                        Entity::NewBucket
                    } else {
                        Entity::NewProject
                    })))
                }),
                true
            )
        ]
        .spacing(20)
        .align_y(iced::Alignment::End)
        .padding(iced::Padding {
            bottom: CATALOG_HEAD_GAP,
            ..Default::default()
        }),
        super::catalog_table::tabs(
            d,
            [
                (
                    "Buckets",
                    app.buckets.len(),
                    buckets,
                    Message::Ui(action(Edit::Mode(Mode::Buckets)))
                ),
                (
                    "Projects",
                    app.projects.len(),
                    !buckets,
                    Message::Ui(action(Edit::Mode(Mode::Projects)))
                ),
            ]
        ),
        super::catalog_table::search(d, &format!("Search {noun}s"), &catalog.query, |v| {
            Message::Ui(action(Edit::Query(v)))
        }),
    ]
    .width(Fill);
    if !catalog.error.is_empty() {
        main = main.push(txt(d, &catalog.error, 12.0).color(d.color("red")));
    }
    use super::catalog_table::{Cell, TableRow};
    let headers: [&str; 7] = if buckets {
        [
            "Bucket",
            "Projects",
            "Default Agent",
            "Model Profile",
            "Default Worker",
            "Allowed",
            "",
        ]
    } else {
        [
            "Project",
            "Bucket",
            "Default Agent",
            "Model Profile",
            "Default Worker",
            "Allowed",
            "",
        ]
    };
    let mut table: Vec<TableRow> = Vec::new();
    let selected_entity = catalog.editor.as_ref().map(|editor| editor.entity);
    let workers_label =
        |count: usize| format!("{count} Worker{}", if count == 1 { "" } else { "s" });
    let needle = catalog.query.trim().to_lowercase();
    let mut count = 0;
    if buckets {
        let mut values: Vec<_> = app
            .buckets
            .values()
            .filter(|v| v.name.to_lowercase().contains(&needle))
            .collect();
        values.sort_by(|a, b| {
            a.position
                .cmp(&b.position)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        for bucket in values {
            count += 1;
            let projects = app
                .projects
                .values()
                .filter(|p| p.bucket_id == bucket.id)
                .count();
            let entity = Entity::Bucket(bucket.id);
            table.push(TableRow {
                selected: selected_entity == Some(entity),
                cells: vec![
                    Cell::Name {
                        title: bucket.name.clone(),
                        sub: Some(
                            if bucket.is_default {
                                "Default bucket"
                            } else {
                                "Bucket"
                            }
                            .into(),
                        ),
                        message: Message::Ui(action(Edit::Open(entity))),
                    },
                    Cell::Text {
                        value: projects.to_string(),
                        inherited: false,
                    },
                    Cell::Text {
                        value: agent_label(bucket.default_agent).into(),
                        inherited: false,
                    },
                    Cell::Text {
                        value: profile(app, bucket.model_profile_id),
                        inherited: false,
                    },
                    Cell::Text {
                        value: worker(app, bucket.default_worker_id),
                        inherited: false,
                    },
                    Cell::Pill {
                        value: workers_label(bucket.allowed_worker_ids.len()),
                        info: false,
                    },
                    Cell::Open {
                        message: Message::Ui(action(Edit::Open(entity))),
                    },
                ],
            });
        }
    } else {
        let mut values: Vec<_> = app
            .projects
            .values()
            .filter(|v| {
                format!(
                    "{} {} {}",
                    v.name,
                    v.path,
                    app.buckets
                        .get(&v.bucket_id)
                        .map(|b| b.name.as_str())
                        .unwrap_or("")
                )
                .to_lowercase()
                .contains(&needle)
            })
            .collect();
        values.sort_by_cached_key(|v| v.name.to_lowercase());
        for project in values {
            count += 1;
            let bucket = app.buckets.get(&project.bucket_id);
            let entity = Entity::Project(project.id);
            table.push(TableRow {
                selected: selected_entity == Some(entity),
                cells: vec![
                    Cell::Name {
                        title: project.name.clone(),
                        sub: (!project.path.is_empty()).then(|| project.path.clone()),
                        message: Message::Ui(action(Edit::Open(entity))),
                    },
                    Cell::Pill {
                        value: bucket.map_or_else(|| "Unavailable".into(), |b| b.name.clone()),
                        info: true,
                    },
                    Cell::Text {
                        value: agent_label(
                            project
                                .default_agent
                                .or(bucket.and_then(|b| b.default_agent)),
                        )
                        .into(),
                        inherited: project.default_agent.is_none(),
                    },
                    Cell::Text {
                        value: profile(
                            app,
                            project
                                .model_profile_id
                                .or(bucket.and_then(|b| b.model_profile_id)),
                        ),
                        inherited: project.model_profile_id.is_none(),
                    },
                    Cell::Text {
                        value: worker(
                            app,
                            project.worker_id.unwrap_or_else(|| {
                                bucket.map(|b| b.default_worker_id).unwrap_or(0)
                            }),
                        ),
                        inherited: project.worker_id.is_none(),
                    },
                    Cell::Pill {
                        value: workers_label(project.allowed_worker_ids.len()),
                        info: false,
                    },
                    Cell::Open {
                        message: Message::Ui(action(Edit::Open(entity))),
                    },
                ],
            });
        }
    }
    if count == 0 {
        main = main
            .push(txt(
                d,
                if needle.is_empty() {
                    format!("No {noun}s yet")
                } else {
                    format!("No matching {noun}s")
                },
                16.0,
            ))
            .push(txt(
                d,
                if needle.is_empty() {
                    format!("Create a {noun} to get started.")
                } else {
                    "Try a different search.".into()
                },
                13.0,
            ));
    } else {
        let pad = d.padding("page-pad");
        let page_width = super::sheet::page_width(app) - SETTINGS_NAV_WIDTH - pad.left - pad.right;
        let available = if catalog.editor.is_some() {
            page_width - DRAWER_GAP - DRAWER_WIDTH
        } else {
            page_width
        };
        main = main.push(super::catalog_table::table(d, &headers, table, available));
    }
    if let Some(editor) = &catalog.editor {
        row![main, editor_view(app, editor)]
            .spacing(DRAWER_GAP)
            .align_y(iced::Alignment::Start)
            .into()
    } else {
        main.into()
    }
}
const DRAWER_PADDING: f32 = 20.0;
const DRAWER_RADIUS: f32 = 6.0;
/// `.catalog-drawer` stops 150px short of the window's height.
const DRAWER_HEIGHT_INSET: f32 = 150.0;
const OVERLINE_SIZE: f32 = 10.0;
const OVERLINE_GAP: f32 = 4.0;
const TITLE_SIZE: f32 = 18.0;
const TITLE_GAP: f32 = 4.0;
const INTRO_SIZE: f32 = 12.0;
const CLOSE_SIZE: f32 = 28.0;
const CLOSE_GLYPH: f32 = 20.0;
const FIELD_GAP: f32 = 16.0;
const FIELD_LABEL_SIZE: f32 = 11.0;
const FIELD_LABEL_GAP: f32 = 5.0;
const READONLY_GAP: f32 = 14.0;
const READONLY_PADDING: f32 = 8.0;
const READONLY_LABEL_SIZE: f32 = 10.0;
const NOTE_SIZE: f32 = 10.5;
const CHECK_ROW_HEIGHT: f32 = 34.0;
const CHECK_ROW_PADDING: [f32; 2] = [7.0, 4.0];
const CHECK_GAP: f32 = 8.0;
const CHECK_STATUS_SIZE: f32 = 10.0;
const DANGER_GAP: f32 = 20.0;
const DANGER_PADDING: f32 = 12.0;
const DANGER_RADIUS: f32 = 5.0;
const ACTIONS_PADDING: [f32; 2] = [13.0, 20.0];
/// A `legend`'s default inline padding.
const LEGEND_INSET: f32 = 2.0;
/// A checkbox's default left and right margins.
const CHECKBOX_MARGIN: [f32; 2] = [4.0, 3.0];

/// `.catalog-field`: an 11px slate label above a full-width control.
fn drawer_field<'a>(
    d: design::Design,
    label: &str,
    control: impl Into<Element<'a, Message>>,
) -> iced::widget::Column<'a, Message> {
    column![
        txt(d, label.to_owned(), FIELD_LABEL_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(1.5))
            .color(d.color("slate")),
        control.into(),
    ]
    .spacing(FIELD_LABEL_GAP)
}

fn spaced<'a>(element: impl Into<Element<'a, Message>>, top: f32) -> Element<'a, Message> {
    container(element)
        .padding(iced::Padding {
            top,
            ..Default::default()
        })
        .width(Fill)
        .into()
}

fn note<'a>(d: design::Design, text: impl Into<String>, color: &str) -> Element<'a, Message> {
    txt(d, text.into(), NOTE_SIZE)
        .line_height(iced::widget::text::LineHeight::Relative(1.45))
        .color(d.color(color))
        .into()
}

/// `.catalog-readonly`: a small label over a value, ruled underneath.
fn readonly<'a>(d: design::Design, label: &str, value: String) -> Element<'a, Message> {
    let block = column![
        txt(d, label.to_owned(), READONLY_LABEL_SIZE)
            .line_height(iced::widget::text::LineHeight::Relative(1.5))
            .color(d.color("muted")),
        txt(d, value, d.px("base-font-size"))
            .font(d.weight(iced::font::Weight::Medium))
            .line_height(iced::widget::text::LineHeight::Relative(1.5))
            .color(d.color("text")),
    ]
    .spacing(2);
    spaced(
        column![
            container(block).padding([READONLY_PADDING, 0.0]),
            container(space::horizontal())
                .width(Fill)
                .height(1)
                .style(move |_| d.surface("line-soft")),
        ],
        READONLY_GAP,
    )
}

/// A ruled row inside a `.catalog-fieldset`.
fn fieldset_row<'a>(
    d: design::Design,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    column![
        container(space::horizontal())
            .width(Fill)
            .height(1)
            .style(move |_| d.surface("line-soft")),
        container(content).padding(CHECK_ROW_PADDING).width(Fill),
    ]
    .into()
}

/// A `.catalog-fieldset`: a slate legend above ruled rows.
fn fieldset<'a>(
    d: design::Design,
    legend: &str,
    rows: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    spaced(
        column![
            container(
                txt(d, legend.to_owned(), FIELD_LABEL_SIZE)
                    .line_height(iced::widget::text::LineHeight::Relative(1.5))
                    .color(d.color("slate")),
            )
            .padding(iced::Padding {
                bottom: FIELD_LABEL_GAP,
                left: LEGEND_INSET,
                right: LEGEND_INSET,
                ..Default::default()
            }),
            iced::widget::Column::with_children(rows),
        ],
        FIELD_GAP,
    )
}

fn drawer_select<'a>(
    app: &App,
    values: Vec<Choice>,
    selected: &str,
    field: Field,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let selected = values.iter().find(|v| v.id == selected).cloned();
    super::kit::native_select(
        super::select::pick_list(values, selected, move |v| {
            Message::Ui(action(Edit::Field(field.clone(), v.id)))
        })
        .width(Fill)
        .font(d.font())
        .text_size(d.px("base-font-size"))
        .text_line_height(iced::widget::text::LineHeight::Absolute(19.0.into()))
        .padding(design::inside_border(design::FIELD_PADDING, 1.0))
        .style(design::field_select)
        .menu_style(design::menu),
        d,
    )
}

fn drawer_input<'a>(app: &'a App, value: &str, field: Field) -> Element<'a, Message> {
    let d = app.ui.design;
    super::field_ring::field_ring(
        super::controls::input("", value)
            .font(d.font())
            .size(d.px("base-font-size"))
            .line_height(iced::widget::text::LineHeight::Relative(design::FIELD_LINE))
            .padding(design::inside_border(design::FIELD_PADDING, 1.0))
            .style(design::field_input)
            .width(Fill)
            .on_input(move |value| Message::Ui(action(Edit::Field(field.clone(), value)))),
    )
    .into()
}

fn directory_input<'a>(app: &'a App, value: &str, field: Field) -> Element<'a, Message> {
    let editor = app.ui.catalog.editor.as_ref();
    let (target, worker, placeholder) = match field {
        Field::WorkerPath(id) => (
            super::directories::Target::CatalogWorker(id),
            id,
            editor.map(|e| e.path.as_str()).unwrap_or(""),
        ),
        _ => (
            super::directories::Target::CatalogPath,
            editor
                .and_then(|e| {
                    e.worker
                        .or_else(|| app.buckets.get(&e.bucket).map(|b| b.default_worker_id))
                })
                .unwrap_or(0),
            "",
        ),
    };
    super::directories::view(app, target, worker, value, placeholder)
}

fn editor_view<'a>(app: &'a App, e: &'a Editor) -> Element<'a, Message> {
    let d = app.ui.design;
    let bucket = e.entity.bucket();
    let creating = e.entity.creating();
    let noun = if bucket { "bucket" } else { "project" };
    let parent = app.buckets.get(&e.bucket);
    let overline = txt(
        d,
        if creating {
            format!("NEW {}", noun.to_uppercase())
        } else {
            format!("EDIT {}", noun.to_uppercase())
        },
        OVERLINE_SIZE,
    )
    .font(d.weight(iced::font::Weight::Bold))
    .line_height(iced::widget::text::LineHeight::Relative(1.5))
    .color(d.color(if bucket { "supervisor-text" } else { "blue" }));
    let close = button(
        container(
            txt(d, "×", CLOSE_GLYPH).line_height(iced::widget::text::LineHeight::Relative(1.0)),
        )
        .center(Fill),
    )
    .width(CLOSE_SIZE)
    .height(CLOSE_SIZE)
    .padding(0)
    .style(|theme, _| iced::widget::button::Style {
        text_color: design::Design::of(theme).color("muted"),
        ..Default::default()
    })
    .on_press(Message::Ui(action(Edit::Close)));
    let title = if creating {
        format!("Create {noun}")
    } else {
        e.name.clone()
    };
    let mut body = column![row![
        column![
            container(overline).padding(iced::Padding {
                bottom: OVERLINE_GAP,
                ..Default::default()
            }),
            container(
                txt(d, title, TITLE_SIZE)
                    .font(d.weight(iced::font::Weight::Bold))
                    .line_height(iced::widget::text::LineHeight::Relative(1.3))
                    .color(d.color("bright"))
            )
            .padding(iced::Padding {
                bottom: TITLE_GAP,
                ..Default::default()
            }),
        ]
        .width(Fill),
        close
    ]];
    if !creating {
        let intro = if bucket {
            "Controls the defaults available to projects in this bucket.".to_owned()
        } else {
            format!(
                "{} · Configure where sessions run.",
                parent.map(|b| b.name.as_str()).unwrap_or("Unavailable")
            )
        };
        body = body.push(
            container(txt(d, intro, INTRO_SIZE).color(d.color("muted"))).padding(iced::Padding {
                top: TITLE_GAP,
                ..Default::default()
            }),
        );
        body = body.push(readonly(d, "Name", e.name.clone()));
    } else {
        body = body.push(spaced(
            drawer_field(d, "Name", drawer_input(app, &e.name, Field::Name)),
            FIELD_GAP,
        ));
    }
    if !bucket {
        if creating {
            body = body.push(spaced(
                drawer_field(
                    d,
                    "Bucket",
                    drawer_select(
                        app,
                        app.buckets
                            .values()
                            .map(|b| choice(b.id, &b.name))
                            .collect(),
                        &e.bucket.to_string(),
                        Field::Bucket,
                    ),
                ),
                FIELD_GAP,
            ));
        } else {
            body = body.push(readonly(
                d,
                "Bucket",
                parent
                    .map(|b| b.name.clone())
                    .unwrap_or_else(|| "Unavailable".into()),
            ));
        }
        body = body.push(spaced(
            drawer_field(
                d,
                "Absolute path",
                directory_input(app, &e.path, Field::Path),
            ),
            FIELD_GAP,
        ));
    }
    if bucket && !creating {
        body = body.push(spaced(super::bucket_icons::editor(app, e), FIELD_GAP));
        let is_default = match e.entity {
            Entity::Bucket(id) => app.buckets.get(&id).is_some_and(|b| b.is_default),
            _ => false,
        };
        body = body.push(spaced(
            control(
                app,
                if is_default {
                    "Current default bucket"
                } else {
                    "Make default bucket"
                },
                Edit::MakeDefault,
                is_default,
            ),
            FIELD_GAP,
        ));
    }
    if bucket && creating {
        body = body.push(spaced(
            super::controls::checkbox(e.is_default)
                .label("Make this the default bucket")
                .on_toggle(|v| Message::Ui(action(Edit::NewDefault(v)))),
            FIELD_GAP,
        ));
    }
    let mut workers: std::collections::BTreeSet<_> = app.data.workers.keys().copied().collect();
    workers.extend(e.allowed.iter().copied());
    let worker_rows = workers
        .into_iter()
        .map(|id| {
            let available = app.data.workers.get(&id);
            let status = available
                .map(|w| if w.online { "online" } else { "offline" })
                .unwrap_or("unavailable");
            fieldset_row(
                d,
                container(
                    row![
                        container(
                            super::controls::checkbox(e.allowed.contains(&id))
                                .size(13.0)
                                .on_toggle_maybe(
                                    (available.is_some() && !app.ui.catalog.busy()).then_some(
                                        move |checked| Message::Ui(action(Edit::Allowed(
                                            id, checked
                                        )))
                                    ),
                                )
                        )
                        .padding(iced::Padding {
                            left: CHECKBOX_MARGIN[0],
                            right: CHECKBOX_MARGIN[1],
                            ..Default::default()
                        }),
                        txt(d, worker(app, id), d.px("base-font-size"))
                            .color(d.color("text"))
                            .width(Fill),
                        txt(d, status, CHECK_STATUS_SIZE).color(d.color("muted")),
                    ]
                    .spacing(CHECK_GAP)
                    .align_y(iced::Center),
                )
                .height(CHECK_ROW_HEIGHT - 2.0 * CHECK_ROW_PADDING[0] - 1.0)
                .align_y(iced::Center),
            )
        })
        .collect();
    body = body.push(fieldset(
        d,
        if bucket {
            "Workers projects may use"
        } else {
            "Allowed Workers"
        },
        worker_rows,
    ));
    if !bucket && !creating {
        let rows = e
            .allowed
            .iter()
            .map(|id| {
                let value = e.worker_paths.get(id).map(String::as_str).unwrap_or("");
                fieldset_row(
                    d,
                    column![
                        row![
                            txt(d, worker(app, *id), d.px("base-font-size"))
                                .color(d.color("text"))
                                .width(Fill),
                            txt(
                                d,
                                if value.trim().is_empty() {
                                    "Inherits project path"
                                } else {
                                    "Explicit path"
                                },
                                CHECK_STATUS_SIZE
                            )
                            .color(d.color("muted")),
                        ]
                        .spacing(CHECK_GAP)
                        .align_y(iced::alignment::Vertical::Bottom),
                        directory_input(app, value, Field::WorkerPath(*id)),
                    ]
                    .spacing(4),
                )
            })
            .collect();
        body = body.push(fieldset(d, "Worker paths", rows));
    }
    let mut hosts = vec![];
    if !bucket && parent.is_some_and(|b| e.allowed.contains(&b.default_worker_id)) {
        hosts.push(choice("", format!("Inherit {}", parent.unwrap().name)));
    }
    hosts.extend(e.allowed.iter().map(|id| choice(id, worker(app, *id))));
    body = body.push(spaced(
        drawer_field(
            d,
            "Default Worker",
            drawer_select(
                app,
                hosts,
                &e.worker.map(|v| v.to_string()).unwrap_or_default(),
                Field::Worker,
            ),
        ),
        FIELD_GAP,
    ));
    if bucket && !creating {
        let dropped: Vec<_> = app
            .projects
            .values()
            .filter(|p| {
                p.bucket_id == e.bucket
                    && (p.worker_id.is_some_and(|id| !e.allowed.contains(&id))
                        || p.allowed_worker_ids
                            .iter()
                            .any(|id| !e.allowed.contains(id)))
            })
            .collect();
        if !dropped.is_empty() {
            let mut replacements = vec![choice(
                "",
                format!("Default Worker ({})", worker(app, e.worker.unwrap_or(0))),
            )];
            replacements.extend(e.allowed.iter().map(|id| choice(id, worker(app, *id))));
            body = body.push(spaced(
                drawer_field(
                    d,
                    "Move affected projects to",
                    drawer_select(
                        app,
                        replacements,
                        &e.replacement.map(|v| v.to_string()).unwrap_or_default(),
                        Field::Replacement,
                    ),
                )
                .push(note(
                    d,
                    format!(
                        "{} project{} still use{} a Worker you removed: {}.",
                        dropped.len(),
                        if dropped.len() == 1 { "" } else { "s" },
                        if dropped.len() == 1 { "s" } else { "" },
                        dropped
                            .iter()
                            .map(|p| p.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    "muted",
                )),
                FIELD_GAP,
            ));
        }
    }
    let inherited_agent = parent
        .and_then(|b| b.default_agent)
        .map_or("Claude", agent_label_kind);
    let mut agents = vec![choice(
        "",
        if bucket {
            "System default (Claude)".to_owned()
        } else {
            format!(
                "Inherit {} ({inherited_agent})",
                parent.map(|b| b.name.as_str()).unwrap_or("bucket")
            )
        },
    )];
    agents.extend(
        [
            (AgentKind::ClaudeCode, "Claude"),
            (AgentKind::Codex, "Codex"),
            (AgentKind::Gemini, "Gemini"),
            (AgentKind::OpenCode, "OpenCode"),
            (AgentKind::Antigravity, "Antigravity"),
            (AgentKind::Grok, "Grok Build"),
        ]
        .into_iter()
        .map(|(kind, label)| choice(kind.as_str(), label)),
    );
    body = body.push(spaced(
        drawer_field(
            d,
            "Default Agent",
            drawer_select(
                app,
                agents,
                e.agent.map(|a| a.as_str()).unwrap_or(""),
                Field::Agent,
            ),
        ),
        FIELD_GAP,
    ));
    if !creating {
        let mut permissions = vec![];
        if !bucket {
            let inherited = parent
                .map(|b| b.permission_mode)
                .filter(|mode| *mode != PermissionMode::Inherit)
                .unwrap_or(PermissionMode::Default);
            permissions.push(choice(
                "inherit",
                format!(
                    "Inherit {} ({})",
                    parent.map(|b| b.name.as_str()).unwrap_or("bucket"),
                    inherited.as_str()
                ),
            ));
        }
        permissions.extend(
            [
                PermissionMode::Default,
                PermissionMode::Auto,
                PermissionMode::Bypass,
            ]
            .map(|v| choice(v.as_str(), v.as_str())),
        );
        let mut permission = drawer_field(
            d,
            "Permission mode",
            drawer_select(app, permissions, e.permission.as_str(), Field::Permission),
        );
        if e.permission == PermissionMode::Bypass {
            permission =
                permission.push(note(d, "Sessions here skip every permission check.", "red"));
        } else if bucket {
            permission = permission.push(note(
                d,
                "Projects and spawns inherit this unless they set their own.",
                "muted",
            ));
        }
        body = body.push(spaced(permission, FIELD_GAP));
        let inherited_profile = parent
            .and_then(|b| b.model_profile_id)
            .and_then(|id| app.data.models.get(&id))
            .map_or("Agent account".to_owned(), |p| p.name.clone());
        let mut profiles = vec![choice(
            "",
            if bucket {
                "Agent account (no profile)".to_owned()
            } else {
                format!(
                    "Inherit {} ({inherited_profile})",
                    parent.map(|b| b.name.as_str()).unwrap_or("bucket")
                )
            },
        )];
        profiles.extend(app.data.models.values().map(|p| {
            let agents = super::models::covered_agents(p, &app.data.agent_dialects);
            let coverage = if agents.is_empty() {
                "covers no agent".into()
            } else {
                format!(
                    "covers {}",
                    agents
                        .iter()
                        .map(|a| agent_label_kind(*a))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            choice(p.id, format!("{} — {coverage}", p.name))
        }));
        body = body.push(spaced(
            drawer_field(
                d,
                "Model Profile",
                drawer_select(
                    app,
                    profiles,
                    &e.profile.map(|v| v.to_string()).unwrap_or_default(),
                    Field::Profile,
                ),
            ),
            FIELD_GAP,
        ));
        let danger_text = column![
            txt(d, format!("Delete {noun}"), d.px("base-font-size"))
                .font(d.weight(iced::font::Weight::Bold))
                .color(d.color_or("danger-text", "red")),
            txt(
                d,
                if bucket {
                    "Projects must be removed first."
                } else {
                    "Running sessions prevent deletion."
                },
                d.px("base-font-size"),
            )
            .color(d.color("muted")),
        ];
        let danger_action: Element<'_, Message> = if e.confirm_delete {
            row![
                txt(d, "Delete permanently?", d.px("base-font-size"))
                    .color(d.color("red"))
                    .width(Fill),
                super::shell::btn(
                    d,
                    "Keep",
                    Some(Message::Ui(action(Edit::CancelDelete))),
                    false
                ),
                super::forms::action_tone(
                    app,
                    "Confirm delete",
                    action(Edit::Delete),
                    app.ui.catalog.busy(),
                    forms::Tone::Danger
                ),
            ]
            .spacing(7)
            .align_y(iced::Center)
            .into()
        } else {
            super::forms::action_tone(
                app,
                "Delete…",
                action(Edit::Delete),
                false,
                forms::Tone::Danger,
            )
        };
        body = body.push(spaced(
            container(column![danger_text, danger_action].spacing(8))
                .padding(DANGER_PADDING)
                .width(Fill)
                .style(move |_| container::Style {
                    border: Border {
                        color: design::mix(d.color("red"), 30.0),
                        width: 1.0,
                        radius: DANGER_RADIUS.into(),
                    },
                    ..Default::default()
                }),
            DANGER_GAP,
        ));
    }
    if !app.ui.catalog.error.is_empty() {
        body = body.push(spaced(
            txt(d, &app.ui.catalog.error, 12.0).color(d.color("red")),
            FIELD_GAP,
        ));
    }
    let busy = app.ui.catalog.busy();
    let actions = container(
        row![
            space::horizontal(),
            super::shell::btn(d, "Cancel", Some(Message::Ui(action(Edit::Close))), false),
            super::shell::btn(
                d,
                if busy {
                    "Saving…"
                } else if creating {
                    if bucket {
                        "Create bucket"
                    } else {
                        "Create project"
                    }
                } else {
                    "Save changes"
                },
                (!busy).then(|| Message::Ui(action(Edit::Save))),
                true,
            ),
        ]
        .spacing(8),
    )
    .padding(ACTIONS_PADDING)
    .width(Fill);
    let max_height = (app.ui.viewport.height - DRAWER_HEIGHT_INSET).max(0.0);
    let footer_height = 2.0 * ACTIONS_PADDING[0]
        + d.px("btn-size") * 1.5
        + 2.0 * (d.padding("btn-pad").top + 1.0)
        + 1.0;
    container(column![
        container(
            scrollable(container(body.padding(DRAWER_PADDING)).width(Fill))
                .height(iced::Shrink)
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new().width(0).scroller_width(0)
                ))
        )
        .max_height((max_height - footer_height - 2.0).max(0.0)),
        container(space::horizontal())
            .width(Fill)
            .height(1)
            .style(move |_| d.surface("line")),
        actions,
    ])
    .padding(1)
    .width(DRAWER_WIDTH)
    .max_height(max_height)
    .clip(true)
    .style(move |_| container::Style {
        background: Some(d.color("panel").into()),
        border: Border {
            color: d.color("line"),
            width: 1.0,
            radius: DRAWER_RADIUS.into(),
        },
        ..Default::default()
    })
    .into()
}

fn agent_label_kind(agent: AgentKind) -> &'static str {
    agent_label(Some(agent))
}
