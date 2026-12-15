use super::{
    controls::button,
    design::{self, Design},
    icons::Icon,
    kit,
    review_preview::{document_settings, DocumentViewer},
    settings::{published_update, update_instructions},
    shell::{btn, plain, rule, txt},
    state::{Action, Overlay},
};
use crate::{
    client_update::{
        self, client_git_rev, client_version, format_bytes, format_published_date, InstallPhase,
        Installability, ParsedReleaseNote, CHANNEL_OPTIONS,
    },
    App, Message,
};
use iced::{
    widget::{column, container, markdown, progress_bar, row, scrollable, space},
    Element, Fill,
};

pub const MODAL_MAX_WIDTH: f32 = 860.0;
const MODAL_MIN_WIDTH: f32 = 460.0;
const MODAL_VIEWPORT_HORIZONTAL_MARGIN: f32 = 48.0;
pub const MODAL_MAX_HEIGHT: f32 = 960.0;
const MODAL_MIN_HEIGHT: f32 = 480.0;
const MODAL_VIEWPORT_VERTICAL_MARGIN: f32 = 64.0;
pub const MODAL_PADDING: f32 = 22.0;
pub const MODAL_SCROLL_OUTER_RIGHT_PADDING: f32 = 8.0;
pub const MODAL_SCROLL_RIGHT_GUTTER: f32 = MODAL_PADDING - MODAL_SCROLL_OUTER_RIGHT_PADDING;

const SCROLLBAR_WIDTH: f32 = 6.0;
const SCROLLBAR_SCROLLER_WIDTH: f32 = 4.0;
const NOTES_BOX_OUTER_RIGHT_PADDING: f32 = 2.0;
const NOTES_BOX_CONTENT_RIGHT_GUTTER: f32 = 14.0;

const COMBINED_CLIENT_NOTES_MAX_HEIGHT: f32 = 300.0;
const COMBINED_CONTROLLER_NOTES_MAX_HEIGHT: f32 = 300.0;
const SINGLE_UPDATE_NOTES_MAX_HEIGHT: f32 = 460.0;
pub const ABOUT_NOTES_MAX_HEIGHT: f32 = 280.0;

pub fn modal_dimensions(viewport: iced::Size) -> (f32, f32) {
    let available_width = (viewport.width - MODAL_VIEWPORT_HORIZONTAL_MARGIN).max(MODAL_MIN_WIDTH);
    let width = MODAL_MAX_WIDTH.min(available_width);
    let available_height = (viewport.height - MODAL_VIEWPORT_VERTICAL_MARGIN).max(MODAL_MIN_HEIGHT);
    let max_height = MODAL_MAX_HEIGHT.min(available_height);
    (width, max_height)
}

fn quiet_vertical_scroll<'a>(
    activity: &super::scroll_fade::Activity,
    area: &'static str,
    content: impl Into<Element<'a, Message>>,
) -> iced::widget::Scrollable<'a, Message> {
    super::scroll_fade::fade(
        activity,
        area,
        scrollable(content).direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(SCROLLBAR_WIDTH)
                .scroller_width(SCROLLBAR_SCROLLER_WIDTH)
                .margin(0),
        )),
    )
}

fn compact_markdown_settings(d: Design) -> markdown::Settings {
    let mut settings = document_settings(d);
    settings.text_size = 12.5.into();
    settings.h1_size = 15.0.into();
    settings.h2_size = 14.0.into();
    settings.h3_size = 13.0.into();
    settings.h4_size = 12.5.into();
    settings.h5_size = 12.5.into();
    settings.h6_size = 12.0.into();
    settings.code_size = 11.5.into();
    settings.spacing = 6.into();
    settings
}

