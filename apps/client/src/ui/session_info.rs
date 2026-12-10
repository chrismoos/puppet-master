use super::{
    design::{self, Design, MONO},
    shell::txt,
    state::Action,
};
use crate::{App, Message};
use iced::{
    widget::{button, column, container, row, scrollable, space, Column},
    Border, Element, Fill, Length,
};
use pm_protocol::domain::{ModelDialect, ModelProfileEndpoint, ModelProfileSource, Session};

/// `.session-info-modal`: at most 640 by 760, 16px inside the window.
const MAX_WIDTH: f32 = 640.0;
const MAX_HEIGHT: f32 = 760.0;
const WINDOW_INSET: f32 = 16.0;
const SIDE_PADDING: f32 = 22.0;
const HEADER_PADDING: [f32; 3] = [20.0, 17.0, 22.0];
const EYEBROW_SIZE: f32 = 11.0;
const EYEBROW_GAP: f32 = 5.0;
const TITLE_SIZE: f32 = 18.0;
const TITLE_LINE: f32 = 1.35;
const CLOSE_SIZE: f32 = 32.0;
const CLOSE_GLYPH_SIZE: f32 = 22.0;
const SECTION_GAP: f32 = 18.0;
const HEADING_SIZE: f32 = 11.0;
const HEADING_GAP: f32 = 10.0;
const FIELD_PADDING: [f32; 2] = [11.0, 12.0];
const FIELD_GAP: f32 = 14.0;
const FIELD_SIZE: f32 = 12.0;
const FIELD_LINE: f32 = 1.45;
const LABEL_SHARE: f32 = 0.34;
const LABEL_MIN: f32 = 120.0;
const DETAIL_SIZE: f32 = 11.0;
const DETAIL_GAP: f32 = 3.0;
const COPY_SIZE: f32 = 11.0;
const COPY_GAP: f32 = 8.0;
const NOTE_PADDING: [f32; 2] = [10.0, 12.0];
const NOTE_BAR: f32 = 2.0;
const NOTE_TINT: f32 = 6.0;
const FOOTER_PADDING: [f32; 2] = [14.0, 22.0];
/// The header's 135° wash: 8% blue fading out by 55% of the way across.
const WASH_TINT: f32 = 8.0;
const WASH_END: f32 = 0.55;
const WASH_HEADER_HEIGHT: f32 = 84.0;

fn caps_label(d: Design, text: &str, size: f32, color: &str) -> Element<'static, Message> {
    txt(d, d.sentence(&d.label(text)), size)
        .font(d.weight(iced::font::Weight::Bold))
        .color(d.color(color))
        .into()
}

/// A `.session-info-field`: its label column, then the value with an
/// optional copy chip and a muted detail line.
fn field(
    d: Design,
    label_width: f32,
    label: &'static str,
    value: String,
    detail: Option<String>,
    code: bool,
    copy: bool,
) -> Element<'static, Message> {
    let line = iced::widget::text::LineHeight::Relative(FIELD_LINE);
    let mut text = txt(d, value.clone(), FIELD_SIZE)
        .line_height(line)
        .color(d.color("bright"))
        .wrapping(iced::widget::text::Wrapping::Glyph);
    if code {
        text = text.font(MONO);
    }
    let mut first = row![text].align_y(iced::Center);
    if copy {
        first = first.push(
            container(
                button(
                    txt(d, format!("Copy {}", label.to_lowercase()), COPY_SIZE)
                        .line_height(line)
                        .wrapping(iced::widget::text::Wrapping::None),
                )
                .padding(design::inside_border([1.0, 5.0], 1.0))
                .style(move |_, status| {
                    let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        text_color: d.color(if hot { "bright" } else { "blue" }),
                        border: Border {
                            color: d.color(if hot { "blue" } else { "line" }),
                            width: 1.0,
                            radius: d.px("radius-btn").into(),
                        },
                        ..Default::default()
                    }
                })
                .on_press(Message::Ui(Action::Copy(value))),
            )
            .padding(iced::Padding {
                left: COPY_GAP,
                ..Default::default()
            }),
        );
    }
    let mut value_column = column![first.wrap()].spacing(DETAIL_GAP);
    if let Some(detail) = detail {
        value_column = value_column.push(
            txt(d, detail, DETAIL_SIZE)
                .line_height(line)
                .color(d.color("muted")),
        );
    }
    container(
        row![
            txt(d, label, FIELD_SIZE)
                .line_height(line)
                .color(d.color("muted"))
                .width(label_width),
            value_column.width(Fill),
        ]
        .spacing(FIELD_GAP),
    )
    .padding(FIELD_PADDING)
    .width(Fill)
    .style(move |_| d.surface("panel-2"))
    .into()
}