pub fn release_notes_box<'a>(
    d: Design,
    scroll_fade: &super::scroll_fade::Activity,
    scroll_area: &'static str,
    notes: &'a [ParsedReleaseNote],
    max_height: f32,
) -> Option<Element<'a, Message>> {
    if notes.is_empty() {
        return None;
    }
    let settings = compact_markdown_settings(d);
    let (heading, meta) = if notes.len() == 1 {
        (
            format!("What's new in {}", notes[0].version),
            format_published_date(notes[0].published_at.as_deref()).unwrap_or_default(),
        )
    } else {
        ("What's new".into(), format!("{} releases", notes.len()))
    };

    let mut header = row![txt(d, d.label(&heading), 11.0)
        .font(d.weight(iced::font::Weight::Semibold))
        .color(d.color("slate"))]
    .align_y(iced::Center);
    if !meta.is_empty() {
        header = header
            .push(space::horizontal())
            .push(txt(d, meta, 10.5).font(design::MONO).color(d.color("dim")));
    }
    let header = container(header)
        .padding(iced::Padding {
            right: NOTES_BOX_CONTENT_RIGHT_GUTTER,
            ..Default::default()
        })
        .width(Fill);

    let mut list = column![].spacing(10);
    for (idx, entry) in notes.iter().enumerate() {
        if idx > 0 {
            list = list.push(rule(d));
        }
        if notes.len() > 1 {
            let mut sub = row![txt(d, format!("v{}", entry.version), 11.5)
                .font(design::MONO)
                .color(d.color("bright"))]
            .align_y(iced::Center);
            if let Some(date) = format_published_date(entry.published_at.as_deref()) {
                sub = sub
                    .push(space::horizontal())
                    .push(txt(d, date, 10.5).font(design::MONO).color(d.color("dim")));
            }
            list = list.push(sub);
        }
        list = list.push(markdown::view_with(
            entry.content.items(),
            settings,
            &DocumentViewer(d),
        ));
    }

    let padded_list = container(list)
        .padding(iced::Padding {
            right: NOTES_BOX_CONTENT_RIGHT_GUTTER,
            ..Default::default()
        })
        .width(Fill);

    Some(
        container(
            column![
                header,
                quiet_vertical_scroll(scroll_fade, scroll_area, padded_list)
                    .height(iced::Shrink)
                    .width(Fill),
            ]
            .spacing(8),
        )
        .padding(iced::Padding {
            top: 10.0,
            right: NOTES_BOX_OUTER_RIGHT_PADDING,
            bottom: 10.0,
            left: 14.0,
        })
        .width(Fill)
        .max_height(max_height)
        .style(move |_| container::Style {
            background: Some(d.color("panel-3").into()),
            text_color: Some(d.color("text")),
            border: iced::Border {
                color: d.color("line-soft"),
                width: 1.0,
                radius: d.px("radius-input").into(),
            },
            ..Default::default()
        })
        .into(),
    )
}

fn callout<'a>(
    d: Design,
    title: impl Into<String>,
    detail: impl Into<String>,
    bg: &'static str,
    border: &'static str,
    fg: &'static str,
) -> Element<'a, Message> {
    container(
        column![
            txt(d, title.into(), 12.0)
                .font(d.weight(iced::font::Weight::Semibold))
                .color(d.color(fg)),
            txt(d, detail.into(), 11.5)
                .line_height(iced::widget::text::LineHeight::Relative(1.5))
                .color(d.color(fg)),
        ]
        .spacing(3),
    )
    .padding([10, 12])
    .width(Fill)
    .style(move |_| container::Style {
        background: Some(d.color(bg).into()),
        text_color: Some(d.color(fg)),
        border: iced::Border {
            color: d.color(border),
            width: 1.0,
            radius: d.px("radius-input").into(),
        },
        ..Default::default()
    })
    .into()
}

fn progress_card<'a>(
    d: Design,
    headline: String,
    right: String,
    percent: f32,
    steps: [(&'static str, StepState); 4],
    accent: &'static str,
) -> Element<'a, Message> {
    let mut step_row = row![].spacing(12);
    for (label, state) in steps {
        let (prefix, color) = match state {
            StepState::Done => ("✓ ", "green"),
            StepState::Active => ("● ", "bright"),
            StepState::Pending => ("○ ", "muted"),
        };
        step_row = step_row.push(
            txt(d, format!("{prefix}{label}"), 10.5)
                .font(design::MONO)
                .color(d.color(color)),
        );
    }
    let bar = progress_bar(0.0..=100.0, percent)
        .girth(6)
        .style(move |_| progress_bar::Style {
            background: d.color("panel-2").into(),
            bar: d.color(accent).into(),
            border: iced::Border {
                radius: 999.0.into(),
                ..Default::default()
            },
        });
    container(
        column![
            row![
                txt(d, headline, 12.0).color(d.color("bright")),
                space::horizontal(),
                txt(d, right, 11.0)
                    .font(design::MONO)
                    .color(d.color("muted")),
            ]
            .align_y(iced::Center),
            bar,
            step_row,
        ]
        .spacing(8),
    )
    .padding([10, 12])
    .width(Fill)
    .style(move |_| container::Style {
        background: Some(d.color("panel-3").into()),
        border: iced::Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-input").into(),
        },
        ..Default::default()
    })
    .into()
}

#[derive(Clone, Copy)]
enum StepState {
    Pending,
    Active,
    Done,
}

fn client_status_block<'a>(
    d: Design,
    state: &'a client_update::State,
    version: &str,
) -> Option<Element<'a, Message>> {
    match &state.phase {
        InstallPhase::Downloading { downloaded, total } => {
            let pct = state.phase.progress_percent().unwrap_or(0) as f32;
            let right = match total {
                Some(total) if *total > 0 => format!(
                    "{} / {} · {}%",
                    format_bytes(*downloaded),
                    format_bytes(*total),
                    pct as u8
                ),
                _ => format_bytes(*downloaded),
            };
            Some(progress_card(
                d,
                format!("Downloading Puppet Master {version}…"),
                right,
                pct,
                [
                    ("Download", StepState::Active),
                    ("Verify", StepState::Pending),
                    ("Sign check", StepState::Pending),
                    ("Install", StepState::Pending),
                ],
                "blue",
            ))
        }
        InstallPhase::Verifying => Some(progress_card(
            d,
            "Verifying signed release…".into(),
            "Ed25519 · SHA-256 · codesign".into(),
            100.0,
            [
                ("Download", StepState::Done),
                ("Verify", StepState::Active),
                ("Sign check", StepState::Active),
                ("Install", StepState::Pending),
            ],
            "blue",
        )),
        InstallPhase::Installing => Some(progress_card(
            d,
            "Installing Puppet Master.app…".into(),
            "swapping bundle".into(),
            100.0,
            [
                ("Download", StepState::Done),
                ("Verify", StepState::Done),
                ("Sign check", StepState::Done),
                ("Install", StepState::Active),
            ],
            "green",
        )),
        InstallPhase::ReadyToRelaunch { version, .. } => Some(callout(
            d,
            format!("Puppet Master {version} is installed and ready"),
            "Relaunch now to switch to the updated app. Your agent sessions keep running on the controller.",
            "ok-bg",
            "ok-line",
            "ok-text",
        )),
        InstallPhase::Failed(error) => Some(callout(
            d,
            "Update failed",
            format!("{error}. Your installed app was not modified."),
            "danger-bg",
            "danger-line",
            "danger-text",
        )),
        InstallPhase::Idle => match &state.installability {
            Installability::WritableAppBundle { .. } => None,
            Installability::Unavailable { reason, .. } => Some(callout(
                d,
                "Manual install required for this location",
                reason.clone(),
                "warn-bg",
                "warn-line",
                "warn-text",
            )),
        },
    }
}

fn client_actions<'a>(
    d: Design,
    state: &'a client_update::State,
    show_close: bool,
) -> Element<'a, Message> {
    let busy = state.phase.is_busy();
    let base = client_update::release_base_url();
    let has_dmg = state
        .update_available()
        .and_then(|rel| rel.dmg_url(&base))
        .is_some();

    let mut actions = row![].spacing(8).align_y(iced::Center);
    actions = actions.push(
        txt(
            d,
            if busy {
                "Signed with Ed25519 + notarized"
            } else {
                "Sessions stay running during relaunch"
            },
            11.0,
        )
        .color(d.color("muted"))
        .width(Fill),
    );

    if busy {
        actions = actions.push(btn(
            d,
            "Cancel",
            Some(Message::Ui(Action::CancelClientUpdate)),
            false,
        ));
    } else if show_close {
        actions = actions.push(btn(
            d,
            "Later",
            Some(Message::Ui(Action::CloseOverlay)),
            false,
        ));
    }

    let primary = match &state.phase {
        InstallPhase::ReadyToRelaunch { .. } => btn(
            d,
            "Relaunch now",
            Some(Message::Ui(Action::RelaunchClient)),
            true,
        ),
        InstallPhase::Downloading { .. } | InstallPhase::Verifying | InstallPhase::Installing => {
            btn(d, "Updating…", None, true)
        }
        InstallPhase::Failed(_) => btn(
            d,
            "Retry update",
            Some(Message::Ui(Action::StartClientUpdate)),
            true,
        ),
        InstallPhase::Idle => match &state.installability {
            Installability::WritableAppBundle { .. } => btn(
                d,
                "Download & relaunch",
                Some(Message::Ui(Action::StartClientUpdate)),
                true,
            ),
            Installability::Unavailable { .. } => btn(
                d,
                "Download .dmg",
                has_dmg.then_some(Message::Ui(Action::OpenClientDmg)),
                true,
            ),
        },
    };
    actions.push(primary).into()
}