/// A `.session-info-list`: fields separated by 1px lines inside a bordered block.
fn list(d: Design, fields: Vec<Element<'static, Message>>) -> Element<'static, Message> {
    container(Column::with_children(fields).spacing(1))
        .padding(1)
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(d.color("line").into()),
            border: Border {
                color: d.color("line"),
                width: 1.0,
                radius: d.px("radius-block").into(),
            },
            ..Default::default()
        })
        .into()
}

fn note(d: Design, text: &'static str) -> Element<'static, Message> {
    container(
        row![
            container(space::horizontal())
                .width(NOTE_BAR)
                .height(Fill)
                .style(move |_| d.surface("amber")),
            container(
                txt(d, text, DETAIL_SIZE)
                    .line_height(iced::widget::text::LineHeight::Relative(1.5))
                    .color(d.color("text")),
            )
            .padding(NOTE_PADDING)
            .width(Fill),
        ]
        .height(Length::Shrink),
    )
    .width(Fill)
    .style(move |_| container::Style {
        background: Some(design::mix(d.color("amber"), NOTE_TINT).into()),
        ..Default::default()
    })
    .into()
}

fn section(
    d: Design,
    title: &'static str,
    body: Vec<Element<'static, Message>>,
    first: bool,
) -> Element<'static, Message> {
    let mut content = column![
        container(caps_label(d, title, HEADING_SIZE, "slate")).padding(iced::Padding {
            bottom: HEADING_GAP,
            ..Default::default()
        })
    ];
    for (index, element) in body.into_iter().enumerate() {
        content = content.push(if index == 0 {
            element
        } else {
            container(element)
                .padding(iced::Padding {
                    top: HEADING_GAP,
                    ..Default::default()
                })
                .into()
        });
    }
    let section = container(content).padding(iced::Padding {
        top: SECTION_GAP,
        ..Default::default()
    });
    if first {
        return section.into();
    }
    column![
        container(space::horizontal())
            .height(1)
            .width(Fill)
            .style(move |_| d.surface("line")),
        section,
    ]
    .padding(iced::Padding {
        top: SECTION_GAP,
        ..Default::default()
    })
    .into()
}

fn worker_label(id: u64, name: Option<&str>) -> String {
    if let Some(name) = name.filter(|name| !name.is_empty()) {
        name.to_owned()
    } else if id == 0 {
        "Local worker".into()
    } else {
        format!("Worker {id} unavailable")
    }
}