/// Renders the version stamp plus the optional amber `↓ Update` (or `↓ Update 2`)
/// control beside it in the topbar.
pub fn topbar_stamp<'a>(app: &'a App) -> Element<'a, Message> {
    let d = app.ui.design;
    let version = app
        .data
        .build
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("…");

    let controller_has_update = published_update(&app.data.build).is_some();
    let client_release = app.ui.client_update.update_available();
    let client_has_update = client_release.is_some();
    let update_count = usize::from(controller_has_update) + usize::from(client_has_update);

    let mut row_items = row![txt(d, format!("v{version}"), 11.0)
        .font(design::MONO)
        .color(d.color("muted"))]
    .spacing(8)
    .align_y(iced::Center);

    if app.ui.client_update.phase.is_busy() {
        let label = match (
            client_release.map(|r| r.version.as_str()),
            app.ui.client_update.phase.progress_percent(),
        ) {
            (Some(ver), Some(pct)) => format!("Updating {ver} ({pct}%)"),
            (Some(ver), None) => format!("Updating {ver}…"),
            _ => "Updating…".into(),
        };
        let chip = button(
            row![
                Icon::Download.svg(13.0, d.color("info-text")),
                txt(d, label, 11.0).color(d.color("info-text")),
            ]
            .spacing(5)
            .align_y(iced::Center),
        )
        .padding([2, 8])
        .style(move |_, _| iced::widget::button::Style {
            background: Some(d.color("info-bg").into()),
            text_color: d.color("info-text"),
            border: iced::Border {
                color: d.color("info-line"),
                width: 1.0,
                radius: 999.0.into(),
            },
            ..Default::default()
        })
        .on_press(Message::Ui(Action::Overlay(Overlay::ControllerUpdate)));
        row_items = row_items.push(chip);
    } else if update_count > 0 {
        let mut label_row = row![
            Icon::Download.svg(13.0, d.color("amber")),
            txt(d, "Update", 11.0)
                .font(design::MONO)
                .color(d.color("amber")),
        ]
        .spacing(4)
        .align_y(iced::Center);
        if update_count > 1 {
            label_row = label_row.push(
                container(
                    txt(d, update_count.to_string(), 9.5)
                        .font(design::MONO)
                        .color(d.color("accent-ink")),
                )
                .padding([1, 5])
                .style(move |_| container::Style {
                    background: Some(d.color("amber").into()),
                    border: iced::Border {
                        radius: 999.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            );
        }
        row_items = row_items.push(
            button(label_row)
                .padding([2, 6])
                .style(design::quiet)
                .on_press(Message::Ui(Action::Overlay(Overlay::ControllerUpdate))),
        );
    }

    row_items.into()
}

pub fn modal_body<'a>(app: &'a App) -> (&'static str, Element<'a, Message>) {
    let d = app.ui.design;
    let build = &app.data.build;
    let ctrl_latest = published_update(build);
    let client_release = app.ui.client_update.update_available();

    match (client_release, ctrl_latest) {
        (Some(client_rel), Some(ctrl_ver)) => {
            let size_label = client_rel
                .artifact_for_this_host()
                .and_then(|a| a.size_bytes)
                .map(format_bytes);
            let mut app_card = column![row![
                txt(d, "Desktop app", 13.0)
                    .font(d.weight(iced::font::Weight::Semibold))
                    .color(d.color("bright")),
                kit::badge(
                    d,
                    size_label.as_deref().unwrap_or("update available"),
                    kit::Tone::Warn,
                ),
                space::horizontal(),
                txt(d, client_version(), 12.0)
                    .font(design::MONO)
                    .color(d.color("muted")),
                txt(d, "→", 12.0).color(d.color("dim")),
                txt(d, &client_rel.version, 12.0)
                    .font(design::MONO)
                    .color(d.color("amber")),
            ]
            .spacing(6)
            .align_y(iced::Center)]
            .spacing(10);
            if let Some(notes) = release_notes_box(
                d,
                &app.ui.scroll_fade,
                "update-modal-client-notes",
                &app.ui.client_update.parsed_notes,
                COMBINED_CLIENT_NOTES_MAX_HEIGHT,
            ) {
                app_card = app_card.push(notes);
            }
            if let Some(block) = client_status_block(d, &app.ui.client_update, &client_rel.version)
            {
                app_card = app_card.push(block);
            }
            app_card = app_card.push(client_actions(d, &app.ui.client_update, false));

            let ctrl_running = build["version"].as_str().unwrap_or("unknown");
            let mut ctrl_card = column![row![
                txt(d, "Controller", 13.0)
                    .font(d.weight(iced::font::Weight::Semibold))
                    .color(d.color("bright")),
                kit::badge(d, "manual", kit::Tone::Warn),
                space::horizontal(),
                txt(d, ctrl_running, 12.0)
                    .font(design::MONO)
                    .color(d.color("muted")),
                txt(d, "→", 12.0).color(d.color("dim")),
                txt(d, ctrl_ver, 12.0)
                    .font(design::MONO)
                    .color(d.color("amber")),
            ]
            .spacing(6)
            .align_y(iced::Center)]
            .spacing(10);
            if let Some(notes) = release_notes_box(
                d,
                &app.ui.scroll_fade,
                "update-modal-controller-notes",
                &app.ui.client_update.controller_notes,
                COMBINED_CONTROLLER_NOTES_MAX_HEIGHT,
            ) {
                ctrl_card = ctrl_card.push(notes);
            }
            ctrl_card = ctrl_card.push(update_instructions(d));

            let card_style = move |_: &iced::Theme| container::Style {
                background: Some(d.color("panel").into()),
                border: iced::Border {
                    color: d.color("line"),
                    width: 1.0,
                    radius: d.px("radius-card").into(),
                },
                ..Default::default()
            };
            let cards = container(
                column![
                    container(app_card)
                        .padding(16)
                        .width(Fill)
                        .style(card_style),
                    container(ctrl_card)
                        .padding(16)
                        .width(Fill)
                        .style(card_style),
                ]
                .spacing(14),
            )
            .padding(iced::Padding {
                right: MODAL_SCROLL_RIGHT_GUTTER,
                ..Default::default()
            })
            .width(Fill);
            let footer = container(row![
                space::horizontal(),
                btn(d, "Close", Some(Message::Ui(Action::CloseOverlay)), false),
            ])
            .padding(iced::Padding {
                right: MODAL_SCROLL_RIGHT_GUTTER,
                ..Default::default()
            })
            .width(Fill);
            let body = column![
                quiet_vertical_scroll(&app.ui.scroll_fade, "overlay-update-modal", cards)
                    .height(iced::Shrink)
                    .width(Fill),
                footer,
            ]
            .spacing(14);
            ("Updates available", body.into())
        }
        (Some(client_rel), None) => {
            let mut meta = format!("channel {}", app.ui.client_update.channel);
            if let Some(date) = format_published_date(client_rel.published_at.as_deref()) {
                meta.push_str(&format!(" · published {date}"));
            }
            if let Some(size) = client_rel
                .artifact_for_this_host()
                .and_then(|a| a.size_bytes)
            {
                meta.push_str(&format!(" · {}", format_bytes(size)));
            }
            if let Some(at) = app.ui.client_update.checked_at_unix_ms {
                meta.push_str(&format!(
                    " · checked {}",
                    super::format::relative(app.ui.now.saturating_sub(at))
                ));
            }
            let mut body = column![
                row![
                    txt(d, client_version(), 14.0)
                        .font(design::MONO)
                        .color(d.color("muted")),
                    txt(d, "→", 14.0).color(d.color("dim")),
                    txt(d, &client_rel.version, 14.0)
                        .font(design::MONO)
                        .color(d.color("amber")),
                ]
                .spacing(8),
                txt(d, meta, 11.5).color(d.color("muted")),
            ]
            .spacing(10);
            if let Some(notes) = release_notes_box(
                d,
                &app.ui.scroll_fade,
                "update-modal-client-notes",
                &app.ui.client_update.parsed_notes,
                SINGLE_UPDATE_NOTES_MAX_HEIGHT,
            ) {
                body = body.push(notes);
            }
            if let Some(block) = client_status_block(d, &app.ui.client_update, &client_rel.version)
            {
                body = body.push(block);
            }
            body = body.push(client_actions(d, &app.ui.client_update, true));
            let body = container(body)
                .padding(iced::Padding {
                    right: MODAL_SCROLL_RIGHT_GUTTER,
                    ..Default::default()
                })
                .width(Fill);
            ("Desktop app update available", body.into())
        }
        (None, Some(ctrl_ver)) => {
            let running = build["version"].as_str().unwrap_or("unknown");
            let channel = build["channel"].as_str().unwrap_or("unknown");
            let mut detail = format!("channel {channel}");
            if let Some(date) = format_published_date(build["latestPublishedAt"].as_str()) {
                detail.push_str(&format!(" · published {date}"));
            }
            if let Some(at) = build["latestCheckedAtUnixMs"].as_i64() {
                detail.push_str(&format!(
                    " · checked {}",
                    super::format::relative(app.ui.now.saturating_sub(at))
                ));
            }
            let mut body = column![
                row![
                    txt(d, running, 14.0)
                        .font(design::MONO)
                        .color(d.color("muted")),
                    txt(d, "→", 14.0).color(d.color("dim")),
                    txt(d, ctrl_ver, 14.0)
                        .font(design::MONO)
                        .color(d.color("amber")),
                ]
                .spacing(8),
                txt(d, detail, 11.5).color(d.color("muted")),
            ]
            .spacing(10);
            if let Some(notes) = release_notes_box(
                d,
                &app.ui.scroll_fade,
                "update-modal-controller-notes",
                &app.ui.client_update.controller_notes,
                SINGLE_UPDATE_NOTES_MAX_HEIGHT,
            ) {
                body = body.push(notes);
            }
            body = body.push(update_instructions(d)).push(row![
                space::horizontal(),
                plain(d, "Close", Action::CloseOverlay),
            ]);
            let body = container(body)
                .padding(iced::Padding {
                    right: MODAL_SCROLL_RIGHT_GUTTER,
                    ..Default::default()
                })
                .width(Fill);
            ("Update available", body.into())
        }
        (None, None) => {
            let body = container(
                column![
                    txt(d, "Everything is up to date.", 13.0).color(d.color("muted")),
                    row![space::horizontal(), plain(d, "Close", Action::CloseOverlay),],
                ]
                .spacing(12),
            )
            .padding(iced::Padding {
                right: MODAL_SCROLL_RIGHT_GUTTER,
                ..Default::default()
            })
            .width(Fill);
            ("Updates", body.into())
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn about_desktop_section<'a>(app: &'a App) -> Element<'a, Message> {
    const FACT_LABEL_WIDTH: f32 = 150.0;
    const FACT_COLUMN_GAP: f32 = 14.0;
    const FACT_ROW_GAP: f32 = 8.0;
    const FACT_SIZE: f32 = 12.0;
    const FACT_LABEL_SIZE: f32 = 11.0;

    let d = app.ui.design;
    let state = &app.ui.client_update;
    let update = state.update_available();
    let behind = update.is_some();

    let mut head = row![txt(d, "Desktop app", 13.0)
        .font(d.weight(iced::font::Weight::Semibold))
        .line_height(iced::widget::text::LineHeight::Relative(1.5))
        .color(d.color("bright"))]
    .spacing(10)
    .align_y(iced::Center);
    if behind {
        head = head.push(kit::badge(d, "update available", kit::Tone::Warn));
    } else if state.latest.is_some() {
        head = head.push(kit::badge(d, "up to date", kit::Tone::Ok));
    }

    let running = if client_git_rev().is_empty() || client_git_rev() == "unknown" {
        client_version().to_owned()
    } else {
        format!("{} · {}", client_version(), client_git_rev())
    };
    let newest = state
        .latest
        .as_ref()
        .map(|r| r.version.as_str())
        .unwrap_or(if state.auto_check {
            "not read yet"
        } else {
            "checks disabled"
        });
    let install_location = match &state.installability {
        Installability::WritableAppBundle { app_path } => app_path.display().to_string(),
        Installability::Unavailable { location, .. } => location.clone(),
    };

    let line = iced::widget::text::LineHeight::Absolute((FACT_SIZE * 1.5).into());
    let fact_row = |label: &'static str, value: String, warn: bool| -> Element<'a, Message> {
        row![
            txt(d, d.label(label), FACT_LABEL_SIZE)
                .font(d.font())
                .line_height(line)
                .color(d.color("slate"))
                .width(FACT_LABEL_WIDTH),
            txt(d, value, FACT_SIZE)
                .font(design::MONO)
                .line_height(line)
                .color(d.color(if warn { "amber" } else { "text" })),
        ]
        .spacing(FACT_COLUMN_GAP)
        .into()
    };

    let mut channel_pills = row![].spacing(6).align_y(iced::Center);
    for &option in CHANNEL_OPTIONS {
        let selected = state.channel == option;
        channel_pills = channel_pills.push(
            button(
                txt(d, option, 11.5)
                    .font(design::MONO)
                    .color(d.color(if selected { "bright" } else { "muted" })),
            )
            .padding([2, 8])
            .style(move |_, _| iced::widget::button::Style {
                background: Some(d.color(if selected { "panel-2" } else { "panel" }).into()),
                text_color: d.color(if selected { "bright" } else { "muted" }),
                border: iced::Border {
                    color: d.color(if selected { "blue" } else { "line" }),
                    width: 1.0,
                    radius: d.px("radius-btn").into(),
                },
                ..Default::default()
            })
            .on_press(Message::Ui(Action::SetClientUpdateChannel(
                option.to_owned(),
            ))),
        );
    }

    let channel_row: Element<'a, Message> = row![
        txt(d, d.label("Channel"), FACT_LABEL_SIZE)
            .font(d.font())
            .line_height(line)
            .color(d.color("slate"))
            .width(FACT_LABEL_WIDTH),
        channel_pills,
    ]
    .spacing(FACT_COLUMN_GAP)
    .align_y(iced::Center)
    .into();

    let auto_check_row: Element<'a, Message> = row![
        txt(d, d.label("Automatic checks"), FACT_LABEL_SIZE)
            .font(d.font())
            .line_height(line)
            .color(d.color("slate"))
            .width(FACT_LABEL_WIDTH),
        kit::switch(
            d,
            state.auto_check,
            Some(Message::Ui(Action::SetClientAutoCheck(!state.auto_check))),
        ),
    ]
    .spacing(FACT_COLUMN_GAP)
    .align_y(iced::Center)
    .into();

    let mut facts = column![
        fact_row("Running", running, false),
        auto_check_row,
        channel_row,
        fact_row("Newest published", newest.to_owned(), behind),
        fact_row("Install location", install_location, false),
    ]
    .spacing(FACT_ROW_GAP);

    if let Some(at) = state.checked_at_unix_ms {
        facts = facts.push(fact_row(
            "Last checked",
            super::format::relative(app.ui.now.saturating_sub(at)),
            false,
        ));
    }

    let mut block = column![head, facts].spacing(12);

    if let Some(error) = &state.last_check_error {
        block = block.push(callout(
            d,
            "Could not check for updates",
            error.clone(),
            "warn-bg",
            "warn-line",
            "warn-text",
        ));
    }

    if let Some(release) = update {
        if let Some(notes) = release_notes_box(
            d,
            &app.ui.scroll_fade,
            "about-client-notes",
            &state.parsed_notes,
            ABOUT_NOTES_MAX_HEIGHT,
        ) {
            block = block.push(notes);
        }
        if let Some(status) = client_status_block(d, state, &release.version) {
            block = block.push(status);
        }
        block = block.push(client_actions(d, state, false));
    } else if state.latest.is_some() {
        block = block.push(
            txt(d, "This desktop app runs the newest published build.", 11.5)
                .color(d.color("muted")),
        );
    } else if !state.checking && state.last_check_error.is_none() {
        block = block.push(
            txt(
                d,
                if state.auto_check {
                    "This desktop app has not read its release channel yet."
                } else {
                    "Automatic update checks are turned off. Use Check now to check manually."
                },
                11.5,
            )
            .color(d.color("muted")),
        );
    }

    container(block)
        .padding([14, 16])
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(d.color("panel").into()),
            border: iced::Border {
                color: d.color("line"),
                width: 1.0,
                radius: d.px("radius-card").into(),
            },
            ..Default::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client_update::{ClientArtifact, ClientRelease, ReleaseNote};
    use std::collections::BTreeMap;

    fn sample_client_release() -> ClientRelease {
        let mut artifacts = BTreeMap::new();
        artifacts.insert(
            client_update::target_triple().to_owned(),
            ClientArtifact {
                path: "client/v9.0.0/Puppet-Master-9.0.0-aarch64-apple-darwin.zip".into(),
                sha256: "abc".into(),
                size_bytes: Some(18_432_000),
                format: Some("macos-app-zip".into()),
                dmg_path: Some("client/v9.0.0/Puppet-Master-9.0.0.dmg".into()),
                dmg_sha256: Some("def".into()),
            },
        );
        ClientRelease {
            version: "9.0.0".into(),
            artifacts,
            channel: None,
            promoted_from: None,
            published_at: Some("2026-12-14T18:00:00Z".into()),
            notes: Some("- **One-click update**".into()),
            recent_notes: vec![ReleaseNote {
                version: "9.0.0".into(),
                published_at: Some("2026-12-14T18:00:00Z".into()),
                notes: "- **One-click update**".into(),
            }],
        }
    }

    #[test]
    fn modal_and_topbar_handle_controller_client_and_combined_updates() {
        let mut app = App::boot().0;
        app.data.build = serde_json::json!({
            "version": "0.11.3",
            "channel": "stable",
            "updateAvailable": "0.11.4",
            "latestPublishedAt": "2026-12-14T18:00:00Z",
            "updateNotes": [
                {"version": "0.11.4", "publishedAt": "2026-12-14T18:00:00Z", "notes": "- Controller note"}
            ]
        });
        app.ui.client_update.sync_controller_notes(&app.data.build);
        assert_eq!(app.ui.client_update.controller_notes.len(), 1);
        let (title, _) = modal_body(&app);
        assert_eq!(title, "Update available");
        let _ = topbar_stamp(&app);

        app.ui.client_update.check_generation = 1;
        app.ui
            .client_update
            .apply_event(client_update::Event::CheckFinished {
                generation: 1,
                checked_at_unix_ms: app.ui.now,
                result: Ok(sample_client_release()),
            });
        let (title, _) = modal_body(&app);
        assert_eq!(title, "Updates available");
        let _ = topbar_stamp(&app);

        app.data.build = serde_json::json!({ "version": "0.11.4", "channel": "stable" });
        let (title, _) = modal_body(&app);
        assert_eq!(title, "Desktop app update available");
        #[cfg(not(target_arch = "wasm32"))]
        let _ = about_desktop_section(&app);

        app.ui.client_update.set_auto_check(false);
        assert!(!app.ui.client_update.auto_check);
        assert!(app.ui.client_update.latest.is_none());
        assert!(app.ui.client_update.update_available().is_none());
    }

    #[test]
    fn update_modal_dimensions_grow_with_viewport_and_clamp() {
        assert_eq!(
            modal_dimensions(iced::Size::new(1440.0, 1100.0)),
            (MODAL_MAX_WIDTH, MODAL_MAX_HEIGHT)
        );
        assert_eq!(
            modal_dimensions(iced::Size::new(700.0, 620.0)),
            (652.0, 556.0)
        );
        assert_eq!(
            modal_dimensions(iced::Size::new(400.0, 400.0)),
            (MODAL_MIN_WIDTH, MODAL_MIN_HEIGHT)
        );
    }
}