fn launch_context(recorded: &str, project: Option<&str>, local: bool) -> String {
    fn normalized(path: &str) -> String {
        let mut path = path.trim().replace('\\', "/");
        if path.starts_with('/') && path.bytes().all(|byte| byte == b'/') {
            return "/".into();
        }
        while path.ends_with('/')
            && !matches!(path.as_bytes(), [drive, b':', b'/'] if drive.is_ascii_alphabetic())
        {
            path.pop();
        }
        path
    }

    let path = normalized(recorded);
    if path.is_empty() {
        return "Not recorded for this session (common for older sessions).".into();
    }
    if path.rsplit('/').next() == Some("(*)") {
        return "Opaque legacy value. The “(*)” suffix has no repository-status meaning.".into();
    }
    if let Some(project_path) = project.map(normalized).filter(|path| !path.is_empty()) {
        let windows = |value: &str| matches!(value.as_bytes(), [drive, b':', b'/', ..] if drive.is_ascii_alphabetic());
        let comparable = |value: &str| {
            if windows(value) {
                value.to_ascii_lowercase()
            } else {
                value.to_owned()
            }
        };
        let cwd = comparable(&path);
        let root = comparable(&project_path);
        if cwd == root {
            return if local {
                "Configured project root."
            } else {
                "Matches the configured controller-side project path. Remote mappings may use another root."
            }.into();
        }
        let prefix = format!("{}/", root.trim_end_matches('/'));
        if cwd.starts_with(&prefix) {
            return format!(
                "Nested folder within the configured project: {}",
                &path[prefix.len()..]
            );
        }
    }
    if project.is_some() {
        "Recorded launch path outside the configured project path.".into()
    } else {
        "Recorded launch path. The configured project is unavailable.".into()
    }
}

fn preferred_endpoint<'a>(
    endpoints: &'a [ModelProfileEndpoint],
    dialects: &[ModelDialect],
) -> Option<&'a ModelProfileEndpoint> {
    dialects.iter().find_map(|dialect| {
        endpoints
            .iter()
            .find(|endpoint| endpoint.dialect == *dialect)
    })
}

/// Converts a CSS `linear-gradient` stop along `angle_degrees` into iced's
/// gradient line for a box of `width` by `height`: CSS stretches the line so
/// the corners land on 0% and 100%, iced spans the box's half-extent.
fn css_stop(angle_degrees: f32, width: f32, height: f32, css: f32) -> f32 {
    let radians = angle_degrees.to_radians();
    let css_length = (width * radians.sin()).abs() + (height * radians.cos()).abs();
    let axis = radians - std::f32::consts::FRAC_PI_2;
    let iced_length = 2.0
        * f32::max(
            (axis.cos() * width / 2.0).abs(),
            (axis.sin() * height / 2.0).abs(),
        );
    ((css * css_length - (css_length - iced_length) / 2.0) / iced_length).clamp(0.0, 1.0)
}

const WASH_ANGLE: f32 = 135.0;

fn header(d: Design, title: String, width: f32) -> Element<'static, Message> {
    let close = button(
        container(
            txt(d, "×", CLOSE_GLYPH_SIZE)
                .line_height(iced::widget::text::LineHeight::Relative(1.0)),
        )
        .center(Fill),
    )
    .width(CLOSE_SIZE)
    .height(CLOSE_SIZE)
    .padding(0)
    .style(move |_, status| {
        let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: hot.then(|| d.color("panel-2").into()),
            text_color: d.color(if hot { "bright" } else { "muted" }),
            border: Border {
                color: if hot {
                    d.color("line")
                } else {
                    iced::Color::TRANSPARENT
                },
                width: 1.0,
                radius: d.px("radius-input").into(),
            },
            ..Default::default()
        }
    })
    .on_press(Message::Ui(Action::CloseOverlay));
    let heading = column![
        container(caps_label(d, "session information", EYEBROW_SIZE, "blue")).padding(
            iced::Padding {
                bottom: EYEBROW_GAP,
                ..Default::default()
            }
        ),
        txt(d, title, TITLE_SIZE)
            .font(d.weight(iced::font::Weight::Bold))
            .line_height(iced::widget::text::LineHeight::Relative(TITLE_LINE))
            .color(d.color("bright"))
            .wrapping(iced::widget::text::Wrapping::Glyph),
    ]
    .width(Fill);
    let [top, bottom, side] = HEADER_PADDING;
    let start = design::mix(d.color("blue"), WASH_TINT);
    let first = css_stop(WASH_ANGLE, width, WASH_HEADER_HEIGHT, 0.0);
    let last = css_stop(WASH_ANGLE, width, WASH_HEADER_HEIGHT, WASH_END);
    let wash_at_start = iced::Color {
        a: start.a * (1.0 - (-first).max(0.0) / WASH_END),
        ..start
    };
    let gradient = iced::gradient::Linear::new(iced::Degrees(WASH_ANGLE))
        .add_stop(first.max(0.0), wash_at_start)
        .add_stop(last, iced::Color { a: 0.0, ..start });
    column![
        container(
            row![heading, close]
                .spacing(20)
                .align_y(iced::alignment::Vertical::Top)
        )
        .padding(iced::Padding {
            top,
            right: side,
            bottom,
            left: side
        })
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(iced::Background::Gradient(gradient.into())),
            ..Default::default()
        }),
        container(space::horizontal())
            .height(1)
            .width(Fill)
            .style(move |_| d.surface("line")),
    ]
    .into()
}

/// The `SessionInfoDialog`, centered in the window.
pub(super) fn dialog(app: &App, session: &Session) -> Element<'static, Message> {
    let d = app.ui.design;
    let width = MAX_WIDTH
        .min(app.ui.viewport.width - 2.0 * WINDOW_INSET)
        .max(0.0);
    let max_height = MAX_HEIGHT
        .min(app.ui.viewport.height - 2.0 * WINDOW_INSET)
        .max(0.0);
    let content_width = width - 2.0 - 2.0 * SIDE_PADDING - 2.0 - 2.0 * FIELD_PADDING[1];
    let label_width =
        ((content_width - FIELD_GAP) * LABEL_SHARE / (1.0 + LABEL_SHARE)).max(LABEL_MIN);
    let field = |label, value: String, detail: Option<String>, code, copy| {
        field(d, label_width, label, value, detail, code, copy)
    };
    let project = app.projects.get(&session.project_id);
    let worker = app.data.workers.get(&session.worker_id);
    let local = session.worker_id == 0;
    let cwd = !session.cwd.trim().is_empty();
    let mut launch = vec![
        field(
            "Origin",
            if local { "Local" } else { "Remote" }.into(),
            Some(
                if local {
                    "Started on this Puppet Master controller."
                } else {
                    "Started on a registered worker."
                }
                .into(),
            ),
            false,
            false,
        ),
        field(
            "Launch folder",
            if cwd {
                session.cwd.clone()
            } else {
                "Not recorded".into()
            },
            Some(launch_context(
                &session.cwd,
                project.map(|project| project.path.as_str()),
                local,
            )),
            cwd,
            cwd,
        ),
        field(
            "Configured project",
            project.map_or_else(
                || format!("Project {} unavailable", session.project_id),
                |project| project.name.clone(),
            ),
            project
                .is_none()
                .then(|| "The project may have been deleted since launch.".into()),
            false,
            false,
        ),
    ];
    if let Some(project) = project.filter(|project| !project.path.is_empty()) {
        launch.push(field(
            "Project path",
            project.path.clone(),
            None,
            true,
            true,
        ));
    }
    let mut sections = vec![section(
        d,
        "Launch",
        vec![
            list(d, launch),
            note(d, "The launch folder is recorded when the session starts. It is not a live filesystem or git-status signal, and the path may have moved or been deleted since then."),
        ],
        true,
    )];
    if let Some(git) = &session.git {
        let mut fields = Vec::new();
        if !git.branch.is_empty() {
            fields.push(field("Branch", git.branch.clone(), None, true, true));
        }
        if !git.worktree.is_empty() {
            let linked = (!git.repo_root.is_empty() && git.repo_root != git.worktree)
                .then(|| format!("Linked worktree of {}.", git.repo_root));
            fields.push(field("Worktree", git.worktree.clone(), linked, true, true));
        }
        if !git.repo_root.is_empty() && git.repo_root != git.worktree {
            fields.push(field("Repository", git.repo_root.clone(), None, true, true));
        }
        if !git.commit.is_empty() {
            fields.push(field("Commit", git.commit.clone(), None, true, true));
        }
        if !git.upstream.is_empty() {
            fields.push(field("Upstream", git.upstream.clone(), None, true, false));
        }
        if let Some(dirty) = git.dirty {
            fields.push(field(
                "Working tree",
                if dirty {
                    "Uncommitted changes"
                } else {
                    "Clean"
                }
                .into(),
                None,
                false,
                false,
            ));
        }
        sections.push(section(
            d,
            "Git",
            vec![
                list(d, fields),
                note(d, "Reported by the agent, not read from disk. It is as current as the agent's last report."),
            ],
            false,
        ));
    }
    let worker_detail = if local {
        "Runs on the controller host.".to_owned()
    } else if let Some(worker) = worker {
        format!(
            "{} remote worker.",
            if worker.online {
                "Connected"
            } else {
                "Offline"
            }
        )
    } else {
        "This worker is no longer registered or is not present in the current snapshot.".into()
    };
    let hostname = worker
        .map(|worker| worker.hostname.clone())
        .filter(|hostname| !hostname.is_empty())
        .unwrap_or_else(|| {
            if local {
                "Controller host"
            } else {
                "Not reported"
            }
            .into()
        });
    sections.push(section(
        d,
        "Worker and host",
        vec![list(
            d,
            vec![
                field(
                    "Worker",
                    worker_label(session.worker_id, worker.map(|worker| worker.name.as_str())),
                    Some(worker_detail),
                    false,
                    false,
                ),
                field("Hostname", hostname, None, false, false),
                field("Worker ID", session.worker_id.to_string(), None, true, true),
            ],
        )],
        false,
    ));
    let mut model = Vec::new();
    if let Some(id) = session.model_profile_id {
        let profile = app.data.models.get(&id);
        let source = match session.model_profile_source {
            Some(ModelProfileSource::Explicit) => "this spawn",
            Some(ModelProfileSource::Project) => "the project",
            Some(ModelProfileSource::Bucket) => "the bucket",
            None => "spawn-time resolution",
        };
        model.push(field(
            "Model profile",
            profile.map_or_else(
                || format!("Profile {id} deleted"),
                |profile| profile.name.clone(),
            ),
            Some(format!("Resolved from {source}.")),
            false,
            false,
        ));
        if let Some(profile) = profile {
            let endpoint = app
                .data
                .agent_dialects
                .iter()
                .find(|entry| entry.agent == session.agent)
                .and_then(|entry| preferred_endpoint(&profile.endpoints, &entry.dialects));
            if let Some(endpoint) = endpoint {
                model.push(field("Model", endpoint.model.clone(), None, true, false));
                let background = if endpoint.background_model.is_empty() {
                    String::new()
                } else {
                    format!(" · background {}", endpoint.background_model)
                };
                model.push(field(
                    "Endpoint",
                    if endpoint.base_url.is_empty() {
                        "Agent default endpoint".into()
                    } else {
                        endpoint.base_url.clone()
                    },
                    Some(format!("{}{background}", endpoint.dialect.as_str())),
                    !endpoint.base_url.is_empty(),
                    false,
                ));
            } else {
                model.push(field(
                    "Endpoint",
                    "None for this agent".into(),
                    Some("This profile has no endpoint this session's agent can use, so a resume would be rejected.".into()),
                    false,
                    false,
                ));
            }
        }
    } else {
        model.push(field(
            "Model profile",
            "Agent account".into(),
            Some("No model profile; the agent runs on its own account and default model.".into()),
            false,
            false,
        ));
    }
    sections.push(section(d, "Model", vec![list(d, model)], false));
    sections.push(section(
        d,
        "Identity",
        vec![list(
            d,
            vec![field(
                "Session ID",
                session.id.to_string(),
                None,
                true,
                true,
            )],
        )],
        false,
    ));
    let scroll = scrollable(Column::with_children(sections).padding(iced::Padding {
        top: 4.0,
        right: SIDE_PADDING,
        bottom: 20.0,
        left: SIDE_PADDING,
    }))
    .height(Fill)
    .direction(scrollable::Direction::Vertical(
        scrollable::Scrollbar::new().width(0).scroller_width(0),
    ));
    let footer = column![
        container(space::horizontal())
            .height(1)
            .width(Fill)
            .style(move |_| d.surface("line")),
        container(row![
            space::horizontal(),
            super::shell::btn(d, "Close", Some(Message::Ui(Action::CloseOverlay)), false)
        ])
        .padding(FOOTER_PADDING)
        .width(Fill)
        .style(move |_| d.surface("panel-2")),
    ];
    let card = container(column![
        header(d, session.display_name().to_owned(), width),
        scroll,
        footer
    ])
    .width(width)
    .max_height(max_height)
    .padding(1)
    .clip(true)
    .style(move |_| container::Style {
        background: Some(d.color("panel").into()),
        border: Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-panel").into(),
        },
        shadow: d.shadow("shadow-lg"),
        text_color: Some(d.color("text")),
        ..Default::default()
    });
    container(card).center(Fill).padding(WINDOW_INSET).into()
}

#[cfg(test)]
mod tests {
    #[test]
    fn model_endpoint_follows_the_agents_order_over_the_profiles_order() {
        use super::{ModelDialect::*, ModelProfileEndpoint};
        let endpoint = |dialect| ModelProfileEndpoint {
            dialect,
            profile_id: 1,
            model: dialect.as_str().into(),
            base_url: String::new(),
            background_model: String::new(),
        };
        let endpoints = [endpoint(OpenaiResponses), endpoint(AnthropicMessages)];
        let chosen = super::preferred_endpoint(&endpoints, &[AnthropicMessages, OpenaiResponses]);
        assert_eq!(
            chosen.map(|endpoint| endpoint.dialect),
            Some(AnthropicMessages)
        );
        assert!(super::preferred_endpoint(&endpoints, &[GoogleGenai]).is_none());
    }

    #[test]
    fn launch_context_keeps_path_comparison_lexical_and_respects_directory_boundaries() {
        use super::launch_context;
        assert_eq!(
            launch_context("/project/", Some("/project"), true),
            "Configured project root."
        );
        assert!(launch_context("/project", Some("/project"), false).contains("Remote mappings"));
        assert!(launch_context("/project2", Some("/project"), true).contains("outside"));
        assert_eq!(
            launch_context(r"c:\ROOT\Child", Some(r"C:\root"), true),
            "Nested folder within the configured project: Child"
        );
        assert!(launch_context("/project/(*)", Some("/project"), true).contains("Opaque legacy"));
        assert!(launch_context("", None, true).contains("Not recorded"));
    }

    #[test]
    fn css_gradient_stops_map_onto_iceds_shorter_diagonal_line() {
        use super::css_stop;
        assert!((css_stop(90.0, 640.0, 84.0, 0.5) - 0.5).abs() < 1e-4);
        let start = css_stop(135.0, 640.0, 84.0, 0.0);
        let end = css_stop(135.0, 640.0, 84.0, 1.0);
        assert_eq!((start, end), (0.0, 1.0));
        assert!(css_stop(135.0, 640.0, 84.0, 0.55) > 0.55);
    }

    #[test]
    fn absent_remote_worker_is_not_labeled_local() {
        assert_eq!(super::worker_label(0, None), "Local worker");
        assert_eq!(super::worker_label(7, None), "Worker 7 unavailable");
        assert_eq!(super::worker_label(7, Some("build")), "build");
    }
}
