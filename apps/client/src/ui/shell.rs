use super::controls::button;
use super::supervisor_tree::Entry;
use super::{
    design::{self, Design, RAIL_WIDTH, TAB_HEIGHT, TOPBAR_HEIGHT},
    icons::Icon,
    state::{Action, HoverCard, Overlay, Route},
};
use crate::{App, Message};
use iced::{
    widget::{column, container, mouse_area, opaque, row, scrollable, space, stack, svg, text},
    Border, Color, Element, Fill,
};
use pm_protocol::domain::{ClientMsg, SessionForward, SessionRole, SessionState, TerminalKind};

pub fn txt<'a>(
    d: Design,
    value: impl Into<iced::widget::text::Fragment<'a>>,
    size: f32,
) -> iced::widget::Text<'a> {
    text(value.into())
        .size(size)
        .font(d.font())
        .line_height(iced::widget::text::LineHeight::Relative(BODY_LINE_HEIGHT))
}

/// The dashboard body's unitless `line-height`, inherited by every element.
pub const BODY_LINE_HEIGHT: f32 = 1.5;
pub fn icon<'a>(d: Design, kind: Icon, action: Action) -> Element<'a, Message> {
    button(kind.svg(16.0, d.color("muted")))
        .padding(4)
        .width(26)
        .height(26)
        .style(design::quiet)
        .on_press(Message::Ui(action))
        .into()
}
const STATE_TALLIES: [(SessionState, &str); 4] = [
    (SessionState::NeedsInput, "blocked"),
    (SessionState::Failed, "failed"),
    (SessionState::Working, "running"),
    (SessionState::Idle, "ready"),
];

/// `.topbar-icon`: a 20px glyph in a 30px target that brightens on hover.
/// The top bar's way into approvals, with `.approvals-badge` counting what
/// waits: amber, 15px tall, overhanging the icon's right edge by 3px.
fn approvals_button(app: &App) -> Element<'_, Message> {
    const BADGE_SIZE: f32 = 10.0;
    const BADGE_HEIGHT: f32 = 15.0;
    const BADGE_PADDING: f32 = 4.0;
    const BADGE_OVERHANG: f32 = 3.0;
    const MOST: usize = 99;
    let d = app.ui.design;
    let icon = topbar_icon(d, Icon::Approval, Action::Approvals);
    let pending = app
        .ui
        .pages
        .get("approvals")
        .and_then(serde_json::Value::as_array)
        .map_or(0, |items| {
            items
                .iter()
                .filter(|item| item["status"].as_str() == Some("pending"))
                .count()
        });
    if pending == 0 {
        return icon;
    }
    let label = if pending > MOST {
        format!("{MOST}+")
    } else {
        pending.to_string()
    };
    let bold = d.weight(iced::font::Weight::Bold);
    let width =
        (super::ellipsis::width(&label, BADGE_SIZE, bold) + 2.0 * BADGE_PADDING).max(BADGE_HEIGHT);
    let badge = container(
        txt(d, label, BADGE_SIZE)
            .font(bold)
            .line_height(iced::widget::text::LineHeight::Absolute(
                BADGE_HEIGHT.into(),
            ))
            .color(d.color("accent-ink")),
    )
    .width(width)
    .height(BADGE_HEIGHT)
    .align_x(iced::alignment::Horizontal::Center)
    .style(move |_| container::Style {
        background: Some(d.color("amber").into()),
        border: Border {
            radius: (BADGE_HEIGHT / 2.0).into(),
            ..Default::default()
        },
        ..Default::default()
    });
    stack![
        icon,
        container(
            iced::widget::float(badge).translate(|_, _| iced::Vector::new(BADGE_OVERHANG, 0.0))
        )
        .width(Fill)
        .height(Fill)
        .align_x(iced::alignment::Horizontal::Right)
        .align_y(iced::alignment::Vertical::Top),
    ]
    .into()
}

fn topbar_icon<'a>(d: Design, kind: Icon, action: Action) -> Element<'a, Message> {
    topbar_link(d, kind, action, false)
}

/// A `.topbar-icon` link, amber while its page is the current route.
fn topbar_link<'a>(d: Design, kind: Icon, action: Action, current: bool) -> Element<'a, Message> {
    const TOPBAR_ICON_STROKE: f32 = 1.5;
    button(super::icon_face::icon_face(
        kind,
        20.0,
        30.0,
        TOPBAR_ICON_STROKE,
        d.color(if current { "amber" } else { "muted" }),
        d.color("bright"),
    ))
    .padding(0)
    .width(30)
    .height(30)
    .style(|_, _| iced::widget::button::Style::default())
    .on_press(Message::Ui(action))
    .into()
}
pub fn plain<'a>(
    d: Design,
    label: impl Into<iced::widget::text::Fragment<'a>>,
    action: Action,
) -> Element<'a, Message> {
    button(txt(d, label, 12.0))
        .padding([4, 8])
        .style(design::quiet)
        .on_press(Message::Ui(action))
        .into()
}
/// A `.btn`, or `.btn.btn-primary` when `primary`.
pub fn btn<'a>(
    d: Design,
    label: &str,
    message: Option<Message>,
    primary: bool,
) -> Element<'a, Message> {
    btn_sized(d, label, message, primary, false)
}

/// `.btn.btn-quiet.btn-quiet-danger`: borderless and muted until hovered,
/// when it turns red.
pub fn btn_quiet_danger<'a>(
    d: Design,
    label: &str,
    message: Option<Message>,
) -> Element<'a, Message> {
    btn_quiet_tone(d, label, message, true, false)
}

/// `.btn.btn-quiet`: borderless and muted, brightening over a tint on hover.
pub fn btn_quiet<'a>(d: Design, label: &str, message: Option<Message>) -> Element<'a, Message> {
    btn_quiet_tone(d, label, message, false, false)
}

/// `.btn.btn-quiet.btn-lg`: a quiet button at the control height with 14px sides.
pub fn btn_quiet_lg<'a>(d: Design, label: &str, message: Option<Message>) -> Element<'a, Message> {
    btn_quiet_tone(d, label, message, false, true)
}

fn btn_quiet_tone<'a>(
    d: Design,
    label: &str,
    message: Option<Message>,
    danger: bool,
    large: bool,
) -> Element<'a, Message> {
    const BTN_LINE: f32 = 1.5;
    const DISABLED_OPACITY: f32 = 0.45;
    let size = d.px("btn-size");
    let padding = if large {
        btn_lg_padding(d)
    } else {
        design::inside_border(d.padding("btn-pad"), 1.0)
    };
    button(
        text(d.btn_label(label))
            .size(size)
            .font(d.btn_font())
            .line_height(iced::widget::text::LineHeight::Absolute(
                (size * BTN_LINE).into(),
            ))
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding(padding)
    .style(move |_, status| {
        use iced::widget::button::Status;
        let hot = matches!(status, Status::Hovered | Status::Pressed);
        let red = d.color("red");
        let (background, text, border) = match (hot, danger) {
            (true, true) => (Some(design::mix(red, 10.0)), red, design::mix(red, 45.0)),
            (true, false) => (
                Some(d.color("hover-tint")),
                d.color("bright"),
                iced::Color::TRANSPARENT,
            ),
            _ => (None, d.color("muted"), iced::Color::TRANSPARENT),
        };
        let alpha = if status == Status::Disabled {
            DISABLED_OPACITY
        } else {
            1.0
        };
        iced::widget::button::Style {
            background: background.map(Into::into),
            text_color: text.scale_alpha(alpha),
            border: Border {
                color: border,
                width: 1.0,
                radius: d.px("radius-btn").into(),
            },
            ..Default::default()
        }
    })
    .on_press_maybe(message)
    .into()
}

/// `.btn.btn-lg`: a `.btn` at the control height with 14px sides.
pub fn btn_lg<'a>(
    d: Design,
    label: &str,
    message: Option<Message>,
    primary: bool,
) -> Element<'a, Message> {
    btn_sized(d, label, message, primary, true)
}

/// `.btn-lg` padding: the control height with 14px sides, inside a 1px border.
fn btn_lg_padding(d: Design) -> iced::Padding {
    const BTN_LINE: f32 = 1.5;
    const LARGE_SIDE: f32 = 14.0;
    let vertical = ((d.px("control-h") - d.px("btn-size") * BTN_LINE) / 2.0).max(1.0);
    iced::Padding {
        top: vertical,
        bottom: vertical,
        left: LARGE_SIDE + 1.0,
        right: LARGE_SIDE + 1.0,
    }
}

/// The width of a `.btn` holding `label`.
pub fn btn_width(d: Design, label: &str) -> f32 {
    let padding = design::inside_border(d.padding("btn-pad"), 1.0);
    super::ellipsis::width(&d.btn_label(label), d.px("btn-size"), d.btn_font())
        + padding.left
        + padding.right
}

fn btn_sized<'a>(
    d: Design,
    label: &str,
    message: Option<Message>,
    primary: bool,
    large: bool,
) -> Element<'a, Message> {
    const BTN_LINE: f32 = 1.5;
    let size = d.px("btn-size");
    let padding = if large {
        btn_lg_padding(d)
    } else {
        design::inside_border(d.padding("btn-pad"), 1.0)
    };
    button(
        text(d.btn_label(label))
            .size(size)
            .font(if primary {
                d.btn_primary_font()
            } else {
                d.btn_font()
            })
            .line_height(iced::widget::text::LineHeight::Absolute(
                (size * BTN_LINE).into(),
            ))
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding(padding)
    .style(if primary {
        design::btn_primary
    } else {
        design::btn
    })
    .on_press_maybe(message)
    .into()
}

/// `.term-overlay` and its `.term-overlay-card`, centered over the terminal.
fn term_overlay<'a>(d: Design, card: iced::widget::Column<'a, Message>) -> Element<'a, Message> {
    const CARD_MAX_WIDTH: f32 = 560.0;
    container(
        container(card.spacing(12).align_x(iced::Center))
            .max_width(CARD_MAX_WIDTH)
            .padding(design::inside_border([24, 32], 1.0))
            .style(move |_| container::Style {
                background: Some(d.color("panel").into()),
                border: Border {
                    color: d.color("line"),
                    width: 1.0,
                    radius: d.px("radius-box").into(),
                },
                ..Default::default()
            }),
    )
    .center(Fill)
    .style(move |_| container::Style {
        background: Some(design::over(d.color("scrim"), d.color("bg")).into()),
        ..Default::default()
    })
    .into()
}

fn overlay_line<'a>(d: Design, value: String, color: &str) -> iced::widget::Text<'a> {
    txt(d, value, 13.0)
        .line_height(iced::widget::text::LineHeight::Absolute(19.5.into()))
        .align_x(iced::Center)
        .color(d.color(color))
}

pub(super) fn rule(d: Design) -> Element<'static, Message> {
    container(space::horizontal())
        .height(1)
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(d.color("line").into()),
            ..Default::default()
        })
        .into()
}
pub(super) fn dot(color: Color, size: f32) -> Element<'static, Message> {
    container(space::horizontal())
        .width(size)
        .height(size)
        .style(move |_| container::Style {
            background: Some(color.into()),
            border: Border {
                radius: size.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}
fn branch_hint(git: &pm_protocol::domain::SessionGit) -> Option<(String, bool)> {
    if git.branch.is_empty() {
        return None;
    }
    let linked =
        !git.worktree.is_empty() && !git.repo_root.is_empty() && git.worktree != git.repo_root;
    let hint = if linked {
        format!("{} in worktree {}", git.branch, git.worktree)
    } else {
        format!("Branch {}", git.branch)
    };
    Some((hint, linked))
}

fn session_branch(
    d: Design,
    git: Option<&pm_protocol::domain::SessionGit>,
    sidebar_width: f32,
) -> Option<Element<'static, Message>> {
    let git = git?;
    let (_, linked) = branch_hint(git)?;
    const OTHER_ROW_CONTENT_WIDTH: f32 = 218.0;
    let name_width = (sidebar_width - OTHER_ROW_CONTENT_WIDTH).max(24.0);
    let mut badge = row![
        Icon::Branch.svg(11.0, d.color("slate")),
        container(
            txt(d, git.branch.clone(), 11.0)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(d.color("slate"))
        )
        .max_width(name_width)
        .clip(true),
    ]
    .spacing(4)
    .align_y(iced::Center);
    if linked {
        badge = badge.push(Icon::Worktree.svg(11.0, d.color("muted")));
    }
    Some(badge.into())
}

fn role_badge(d: Design, role: SessionRole) -> Element<'static, Message> {
    let (icon, label, palette) = match role {
        SessionRole::Worker => (
            Icon::Worker,
            "Worker",
            ("role-bg", "role-line", "role-text"),
        ),
        SessionRole::Supervisor => (
            Icon::Supervisor,
            "Supervisor",
            ("supervisor-bg", "supervisor-line", "supervisor-text"),
        ),
    };
    let _ = label;
    container(icon.svg(13.0, d.color(palette.2)))
        .center(22)
        .style(move |_| container::Style {
            background: Some(d.color(palette.0).into()),
            border: Border {
                color: d.color(palette.1),
                radius: 5.0.into(),
                width: 1.0,
            },
            ..Default::default()
        })
        .into()
}
/// The dashboard `StateBadge`: `.badge` plus the state's `.st-*` colors.
pub(super) fn state_badge(d: Design, state: SessionState) -> Element<'static, Message> {
    state_chip(d, state, None)
}

/// A `.badge.st-*` in a state's colors, holding `text` in place of the state's name.
pub(super) fn state_chip(
    d: Design,
    state: SessionState,
    text: Option<&str>,
) -> Element<'static, Message> {
    const BADGE_LINE_HEIGHT: f32 = 1.5;
    const FAINT_FILL: f32 = 8.0;
    const STRONG_FILL: f32 = 10.0;
    let clear = Color::TRANSPARENT;
    let (label, color, border, fill, weight) = match state {
        SessionState::Starting => (
            "starting",
            d.color("slate"),
            d.color("slate"),
            design::mix(d.color("slate"), FAINT_FILL),
            iced::font::Weight::Normal,
        ),
        SessionState::Working => (
            "working",
            d.color("blue"),
            d.color("blue"),
            design::mix(d.color("blue"), STRONG_FILL),
            iced::font::Weight::Normal,
        ),
        SessionState::NeedsInput => (
            "needs input",
            d.color("accent-ink"),
            d.color("amber"),
            d.color("amber"),
            iced::font::Weight::Bold,
        ),
        SessionState::Idle => (
            "idle",
            d.color("green"),
            d.color("green"),
            design::mix(d.color("green"), FAINT_FILL),
            iced::font::Weight::Normal,
        ),
        SessionState::Exited => (
            "exited",
            d.color("muted"),
            d.color("line"),
            clear,
            iced::font::Weight::Normal,
        ),
        SessionState::Failed => (
            "failed",
            d.color("red"),
            d.color("red"),
            design::mix(d.color("red"), STRONG_FILL),
            iced::font::Weight::Normal,
        ),
        SessionState::AwaitingWorker => (
            "awaiting worker",
            d.color("slate"),
            d.color("line"),
            clear,
            iced::font::Weight::Normal,
        ),
    };
    let size = d.px("badge-size");
    let label = text.unwrap_or(label);
    let label = if d.value("badge-transform") == "uppercase" {
        label.to_uppercase()
    } else {
        d.sentence(label)
    };
    container(
        iced::widget::text(label)
            .size(size)
            .font(d.weight(weight))
            .line_height(iced::widget::text::LineHeight::Absolute(
                (size * BADGE_LINE_HEIGHT).into(),
            ))
            .color(color),
    )
    .padding(design::inside_border(d.padding("badge-pad"), 1.0))
    .style(move |_| container::Style {
        background: Some(fill.into()),
        border: Border {
            color: border,
            width: 1.0,
            radius: d.px("radius-badge").into(),
        },
        ..Default::default()
    })
    .into()
}

pub(super) fn state_color(d: Design, state: SessionState) -> Color {
    d.color(match state {
        SessionState::Working => "blue",
        SessionState::NeedsInput => "amber",
        SessionState::Failed => "red",
        SessionState::Starting | SessionState::AwaitingWorker => "slate",
        SessionState::Idle => "green",
        SessionState::Exited => "muted",
    })
}

/// The overlay drawn above the page, leaving out an approval the split
/// Approvals sheet already shows beside its list.
fn shown_overlay(app: &App) -> Option<&Overlay> {
    app.ui.overlay.as_ref().filter(|overlay| {
        !(matches!(overlay, Overlay::Approval(_)) && super::approvals::split(app))
    })
}

fn sheet_view(app: &App) -> Option<Element<'_, Message>> {
    match &app.ui.route {
        Route::Settings(section) => Some(super::settings::view(app, section)),
        Route::Approvals => Some(super::approvals::view(app)),
        _ => None,
    }
}

pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let overlay = shown_overlay(app);
    let main = match &app.ui.route {
        Route::Sessions | Route::Settings(_) | Route::Approvals => sessions(app),
        Route::Review(_) => super::reviews::view(app),
    };
    let review = matches!(app.ui.route, Route::Review(_));
    let body: Element<_> = if review || app.ui.focus {
        main
    } else {
        let mut body = row![sidebar(app), main].height(Fill);
        if let Some(panel) = super::session_panel::view(app) {
            body = body.push(panel);
        }
        body.into()
    };
    let mut content = column![].height(Fill).width(Fill);
    if !app.ui.focus && !review {
        content = content.push(topbar(app));
    }
    for (index, notice) in app.ui.security_notices.iter().enumerate() {
        content = content.push(
            container(
                row![
                    txt(
                        d,
                        format!(
                            "{} — {}: {}",
                            super::alerts::security_title(notice.kind),
                            notice.subject,
                            notice.detail
                        ),
                        12.0
                    )
                    .color(d.color("amber"))
                    .width(Fill),
                    plain(d, "Dismiss", Action::DismissSecurityNotice(index)),
                ]
                .spacing(10)
                .align_y(iced::Center),
            )
            .padding([6, 10])
            .width(Fill)
            .style(move |_| d.surface("panel")),
        );
    }
    if !app.status.is_empty() {
        content = content.push(
            container(
                row![
                    txt(d, &app.status, 12.0).color(d.color("red")).width(Fill),
                    icon(d, Icon::Close, Action::DismissStatus),
                ]
                .spacing(10)
                .align_y(iced::Center),
            )
            .padding(iced::Padding {
                top: 4.0,
                right: 4.0,
                bottom: 4.0,
                left: 12.0,
            })
            .width(Fill)
            .style(move |_| d.surface("danger-bg")),
        );
    }
    content = content.push(body);
    let sheet = sheet_view(app);
    let base = super::controls::gate(
        container(content).style(design::background),
        sheet.is_some(),
    );
    // Alert cards sit in the top-right over the sheet's close button, so they
    // wait until the sheet is gone.
    let show_alerts = sheet.is_none() && !app.ui.alerts.is_empty() && overlay.is_none();
    // The page stays the first layer whether or not alerts show, so an
    // arriving alert keeps its widget state, such as scroll positions.
    let mut layers = stack![base];
    if let Some(sheet) = sheet {
        layers = layers.push(sheet);
    }
    if show_alerts {
        layers = layers.push(super::alerts::view(app, !(app.ui.focus || review)));
    }
    let base: Element<_> = layers.into();
    let floating_search = app.ui.search_open
        && (!app.ui.show_all_search_results || app.ui.collapsed)
        && !app.ui.focus
        && app.ui.route == Route::Sessions
        && overlay.is_none();
    let shares_open = matches!(overlay, Some(Overlay::Shares));
    let editor_page = matches!(overlay, Some(Overlay::ConnectionEditor));
    let base = super::controls::gate(
        base,
        (overlay.is_some() && !shares_open && !editor_page) || floating_search,
    );
    let popover = match overlay {
        Some(Overlay::PaneMenu { id, pane, point }) => {
            let (menu, height) = pane_menu(app, id, *pane);
            Some((
                menu,
                terminal_menu_position(point.x, app.ui.viewport.width, TERMINAL_MENU_WIDTH),
                terminal_menu_position(point.y, app.ui.viewport.height, height),
            ))
        }
        Some(Overlay::ShareMenu(forward, point)) => {
            let (menu, height) = share_context_menu(app, *forward);
            Some((
                menu,
                terminal_menu_position(point.x, app.ui.viewport.width, TERMINAL_MENU_WIDTH),
                terminal_menu_position(point.y, app.ui.viewport.height, height),
            ))
        }
        Some(Overlay::TerminalMenu(terminal, point)) => {
            let (menu, height) = terminal_menu(app, *terminal);
            Some((
                menu,
                terminal_menu_position(point.x, app.ui.viewport.width, TERMINAL_MENU_WIDTH),
                terminal_menu_position(point.y, app.ui.viewport.height, height),
            ))
        }
        Some(Overlay::SessionMenu(id)) => {
            let (menu, height) = session_menu(app, *id);
            let at = session_menu_position(app, *id, height);
            Some((menu, at.x, at.y))
        }
        Some(Overlay::BucketMenu(id)) => {
            let (menu, height) = bucket_menu(app, *id);
            let at = menu_below_end(app, &bucket_menu_key(*id), height);
            Some((menu, at.x, at.y))
        }
        Some(Overlay::Spawn(_)) if !app.ui.spawn.dialog => {
            let at = super::spawn::placement(app);
            Some((super::spawn::view(app), at.x, at.y))
        }
        Some(Overlay::Account) => {
            let width = ACCOUNT_MENU_WIDTH.min(app.ui.viewport.width);
            Some((
                account_menu(app, width),
                account_menu_x(app.ui.viewport.width, width),
                TOPBAR_HEIGHT,
            ))
        }
        _ => None,
    };
    if let Some((menu, x, y)) = popover {
        let dismiss = mouse_area(container(space::horizontal()).width(Fill).height(Fill))
            .on_press(Message::Ui(Action::CloseOverlay))
            .on_right_press(Message::Ui(Action::CloseOverlay));
        stack![
            base,
            dismiss,
            container(opaque(covering_pages(menu)))
                .id(super::controls::MODAL_SCOPE)
                .padding(iced::Padding {
                    left: x,
                    top: y,
                    ..Default::default()
                })
        ]
        .into()
    } else if editor_page {
        stack![base].into()
    } else if shares_open {
        stack![
            base,
            mouse_area(container(space::horizontal()).width(Fill).height(Fill))
                .on_press(Message::Ui(Action::CloseOverlay))
        ]
        .into()
    } else if let Some(overlay) = overlay {
        let backdrop = mouse_area(
            container(space::horizontal())
                .width(Fill)
                .height(Fill)
                .style(move |_| container::Style {
                    background: Some(d.color("scrim").into()),
                    ..Default::default()
                }),
        )
        .on_press(Message::Ui(Action::CloseOverlay));
        if matches!(overlay, Overlay::Spawn(_)) {
            return stack![base, backdrop, opaque(super::spawn::dialog(app))].into();
        }
        if matches!(overlay, Overlay::WorkerEnroll) {
            return stack![
                base,
                backdrop,
                opaque(super::worker_enrollment::dialog(app))
            ]
            .into();
        }
        if let Overlay::SessionInfo(id) = overlay {
            if let Some(session) = app.sessions.get(id) {
                return stack![
                    base,
                    backdrop,
                    opaque(super::session_info::dialog(app, session))
                ]
                .into();
            }
        }
        let modal = overlay_view(app, overlay);
        stack![base, backdrop, container(opaque(modal)).center(Fill)].into()
    } else if floating_search {
        let dismiss = mouse_area(container(space::horizontal()).width(Fill).height(Fill))
            .on_press(Message::Ui(Action::ToggleSearch))
            .on_right_press(Message::Ui(Action::ToggleSearch));
        stack![base, dismiss, {
            let (left, top, _) = super::switcher::frame(app);
            container(opaque(super::switcher::view(app))).padding(iced::Padding {
                left,
                top,
                ..Default::default()
            })
        }]
        .into()
    } else if app.ui.focus {
        stack![
            base,
            container(icon(d, Icon::Focus, Action::ToggleFocus))
                .padding(8)
                .align_right(Fill)
        ]
        .into()
    } else {
        stack![base].into()
    }
}

fn topbar(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let open_account = matches!(app.ui.overlay, Some(Overlay::Account));
    let brand = svg(svg::Handle::from_memory(if d.dark {
        include_bytes!("../../../../web/public/brand/puppet-master-mark-color-dark.svg").as_slice()
    } else {
        include_bytes!("../../../../web/public/brand/puppet-master-mark-color-light.svg").as_slice()
    }))
    .width(28)
    .height(28);
    let version = app
        .data
        .build
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("…");
    let stamp: Element<'_, Message> =
        if super::settings::published_update(&app.data.build).is_some() {
            button(
                row![
                    Icon::Download.svg(13.0, d.color("amber")),
                    txt(d, format!("v{version}"), 11.0).color(d.color("amber"))
                ]
                .spacing(4)
                .align_y(iced::Center),
            )
            .padding(0)
            .style(design::quiet)
            .on_press(Message::Ui(Action::Overlay(Overlay::ControllerUpdate)))
            .into()
        } else {
            txt(d, format!("v{version}"), 11.0)
                .color(d.color("muted"))
                .into()
        };
    let mut content = row![
        button(brand)
            .padding(0)
            .style(design::quiet)
            .on_press(Message::Ui(Action::Sessions)),
        stamp,
        row![
            dot(d.color(if app.online { "green" } else { "amber" }), 7.0),
            txt(
                d,
                d.sentence(&d.label(if app.online { "online" } else { "connecting" })),
                11.0
            )
            .font(d.font())
            .color(d.color("muted"))
        ]
        .spacing(6)
        .align_y(iced::Center)
    ]
    .spacing(14)
    .align_y(iced::Center);
    const TALLY_SIZE: f32 = 10.5;
    let tally_line =
        iced::widget::text::LineHeight::Absolute((TALLY_SIZE * BODY_LINE_HEIGHT).into());
    let mut counts = row![].align_y(iced::Center);
    let mut any = false;
    let active_filter = app.active_state_filter();
    for (state, label) in STATE_TALLIES {
        let active = active_filter == Some(state);
        let count = app
            .sessions
            .values()
            .filter(|s| app.sidebar_visible(s) && super::state::rollup(s.state) == state)
            .count();
        if count == 0 {
            continue;
        }
        if any {
            counts = counts.push(
                container(
                    txt(d, "·", TALLY_SIZE)
                        .line_height(tally_line)
                        .color(d.color("line")),
                )
                .padding([0, 3]),
            );
        }
        any = true;
        let tally = iced::widget::rich_text([
            iced::widget::text::Span::<'static, ()>::new(count.to_string())
                .font(d.weight(iced::font::Weight::Bold))
                .color(state_color(d, state)),
            iced::widget::text::Span::new(format!(" {label}")),
        ])
        .size(TALLY_SIZE)
        .font(d.font())
        .line_height(tally_line);
        counts = counts.push(
            button(tally)
                .padding([0, 1])
                .style(move |theme, status| {
                    let d = Design::of(theme);
                    let hovered = matches!(
                        status,
                        iced::widget::button::Status::Hovered
                            | iced::widget::button::Status::Pressed
                    );
                    let text = d.color(if active || hovered { "bright" } else { "muted" });
                    let underline = if active {
                        Some(text)
                    } else if hovered {
                        Some(d.color("line"))
                    } else {
                        None
                    };
                    iced::widget::button::Style {
                        text_color: text,
                        shadow: underline.map_or_else(iced::Shadow::default, |color| {
                            iced::Shadow {
                                color,
                                offset: iced::Vector::new(0.0, 1.0),
                                blur_radius: 0.0,
                            }
                        }),
                        ..Default::default()
                    }
                })
                .on_press(Message::Ui(Action::State(Some(state)))),
        );
    }
    content = content.push(counts).push(space::horizontal());
    content = content
        .push(topbar_icon(
            d,
            match app.ui.appearance {
                super::design::Appearance::System => Icon::System,
                super::design::Appearance::Light => Icon::Sun,
                super::design::Appearance::Dark => Icon::Moon,
            },
            Action::CycleAppearance,
        ))
        .push(approvals_button(app))
        .push(topbar_icon(d, Icon::Focus, Action::ToggleFocus))
        .push(topbar_link(
            d,
            Icon::Settings,
            Action::Settings("appearance".into()),
            matches!(app.ui.route, Route::Settings(_)),
        ))
        .push(
            button(txt(d, &app.username, d.px("base-font-size")))
                .padding(design::inside_border([3, 7], 1.0))
                .style(move |theme, status| {
                    let d = Design::of(theme);
                    let hot = open_account
                        || matches!(
                            status,
                            iced::widget::button::Status::Hovered
                                | iced::widget::button::Status::Pressed
                        );
                    iced::widget::button::Style {
                        background: hot.then(|| d.color("panel-2").into()),
                        text_color: d.color(if hot { "bright" } else { "muted" }),
                        border: Border {
                            color: d.color("line"),
                            width: if hot { 1.0 } else { 0.0 },
                            radius: d.px("radius-btn").into(),
                        },
                        ..Default::default()
                    }
                })
                .id(ACCOUNT_BUTTON)
                .on_press(Message::Ui(Action::Overlay(Overlay::Account))),
        );
    container(column![
        container(content)
            .padding([0, 16])
            .height(TOPBAR_HEIGHT - 1.0)
            .align_y(iced::Center),
        rule(d)
    ])
    .height(TOPBAR_HEIGHT)
    .width(Fill)
    .style(move |_| d.surface("chrome-bg"))
    .into()
}
fn sidebar(app: &App) -> Element<'_, Message> {
    let key = (
        app.revision,
        app.session,
        app.bucket,
        (app.ui.all, app.ui.needs_scope),
        app.ui.collapsed,
        app.ui.search_open,
        (
            app.ui.search.clone(),
            app.ui.search_index,
            app.ui.control_focus,
            app.ui.show_all_search_results,
        ),
        app.ui.design.theme,
        app.ui.design.dark,
        app.ui.now / 1000,
        app.show_ended,
        (
            app.ui.sidebar_width.to_bits(),
            app.ui.sidebar_style,
            app.ui.offline_workers_open,
            app.ui.older_open,
        ),
    );
    let panel = iced::widget::lazy(key, move |_| sidebar_contents(app));
    if app.ui.collapsed {
        return panel.into();
    }
    let d = app.ui.design;
    let handle = mouse_area(
        row![
            container(space::horizontal())
                .width(super::sidebar_width::HANDLE_WIDTH - 1.0)
                .height(Fill)
                .style(move |_| d.surface("chrome-bg")),
            container(space::horizontal())
                .width(1)
                .height(Fill)
                .style(move |_| container::Style {
                    background: Some(d.color("chrome-line").into()),
                    ..Default::default()
                }),
        ]
        .height(Fill),
    )
    .interaction(iced::mouse::Interaction::ResizingHorizontally)
    .on_move(|position| Message::SidebarResizeGrip(position.x))
    .on_press(Message::BeginSidebarResize);
    row![panel, handle].height(Fill).into()
}
fn sidebar_toggle(collapsed: bool, mac: bool) -> (String, Icon) {
    let shortcut = if mac { "⌘\\" } else { "Ctrl+Shift+\\" };
    let (verb, glyph) = if collapsed {
        ("Show", Icon::ShowSessions)
    } else {
        ("Hide", Icon::HideSessions)
    };
    (format!("{verb} the session list ({shortcut})"), glyph)
}

/// `.sb-scroll` reserves an 8px scrollbar gutter inside the sidebar's 1px
/// border, which is 3px more than the resize handle already covers.
const LIST_GUTTER_BEYOND_HANDLE: f32 = 3.0;
const BUCKET_ROW_PADDING_RIGHT: f32 = 6.0;

/// `.sb-icon-btn` and `.sb-menu-btn`: a 22px square holding a text glyph.
fn bucket_glyph_button(
    d: Design,
    glyph: &'static str,
    action: Action,
) -> Element<'static, Message> {
    button(
        container(
            txt(d, glyph, d.px("base-font-size"))
                .line_height(iced::widget::text::LineHeight::Relative(1.0))
                .style(|_: &iced::Theme| iced::widget::text::Style { color: None }),
        )
        .center(Fill),
    )
    .width(22)
    .height(22)
    .padding(0)
    .style(move |_, status| {
        let hot = matches!(
            status,
            iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
        );
        iced::widget::button::Style {
            background: hot.then(|| d.color("panel-2").into()),
            text_color: d.color(if hot { "bright" } else { "muted" }),
            border: Border {
                radius: d.px("radius-item").into(),
                ..Default::default()
            },
            ..Default::default()
        }
    })
    .on_press(Message::Ui(action))
    .into()
}
const CARET_EM: f32 = 0.9;

fn sidebar_contents(app: &App) -> Element<'static, Message> {
    let d = app.ui.design;
    let quiet = |kind: Icon, height: f32, action: Action| {
        button(
            container(kind.svg(if height == 22.0 { 12.0 } else { 14.0 }, d.color("muted")))
                .center(Fill),
        )
        .width(38)
        .height(height)
        .padding(0)
        .style(design::quiet)
        .on_press(Message::Ui(action))
    };
    let toggle_sidebar = || {
        let (_, glyph) = sidebar_toggle(app.ui.collapsed, crate::keys::history_platform_is_mac());
        quiet(glyph, 22.0, Action::ToggleSidebar)
    };
    let all = app.ui.all && !app.ui.needs_scope;
    let mut rail = column![
        toggle_sidebar(),
        quiet(Icon::Search, 26.0, Action::ToggleSearch),
        super::rail::decorate(
            button(
                container(Icon::All.svg(17.0, d.color(if all { "bright" } else { "muted" })))
                    .center(Fill)
            )
            .width(38)
            .height(38)
            .padding(0)
            .style(move |_, status| super::rail::style(d, all, None, false, false, status))
            .on_press(Message::Ui(Action::All)),
            d,
            all,
            false,
            Default::default()
        ),
        container(space::horizontal())
            .width(24)
            .height(1)
            .style(move |_| container::Style {
                background: Some(d.color("line").into()),
                ..Default::default()
            })
    ]
    .spacing(10)
    .padding([10, 0])
    .align_x(iced::Center)
    .width(Fill);
    let mut buckets: Vec<_> = app.buckets.values().collect();
    buckets.sort_by_key(|b| (b.position, b.id));
    let monograms = super::buckets::monograms(buckets.iter().copied());
    for bucket in buckets.iter().copied() {
        let letters = bucket
            .icon
            .text
            .as_ref()
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| {
                monograms
                    .get(&bucket.id)
                    .cloned()
                    .unwrap_or_else(|| "?".into())
            });
        let tally = app
            .ui
            .session_status
            .buckets
            .get(&bucket.id)
            .copied()
            .unwrap_or_default();
        let selected = !app.ui.all && app.bucket == Some(bucket.id);
        let color = bucket
            .icon
            .color
            .as_deref()
            .and_then(|c| design::parse_color(c, true));
        let image = app.ui.bucket_images.get(bucket.id);
        let has_image = image.is_some();
        let radius = d.px("radius-card");
        let face: Element<'static, Message> = if let Some(handle) = image {
            iced::widget::image(handle)
                .width(Fill)
                .height(Fill)
                .content_fit(iced::ContentFit::Cover)
                .border_radius((radius - 1.0).max(0.0))
                .into()
        } else {
            let size = if letters.chars().count() >= 3 {
                11.0
            } else {
                16.0
            };
            container(txt(d, letters, size).font(iced::Font {
                weight: iced::font::Weight::Bold,
                ..d.font()
            }))
            .center(Fill)
            .into()
        };
        rail = rail.push(super::rail::decorate(
            button(face)
                .width(38)
                .height(38)
                .padding(0)
                .style(move |_, status| {
                    super::rail::style(d, selected, color, has_image, tally.needs > 0, status)
                })
                .on_press(Message::Bucket(bucket.id)),
            d,
            selected,
            has_image,
            tally,
        ));
    }
    let rail = container(
        super::scroll_fade::fade(&app.ui.scroll_fade, "sidebar-rail", scrollable(rail))
            .width(RAIL_WIDTH),
    )
    .width(RAIL_WIDTH)
    .height(Fill)
    .style(move |_| d.surface("panel-3"));
    if app.ui.collapsed {
        if app.ui.sidebar_style == super::appearance::SidebarStyle::Dropdown {
            return container(
                column![toggle_sidebar()]
                    .padding([10, 0])
                    .align_x(iced::Center)
                    .width(Fill),
            )
            .width(RAIL_WIDTH)
            .height(Fill)
            .style(move |_| d.surface("panel-3"))
            .into();
        }
        return rail.into();
    }
    let mut sessions = column![].spacing(0);
    let active_filter = app.active_state_filter();
    let empty_filter =
        app.ui.search.trim().is_empty() && app.rows.is_empty() && active_filter.is_some();
    if app.ui.needs_scope
        && app.rows.is_empty()
        && app.ui.search.trim().is_empty()
        && !app.search_preview()
    {
        sessions = sessions.push(
            container(txt(d, "nothing needs you right now", 12.0).color(d.color("muted")))
                .padding([16, 14]),
        );
    } else if empty_filter {
        if let Some((_, label)) = STATE_TALLIES
            .into_iter()
            .find(|(state, _)| Some(*state) == active_filter)
        {
            sessions = sessions.push(
                container(
                    column![
                        txt(d, format!("no {label} sessions here"), 12.0).color(d.color("muted")),
                        plain(d, "show every session", Action::State(None)),
                    ]
                    .spacing(4),
                )
                .padding([16, 14]),
            );
        }
    }
    for bucket in buckets.into_iter().filter(|bucket| {
        if empty_filter {
            return false;
        }
        app.ui.all || !app.ui.search.trim().is_empty() || app.bucket == Some(bucket.id)
    }) {
        let count = app
            .rows
            .iter()
            .filter(|s| session_bucket(app, s.id) == Some(bucket.id))
            .count();
        if count == 0
            && (app.ui.needs_scope || active_filter.is_some() || !app.ui.search.trim().is_empty())
        {
            continue;
        }
        let group_toggle =
            app.ui.search.trim().is_empty() && (app.ui.all || app.bucket != Some(bucket.id));
        let collapsed = group_toggle && app.ui.collapsed_buckets.contains(&bucket.id);
        let head_font = d.weight(iced::font::Weight::Bold);
        let head_line = iced::widget::text::LineHeight::Absolute((11.0 * BODY_LINE_HEIGHT).into());
        let name = txt(d, d.label(&bucket.name), 11.0)
            .font(head_font)
            .line_height(head_line)
            .color(d.color("slate"));
        let heading: Element<'_, Message> = if group_toggle {
            let mut heading = row![
                txt(d, if collapsed { "▸" } else { "▾" }, 11.0)
                    .font(head_font)
                    .line_height(head_line)
                    .width(11.0 * CARET_EM)
                    .color(d.color("muted")),
                name,
            ]
            .spacing(4)
            .align_y(iced::Center);
            if collapsed {
                let (total, unseen) = bucket_attention(app, bucket.id);
                if total > 0 {
                    heading = heading.push(descendant_attention(d, total, unseen));
                }
            }
            button(heading)
                .padding([5, 12])
                .width(Fill)
                .style(design::quiet)
                .on_press(Message::Ui(Action::ToggleBucketGroup(bucket.id)))
                .into()
        } else {
            container(name).padding([5, 12]).width(Fill).into()
        };
        let header = row![
            heading,
            super::probe::probe(
                super::spawn::trigger_key(bucket.id),
                bucket_glyph_button(d, "＋", Action::Overlay(Overlay::Spawn(bucket.id)))
            ),
            super::probe::probe(
                bucket_menu_key(bucket.id),
                bucket_glyph_button(d, "⋯", Action::Overlay(Overlay::BucketMenu(bucket.id)))
            )
        ]
        .padding(iced::Padding {
            right: BUCKET_ROW_PADDING_RIGHT,
            ..Default::default()
        })
        .align_y(iced::Center);
        sessions = sessions.push(header);
        if collapsed {
            continue;
        }
        if count == 0 {
            sessions = sessions.push(
                container(txt(d, "no sessions in this bucket yet", 12.0).color(d.color("muted")))
                    .padding([16, 14]),
            );
        }
        let rows: Vec<&crate::SessionRow> = app
            .rows
            .iter()
            .filter(|s| session_bucket(app, s.id) == Some(bucket.id))
            .collect();
        let single_bucket = !group_toggle && app.ui.search.trim().is_empty() && !app.ui.needs_scope;
        let members: Vec<&pm_protocol::domain::Session> =
            rows.iter().map(|row| &app.sessions[&row.id]).collect();
        let entries = if app.ui.search.trim().is_empty() {
            super::supervisor_tree::entries(&members)
        } else {
            (0..rows.len()).map(Entry::Session).collect()
        };
        let stale = if single_bucket {
            super::stale_rows::older_rows(
                &entries,
                |entry: &Entry| entry.members().into_iter().map(|i| members[i]).collect(),
                app.ui.now,
                app.session,
            )
        } else {
            Vec::new()
        };
        let render = |entries: &mut dyn Iterator<Item = &Entry>| {
            let mut after_group = false;
            entries
                .map(|entry| {
                    let element = match entry {
                        Entry::Session(index) => sidebar_row(app, rows[*index], true),
                        Entry::Group {
                            supervisor,
                            workers,
                        } => supervisor_group(
                            app,
                            rows[*supervisor],
                            workers.iter().map(|&index| rows[index]).collect(),
                            after_group,
                        ),
                    };
                    after_group = matches!(entry, Entry::Group { .. });
                    element
                })
                .collect::<Vec<_>>()
        };
        sessions = sessions.extend(render(
            &mut entries
                .iter()
                .enumerate()
                .filter(|(index, _)| !stale.contains(index))
                .map(|(_, entry)| entry),
        ));
        if !stale.is_empty() {
            sessions = sessions.push(stale_toggle(d, app.ui.older_open, stale.len()));
            if app.ui.older_open {
                sessions = sessions.extend(render(&mut stale.iter().map(|&index| &entries[index])));
            }
        }
    }
    let mut unfiled = app
        .rows
        .iter()
        .filter(|row| session_bucket(app, row.id).is_none())
        .peekable();
    if unfiled.peek().is_some() {
        sessions = sessions.push(
            container(txt(d, d.label("unfiled"), 11.0).color(d.color("slate"))).padding([5, 12]),
        );
        sessions = sessions.extend(unfiled.map(|row| sidebar_row(app, row, true)));
    }
    let searching = !app.ui.search.trim().is_empty();
    if searching || (app.show_ended && !app.ui.needs_scope) {
        let search = &app.ui.session_search;
        if let Some(error) = &search.error {
            sessions = sessions
                .push(container(txt(d, error.clone(), 12.0).color(d.color("red"))).padding(8));
        }
        if !search.cursor.is_empty() {
            let loading = search.pending.is_some();
            sessions = sessions.push(
                container(
                    button(txt(d, if loading { "loading…" } else { "load more" }, 12.0))
                        .style(design::quiet)
                        .padding([4, 8])
                        .on_press_maybe(
                            (app.online && !loading)
                                .then_some(Message::Ui(Action::MoreSessionPage)),
                        ),
                )
                .padding(8),
            );
        } else if search.pending.is_some() && !searching {
            sessions = sessions.push(
                container(txt(d, "Loading older sessions…", 12.0).color(d.color("muted")))
                    .padding(8),
            );
        } else if searching
            && app.rows.is_empty()
            && active_filter.is_some()
            && search.error.is_none()
            && search.has_results()
        {
            sessions = sessions.push(
                container(
                    column![
                        txt(d, "No search results match the status filter", 12.0)
                            .color(d.color("muted")),
                        plain(d, "Clear status filter", Action::State(None)),
                    ]
                    .spacing(4),
                )
                .padding(8),
            );
        }
        if let Some(total) = search.exhausted_total() {
            sessions = sessions.push(
                container(
                    txt(d, format!("all {total} shown"), d.px("base-font-size"))
                        .color(d.color("muted")),
                )
                .padding([4, 0])
                .width(Fill)
                .align_x(iced::Center),
            );
        }
    }
    let footer = sidebar_footer(app);
    let mut list = column![].height(Fill);
    if app.ui.sidebar_style == super::appearance::SidebarStyle::Dropdown {
        let mut options = vec![
            super::spawn::Choice {
                id: "all".into(),
                label: "All buckets".into(),
            },
            super::spawn::Choice {
                id: "needs".into(),
                label: "Needs you".into(),
            },
        ];
        let mut sorted: Vec<_> = app.buckets.values().collect();
        sorted.sort_by_key(|bucket| (bucket.position, bucket.id));
        options.extend(sorted.into_iter().map(|bucket| super::spawn::Choice {
            id: bucket.id.to_string(),
            label: bucket.name.clone(),
        }));
        let selected = options
            .iter()
            .find(|choice| {
                if app.ui.needs_scope {
                    choice.id == "needs"
                } else if all {
                    choice.id == "all"
                } else {
                    choice.id == app.bucket.unwrap_or_default().to_string()
                }
            })
            .cloned();
        let picker =
            super::select::pick_list(options, selected, |choice| match choice.id.as_str() {
                "all" => Message::Ui(Action::All),
                "needs" => Message::Ui(Action::PickSearchChoice(
                    super::session_search::Choice::NeedsYou,
                )),
                id => Message::Bucket(id.parse().unwrap_or_default()),
            })
            .font(d.font())
            .text_size(12)
            .padding([5, 8])
            .width(Fill)
            .style(design::select)
            .menu_style(design::menu);
        list = list.push(
            container(
                row![
                    toggle_sidebar(),
                    picker,
                    icon(d, Icon::Search, Action::ToggleSearch)
                ]
                .spacing(4)
                .align_y(iced::Center),
            )
            .padding([8, 8]),
        );
    }
    if searching && app.ui.show_all_search_results {
        let query = app.ui.search.trim();
        let search = &app.ui.session_search;
        let summary =
            if search.pending.is_some() || (search.total.is_none() && search.error.is_none()) {
                "searching…".to_owned()
            } else {
                search
                    .total
                    .map(|total| super::session_search::result_summary(query, total))
                    .unwrap_or_else(|| "search unavailable".into())
            };
        list = list.push(
            container(
                row![
                    txt(d, summary, 11.0).color(d.color("muted")).width(Fill),
                    plain(d, "clear", Action::ClearSessionSearch),
                ]
                .spacing(4)
                .align_y(iced::Center),
            )
            .padding([4, 10]),
        );
    }
    let results = super::scroll_fade::fade(
        &app.ui.scroll_fade,
        "sidebar-sessions",
        scrollable(sessions.padding(iced::Padding {
            right: LIST_GUTTER_BEYOND_HANDLE,
            ..Default::default()
        })),
    )
    .height(Fill);
    list = list.push(results);
    if let Some(workers) = sidebar_workers(app) {
        list = list.push(rule(d)).push(workers);
    }
    list = list.push(rule(d)).push(container(footer).padding([8, 12]));
    let content: Element<'static, Message> =
        if app.ui.sidebar_style == super::appearance::SidebarStyle::Dropdown {
            list.into()
        } else {
            row![rail, container(list).width(Fill)].into()
        };
    container(content)
        .width(super::sidebar_width::panel_width(app.ui.sidebar_width))
        .height(Fill)
        .style(move |_| d.surface("chrome-bg"))
        .into()
}
fn offline_workers_visible(explicit: Option<bool>, online_count: usize) -> bool {
    explicit.unwrap_or(online_count == 0)
}

fn sidebar_workers(app: &App) -> Option<Element<'static, Message>> {
    let mut workers: Vec<_> = app
        .data
        .workers
        .values()
        .filter(|worker| worker.id != 0)
        .collect();
    if workers.is_empty() {
        return None;
    }
    workers.sort_by_cached_key(|worker| (worker.name.to_lowercase(), worker.id));
    let (online, offline): (Vec<_>, Vec<_>) = workers.into_iter().partition(|worker| worker.online);
    let d = app.ui.design;
    let show_offline = offline_workers_visible(app.ui.offline_workers_open, online.len());
    let mut chips = row(online
        .into_iter()
        .map(|worker| sidebar_worker_chip(d, worker)))
    .spacing(6);
    if !offline.is_empty() {
        chips = chips.push(
            button(
                row![
                    txt(d, if show_offline { "▾" } else { "▸" }, 10.0),
                    txt(d, format!("{} offline", offline.len()), 10.0),
                ]
                .spacing(4),
            )
            .style(design::quiet)
            .padding([1, 6])
            .on_press(Message::Ui(Action::OfflineWorkers(!show_offline))),
        );
    }
    if show_offline {
        chips = chips.extend(
            offline
                .into_iter()
                .map(|worker| sidebar_worker_chip(d, worker)),
        );
    }
    Some(container(chips.wrap()).padding([8, 12]).into())
}

fn sidebar_worker_chip(
    d: Design,
    worker: &pm_protocol::domain::Worker,
) -> Element<'static, Message> {
    let mut chip = row![
        dot(d.color(if worker.online { "green" } else { "muted" }), 6.0),
        container(
            txt(d, worker.name.clone(), 10.0)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(d.color("muted"))
        )
        .max_width(if worker.online { 110 } else { 72 })
        .clip(true),
    ]
    .spacing(5)
    .align_y(iced::Center);
    if !worker.online {
        chip = chip.push(txt(d, d.label("offline"), 9.0).color(d.color("muted")));
    }
    container(chip)
        .padding([1, 6])
        .style(move |_| container::Style {
            border: Border {
                color: d.color("line"),
                width: 1.0,
                radius: d.px("radius-chip").into(),
            },
            ..Default::default()
        })
        .into()
}

fn bucket_attention(app: &App, bucket: u64) -> (usize, usize) {
    app.rows
        .iter()
        .filter(|row| {
            app.ui.session_status.awaits_user.contains(&row.id)
                && session_bucket(app, row.id) == Some(bucket)
        })
        .fold((0, 0), |(total, unseen), row| {
            (
                total + 1,
                unseen + usize::from(app.sessions[&row.id].needs_input_unseen),
            )
        })
}

const STALE_TOGGLE_SIZE: f32 = 11.0;
const STALE_TOGGLE_GAP: f32 = 6.0;
const STALE_TOGGLE_PADDING: iced::Padding = iced::Padding {
    top: 8.0,
    right: 12.0,
    bottom: 6.0,
    left: 12.0,
};
const STALE_COUNT_SIZE: f32 = 10.0;
const STALE_COUNT_PADDING_X: f32 = 6.0;
const PILL_RADIUS: f32 = 999.0;

/// `.sb-stale-toggle`: the row that folds a bucket's stale sessions under "older".
fn stale_toggle(d: Design, open: bool, count: usize) -> Element<'static, Message> {
    let caret = txt(d, if open { "▾" } else { "▸" }, STALE_TOGGLE_SIZE)
        .width(STALE_TOGGLE_SIZE * CARET_EM)
        .color(d.color("muted"));
    let count = container(txt(d, count.to_string(), STALE_COUNT_SIZE))
        .padding([0.0, STALE_COUNT_PADDING_X])
        .style(move |_| container::Style {
            background: Some(d.color("panel-2").into()),
            border: Border {
                radius: PILL_RADIUS.into(),
                ..Default::default()
            },
            ..Default::default()
        });
    button(
        row![
            caret,
            txt(d, d.sentence("older"), STALE_TOGGLE_SIZE),
            space::horizontal(),
            count,
        ]
        .spacing(STALE_TOGGLE_GAP)
        .align_y(iced::Center),
    )
    .padding(STALE_TOGGLE_PADDING)
    .width(Fill)
    .style(move |_, status| iced::widget::button::Style {
        background: None,
        text_color: d.color(if status == iced::widget::button::Status::Hovered {
            "bright"
        } else {
            "muted"
        }),
        ..Default::default()
    })
    .on_press(Message::Ui(Action::ToggleOlder))
    .into()
}

fn descendant_attention(d: Design, total: usize, unseen: usize) -> Element<'static, Message> {
    let noun = if total == 1 { "session" } else { "sessions" };
    let hint = if unseen > 0 {
        format!("{total} descendant {noun} need input, {unseen} unseen")
    } else {
        format!("{total} viewed descendant {noun} still need input")
    };
    let filled = unseen > 0;
    let amber = d.color("amber");
    let _ = hint;
    container(txt(d, total.to_string(), 10.0).color(if filled {
        d.color("accent-ink")
    } else {
        amber
    }))
    .padding([0, 4])
    .height(16)
    .align_y(iced::Center)
    .style(move |_| container::Style {
        background: filled.then(|| amber.into()),
        border: Border {
            color: amber,
            width: 1.0,
            radius: 999.0.into(),
        },
        ..Default::default()
    })
    .into()
}

pub(super) fn session_bucket(app: &App, session: u64) -> Option<u64> {
    let project = app.projects.get(&app.sessions.get(&session)?.project_id)?;
    app.buckets
        .contains_key(&project.bucket_id)
        .then_some(project.bucket_id)
}

/// The width of a session row's text column: the panel less the rail, the
/// list's border and scrollbar gutter, the menu button, the state gutter and
/// the content's right padding.
fn row_content_width(sidebar_width: f32, row_inset: f32) -> f32 {
    const ROW_CHROME: f32 = 1.0 + 8.0 + 22.0 + 34.0 + 12.0;
    (sidebar_width - RAIL_WIDTH - ROW_CHROME - 2.0 * row_inset).max(0.0)
}

/// `.sb-check`: a browser-default 13px checkbox with its default margins and
/// a 6px gap before the label.
fn footer_check(
    d: Design,
    checked: bool,
    label: &'static str,
    message: Message,
) -> Element<'static, Message> {
    const CHECK_SIZE: f32 = 13.0;
    row![
        container(
            super::controls::checkbox(checked)
                .size(CHECK_SIZE)
                .on_toggle(move |_| message.clone())
        )
        .padding(iced::Padding {
            top: 3.0,
            bottom: 3.0,
            left: 4.0,
            right: 3.0,
        }),
        txt(d, d.sentence(label), 11.0).color(d.color("muted")),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}

/// The sidebar footer: the ended-session toggle, then the notification state.
fn sidebar_footer(app: &App) -> Element<'static, Message> {
    let d = app.ui.design;
    let mut footer = row![footer_check(
        d,
        app.show_ended,
        "show ended",
        Message::ToggleEnded
    )]
    .spacing(14)
    .align_y(iced::Center);
    #[cfg(target_arch = "wasm32")]
    let granted = super::web_notifications::permission() == "granted";
    #[cfg(not(target_arch = "wasm32"))]
    let granted = true;
    if granted {
        let mut on = row![txt(d, d.sentence("notifications on"), 11.0).color(d.color("green"))]
            .spacing(12)
            .align_y(iced::Center);
        #[cfg(any(target_arch = "wasm32", target_os = "macos", target_os = "linux"))]
        {
            on = on.push(footer_check(
                d,
                super::alert_sound::sound_enabled(),
                "sound",
                Message::Ui(Action::ToggleAlertSound),
            ));
        }
        footer = footer.push(on);
    } else {
        #[cfg(target_arch = "wasm32")]
        {
            let blocked = super::web_notifications::permission() == "denied";
            const NOTIFY_LINK_MIN_HEIGHT: f32 = 24.0;
            footer = footer.push(
                button(
                    container(
                        txt(
                            d,
                            if blocked {
                                "notifications blocked"
                            } else {
                                "enable notifications"
                            },
                            11.0,
                        )
                        .color(d.color("blue")),
                    )
                    .height(Fill)
                    .align_y(iced::Center),
                )
                .padding(0)
                .height(NOTIFY_LINK_MIN_HEIGHT)
                .style(|_, status| design::link_button(status))
                .on_press(Message::Ui(Action::EnableSystemNotifications)),
            );
        }
    }
    footer.wrap().vertical_spacing(8).into()
}

fn session_menu_key(session: u64) -> String {
    format!("session-menu-{session}")
}

/// The row's ⋮ menu: Info, then the session's role and API grants.
fn session_menu(app: &App, id: u64) -> (Element<'_, Message>, f32) {
    use super::popover;
    let d = app.ui.design;
    let mut list = column![popover::item(
        d,
        "Info".into(),
        Some(Message::Ui(Action::Overlay(Overlay::SessionInfo(id)))),
        false
    )]
    .spacing(1);
    let mut rows = 1;
    if let Some(session) = app.sessions.get(&id) {
        let mut group = column![popover::group_label(d, "role")].spacing(1);
        for (role, name) in [
            (SessionRole::Worker, "Worker"),
            (SessionRole::Supervisor, "Supervisor"),
        ] {
            let message = if session.role == role {
                Action::CloseOverlay
            } else {
                Action::SessionRole(id, role)
            };
            group = group.push(popover::radio(
                d,
                name.into(),
                session.role == role,
                Message::Ui(message),
            ));
            rows += 1;
        }
        if session.role == SessionRole::Worker {
            group = group.push(popover::radio(
                d,
                d.sentence("advanced: Items API"),
                session.items_api,
                Message::Ui(Action::SessionItemsApi(id, !session.items_api)),
            ));
            rows += 1;
        }
        group = group.push(popover::hint(
            d,
            "a live agent may need an MCP reconnect or resume to notice newly granted tools",
        ));
        list = list
            .push(popover::separator(d))
            .push(container(group).padding([2, 0]));
    }
    const SEPARATOR_AND_GROUP_CHROME: f32 = 9.0 + 1.0 + 4.0 + 19.0 + 1.0 + 51.0 + 1.0 + 2.0;
    let height = rows as f32 * (popover::ITEM_HEIGHT + 1.0) + SEPARATOR_AND_GROUP_CHROME + 10.0;
    (popover::frame(d, popover::MENU_MIN_WIDTH, list), height)
}

fn session_menu_position(app: &App, id: u64, height: f32) -> iced::Point {
    menu_below_end(app, &session_menu_key(id), height)
}

fn bucket_menu_key(bucket: u64) -> String {
    format!("bucket-menu-{bucket}")
}

/// A bucket's ⋯ menu: settings, new session or project, permissions, delete.
fn bucket_menu(app: &App, id: u64) -> (Element<'_, Message>, f32) {
    use super::popover;
    use pm_protocol::domain::PermissionMode;
    let d = app.ui.design;
    let current = app
        .buckets
        .get(&id)
        .map_or(PermissionMode::Default, |bucket| bucket.permission_mode);
    let mut modes = column![popover::group_label(d, "permission mode")].spacing(1);
    for (mode, label) in [
        (PermissionMode::Default, "default"),
        (PermissionMode::Auto, "auto"),
        (PermissionMode::Bypass, "bypass"),
    ] {
        modes = modes.push(popover::radio_item(
            d,
            d.sentence(label),
            current == mode,
            Message::Ui(Action::Command(Box::new(
                ClientMsg::SetBucketPermissionMode {
                    bucket_id: id,
                    mode,
                },
            ))),
            mode == PermissionMode::Bypass,
        ));
    }
    let list = column![
        popover::item(
            d,
            "Settings".into(),
            Some(Message::Ui(Action::Settings("projects".into()))),
            false
        ),
        popover::item(
            d,
            d.sentence("new session…"),
            Some(Message::Ui(Action::SpawnDialog(id))),
            false
        ),
        popover::item(
            d,
            d.sentence("new project…"),
            Some(Message::Ui(Action::Settings("projects".into()))),
            false
        ),
        popover::separator(d),
        container(modes).padding([2, 0]),
        popover::separator(d),
        popover::item(
            d,
            d.sentence("delete bucket"),
            Some(Message::Ui(Action::Command(Box::new(
                ClientMsg::DeleteBucket { id }
            )))),
            true
        ),
    ]
    .spacing(1);
    const GROUP_CHROME: f32 = 2.0 + 19.0 + 1.0 + 2.0;
    const SEPARATOR_HEIGHT: f32 = 9.0;
    let height =
        7.0 * (popover::ITEM_HEIGHT + 1.0) + 2.0 * (SEPARATOR_HEIGHT + 1.0) + GROUP_CHROME + 10.0;
    (popover::frame(d, popover::MENU_MIN_WIDTH, list), height)
}

/// `.popover-menu-right`: below the trigger, right edges aligned.
fn menu_below_end(app: &App, key: &str, height: f32) -> iced::Point {
    const MENU_GAP: f32 = 4.0;
    let trigger = super::probe::bounds(key).unwrap_or(iced::Rectangle::new(
        iced::Point::new(app.ui.sidebar_width - 30.0, TOPBAR_HEIGHT),
        iced::Size::new(22.0, 22.0),
    ));
    super::anchored::place(
        trigger,
        iced::Size::new(super::popover::MENU_MIN_WIDTH, height),
        super::anchored::Placement::BelowEnd,
        MENU_GAP,
        0.0,
        iced::Size::new(app.ui.viewport.width, app.ui.viewport.height),
    )
}

/// `.sb-session-row .sb-menu-btn` sits 6px below the row's top.
const SESSION_MENU_TOP: f32 = 6.0;

/// `.sb-session-row.is-idle-fresh`: a session that finished since it was
/// last viewed titles in green, matching the green dot on its rail bucket.
const IDLE_FRESH_GREEN_PCT: f32 = 0.65;

fn session_title_color(d: Design, state: SessionState, idle_unseen: bool) -> Color {
    if state == SessionState::Idle && idle_unseen {
        super::buckets::mix(d.color("green"), d.color("bright"), IDLE_FRESH_GREEN_PCT)
    } else {
        d.color("bright")
    }
}

fn sidebar_row(app: &App, item: &crate::SessionRow, detail: bool) -> Element<'static, Message> {
    let d = app.ui.design;
    let session = &app.sessions[&item.id];
    let selected = app.session == Some(item.id)
        || (app.ui.search_open
            && app.ui.control_focus
            && app.search_choice(app.ui.search_index)
                == Some(super::session_search::Choice::Session(item.id)));
    let state = app
        .ui
        .session_status
        .display
        .get(&session.id)
        .copied()
        .unwrap_or(session.state);
    let mut body = column![txt(d, item.title.clone(), 14.0)
        .color(session_title_color(d, state, session.idle_unseen))
        .line_height(iced::widget::text::LineHeight::Relative(1.38))]
    .spacing(5);
    if !item.headline.is_empty() && item.headline != item.title {
        body = body.push(
            txt(
                d,
                super::ellipsis::fit(
                    &item.headline,
                    12.0,
                    d.font(),
                    row_content_width(app.ui.sidebar_width, d.px("row-inset")),
                ),
                12.0,
            )
            .color(d.color("slate"))
            .wrapping(iced::widget::text::Wrapping::None),
        );
    }
    let content_width = row_content_width(app.ui.sidebar_width, d.px("row-inset"));
    if detail && !session.state_detail.is_empty() {
        let detail = super::format::report_text(&session.state_detail);
        body = body.push(
            txt(
                d,
                super::ellipsis::fit(&detail, 11.5, d.font(), content_width),
                11.5,
            )
            .color(d.color("muted"))
            .wrapping(iced::widget::text::Wrapping::None),
        );
    }
    if let Some(context) = app.data.contexts.get(&session.id) {
        let mut fields = context
            .glance
            .iter()
            .filter(|field| super::context::visible(field))
            .peekable();
        if fields.peek().is_some() {
            body = body.push(
                row(fields.map(|field| super::context::chip(d, session.id, field)))
                    .spacing(4)
                    .width(Fill)
                    .wrap(),
            );
        }
    }
    let mut meta = row![role_badge(d, session.role)]
        .spacing(8)
        .align_y(iced::Center);
    if let Some(badge) = session_branch(d, session.git.as_ref(), app.ui.sidebar_width) {
        meta = meta.push(badge);
    }
    let activity = super::format::activity(session, app.ui.now);
    let elapsed_color = d.color(if activity == "now" { "green" } else { "slate" });
    let mut elapsed = txt(d, activity.clone(), 10.0).color(elapsed_color);
    if activity == "unknown" {
        elapsed = elapsed.font(iced::Font {
            style: iced::font::Style::Italic,
            ..d.font()
        });
    }
    meta = meta.push(space::horizontal()).push(elapsed);
    body = body.push(meta);
    let content = row![
        container(dot(state_color(d, state), 9.0))
            .width(34)
            .padding(iced::Padding {
                top: 17.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0
            })
            .align_x(iced::Center),
        container(body)
            .padding(iced::Padding {
                top: 10.0,
                right: 12.0,
                bottom: 6.0,
                left: 0.0
            })
            .width(Fill)
    ];
    let row = container(row![
        mouse_area(
            button(content)
                .padding(0)
                .width(Fill)
                .on_press(Message::Session(item.id))
                .style(move |_, status| iced::widget::button::Style {
                    background: if selected {
                        Some(d.color("row-selected-bg").into())
                    } else if status == iced::widget::button::Status::Hovered {
                        Some(d.color("hover-tint").into())
                    } else {
                        None
                    },
                    text_color: d.color("text"),
                    border: Border {
                        radius: d.px("radius-row").into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
        )
        .on_right_press(Message::Ui(Action::Overlay(Overlay::SessionMenu(item.id)))),
        container(super::probe::probe(
            session_menu_key(item.id),
            bucket_glyph_button(d, "⋮", Action::Overlay(Overlay::SessionMenu(item.id)),),
        ))
        .padding(iced::Padding {
            top: SESSION_MENU_TOP,
            ..Default::default()
        }),
    ])
    .padding([0.0, d.px("row-inset")]);
    let bar = d.px("row-bar-width");
    let row: Element<'static, Message> = if selected && bar > 0.0 {
        iced::widget::stack![
            row,
            container(space::horizontal())
                .width(bar)
                .height(Fill)
                .style(move |_| container::Style {
                    background: Some(d.color("blue").into()),
                    ..Default::default()
                })
        ]
        .into()
    } else {
        row.into()
    };
    container(row)
        .id(super::session_search::result_id(item.id))
        .into()
}

/// `.sb-supervisor`: the inset the rollup line and nested rows align to.
const SUPERVISOR_INSET: f32 = 34.0;
const ROLLUP_GAP: f32 = 9.0;
const ROLLUP_PADDING: iced::Padding = iced::Padding {
    top: 0.0,
    right: 10.0,
    bottom: 8.0,
    left: SUPERVISOR_INSET,
};
const ROLLUP_METER_HEIGHT: f32 = 3.0;
const ROLLUP_TEXT_SIZE: f32 = 10.5;
const ROLLUP_TOGGLE_SIZE: f32 = 18.0;
/// The supervisor width from which the rollup names every state rather than
/// the most demanding one.
const ROLLUP_FULL_WIDTH: f32 = 372.0;
const CHILD_GUTTER: f32 = 40.0;
const CHILD_RAIL_X: f32 = 16.0;
const CHILD_TICK_Y: f32 = 14.0;
const CHILD_TICK_WIDTH: f32 = 13.0;
const CHILD_DOT: f32 = 5.0;
const CHILD_DOT_X: f32 = 30.0;
const CHILD_DOT_Y: f32 = 12.0;
const CHILD_RAIL_ALPHA: f32 = 0.3;
const CHILD_PADDING: iced::Padding = iced::Padding {
    top: 6.0,
    right: 10.0,
    bottom: 6.0,
    left: 0.0,
};
const CHILD_TITLE_SIZE: f32 = 12.0;
const CHILD_STATUS_SIZE: f32 = 11.0;
const CHILD_META_WIDTH: f32 = 110.0;
const CHILD_META_GAP: f32 = 6.0;
const CHILD_ELAPSED_SIZE: f32 = 10.0;
const BRANCH_ICON: f32 = 11.0;
const BRANCH_GAP: f32 = 4.0;
const BRANCH_TEXT_SIZE: f32 = 11.0;
const CHILD_TITLE_GAP: f32 = 14.0;
const CHILD_SELECTED_LINES: usize = 2;
const CHILD_LINE_GAP: f32 = 3.0;

fn rollup_color(d: Design, state: SessionState) -> Color {
    match state {
        SessionState::NeedsInput => d.color("amber"),
        SessionState::Idle => d.color("green"),
        SessionState::Failed => d.color("red"),
        SessionState::Exited => d.color("muted"),
        _ => d.color("blue"),
    }
}

fn rollup_tally(
    d: Design,
    state: SessionState,
    count: usize,
    label: &str,
) -> Element<'static, Message> {
    let bold = d.weight(iced::font::Weight::Bold);
    row![
        txt(d, count.to_string(), ROLLUP_TEXT_SIZE)
            .font(bold)
            .color(rollup_color(d, state)),
        txt(d, format!(" {label}"), ROLLUP_TEXT_SIZE).color(d.color("muted")),
    ]
    .into()
}

fn rollup_sep(d: Design) -> Element<'static, Message> {
    container(txt(d, "·", ROLLUP_TEXT_SIZE).color(d.color("line")))
        .padding([0, 3])
        .into()
}

/// `.sb-rollup`: a meter of the workers' states, a tally and the collapse toggle.
fn supervisor_rollup(
    app: &App,
    supervisor: u64,
    workers: &[&pm_protocol::domain::Session],
    collapsed: bool,
) -> Element<'static, Message> {
    use super::supervisor_tree::{counts, lead, rollup_label, ROLLUP_STATES};
    let d = app.ui.design;
    let tally = counts(workers.iter().copied());
    let total = workers.len();
    let plural = if total == 1 { "worker" } else { "workers" };
    let present: Vec<(SessionState, usize)> = ROLLUP_STATES
        .into_iter()
        .zip(tally)
        .filter(|(_, count)| *count > 0)
        .collect();
    let meter = row(present.iter().map(|&(state, count)| {
        let color = rollup_color(d, state);
        container(space::horizontal())
            .width(iced::Length::FillPortion(
                count.min(u16::MAX as usize) as u16
            ))
            .height(ROLLUP_METER_HEIGHT)
            .style(move |_| container::Style {
                background: Some(color.into()),
                ..Default::default()
            })
            .into()
    }))
    .spacing(1);
    let meter = container(meter)
        .width(Fill)
        .height(ROLLUP_METER_HEIGHT)
        .style(move |_| d.surface("line"));
    let list_width = super::sidebar_width::panel_width(app.ui.sidebar_width) - RAIL_WIDTH;
    let mut summary = row![].align_y(iced::Center);
    if list_width >= ROLLUP_FULL_WIDTH {
        for (index, &(state, count)) in present.iter().enumerate() {
            if index > 0 {
                summary = summary.push(rollup_sep(d));
            }
            summary = summary.push(rollup_tally(d, state, count, rollup_label(state)));
        }
    } else if let Some(state) = lead(&tally) {
        let slot = ROLLUP_STATES.iter().position(|s| *s == state).unwrap_or(0);
        let ended = app
            .sessions
            .get(&supervisor)
            .is_some_and(|s| super::session_status::ended(s.state));
        let label = if state == SessionState::NeedsInput && ended {
            "need you"
        } else {
            rollup_label(state)
        };
        summary = summary
            .push(rollup_tally(d, state, tally[slot], label))
            .push(rollup_sep(d))
            .push(txt(d, format!("{total} {plural}"), ROLLUP_TEXT_SIZE).color(d.color("muted")));
    } else {
        summary = summary.push(
            txt(d, format!("{total} {plural}, all quiet"), ROLLUP_TEXT_SIZE)
                .color(d.color("muted")),
        );
    }
    let toggle = button(
        container(
            txt(d, if collapsed { "▸" } else { "▾" }, ROLLUP_TEXT_SIZE).color(d.color("muted")),
        )
        .center(Fill),
    )
    .width(ROLLUP_TOGGLE_SIZE)
    .height(ROLLUP_TOGGLE_SIZE)
    .padding(0)
    .style(design::quiet)
    .on_press(Message::Ui(Action::ToggleSupervisor(supervisor)));
    container(
        row![container(meter).width(Fill), summary, toggle]
            .spacing(ROLLUP_GAP)
            .align_y(iced::Center),
    )
    .padding(ROLLUP_PADDING)
    .into()
}

/// `.sb-supervisor`: a Supervisor's row with the workers it spawned nested under it.
fn supervisor_group(
    app: &App,
    supervisor: &crate::SessionRow,
    workers: Vec<&crate::SessionRow>,
    divided: bool,
) -> Element<'static, Message> {
    let d = app.ui.design;
    let mut group = column![];
    if divided {
        group = group.push(
            container(space::horizontal())
                .width(Fill)
                .height(1)
                .style(move |_| d.surface("line-soft")),
        );
    }
    group = group.push(sidebar_row(app, supervisor, false));
    if workers.is_empty() {
        return group.into();
    }
    let sessions: Vec<_> = workers.iter().map(|row| &app.sessions[&row.id]).collect();
    let collapsed = app.ui.collapsed_supervisors.contains(&supervisor.id);
    group = group.push(supervisor_rollup(app, supervisor.id, &sessions, collapsed));
    if !collapsed {
        let last = workers.len() - 1;
        group = group.extend(
            workers
                .iter()
                .enumerate()
                .map(|(index, row)| sidebar_child_row(app, row, index == last)),
        );
    }
    group.into()
}

/// `.sb-child .sb-session-title`: color is kept for the states that want
/// something from the user, so quiet work stays neutral.
fn child_title_color(
    d: Design,
    session: &pm_protocol::domain::Session,
    state: SessionState,
) -> Color {
    use super::buckets::mix;
    match state {
        SessionState::Idle if session.idle_unseen => mix(d.color("green"), d.color("bright"), 0.72),
        SessionState::Idle => mix(d.color("green"), d.color("muted"), 0.5),
        SessionState::Exited => d.color("muted"),
        SessionState::Failed => mix(d.color("red"), d.color("bright"), 0.65),
        SessionState::NeedsInput if session.needs_input_unseen => {
            mix(d.color("amber"), d.color("bright"), 0.72)
        }
        SessionState::NeedsInput => mix(d.color("amber"), d.color("muted"), 0.5),
        _ => d.color("text"),
    }
}

/// `.sb-child`: a nested worker, one line of title and age until it is selected.
fn sidebar_child_row(app: &App, item: &crate::SessionRow, last: bool) -> Element<'static, Message> {
    let d = app.ui.design;
    let session = &app.sessions[&item.id];
    let selected = app.session == Some(item.id);
    let state = app
        .ui
        .session_status
        .display
        .get(&session.id)
        .copied()
        .unwrap_or(session.state);
    let width = row_content_width(app.ui.sidebar_width, d.px("row-inset")) + SUPERVISOR_INSET
        - CHILD_GUTTER
        + d.px("row-inset")
        - CHILD_PADDING.right;
    let title_font = if selected {
        d.weight(iced::font::Weight::Bold)
    } else {
        d.font()
    };
    let activity = super::format::activity(session, app.ui.now);
    let elapsed_width = super::ellipsis::width(&activity, CHILD_ELAPSED_SIZE, d.font());
    let branch_cap = (CHILD_META_WIDTH - elapsed_width - CHILD_META_GAP).max(0.0);
    let branch = session
        .git
        .as_ref()
        .and_then(branch_hint)
        .map(|(_, linked)| {
            let name = &session
                .git
                .as_ref()
                .map(|git| git.branch.as_str())
                .unwrap_or("");
            let icons = if linked { 2.0 } else { 1.0 } * (BRANCH_ICON + BRANCH_GAP);
            (super::ellipsis::width(name, BRANCH_TEXT_SIZE, d.font()) + icons).min(branch_cap)
        });
    let meta_width = elapsed_width + branch.map_or(0.0, |width| width + CHILD_META_GAP);
    let title_width = (width - meta_width - CHILD_TITLE_GAP).max(0.0);
    let elapsed_color = d.color(if activity == "now" { "green" } else { "slate" });
    let mut meta = row![].spacing(CHILD_META_GAP).align_y(iced::Center);
    if let (Some(badge), Some(width)) = (
        session_branch(d, session.git.as_ref(), app.ui.sidebar_width),
        branch,
    ) {
        meta = meta.push(container(badge).width(width).clip(true));
    }
    meta = meta.push(txt(d, activity, CHILD_ELAPSED_SIZE).color(elapsed_color));
    let title_color = child_title_color(d, session, state);
    let status = (!item.headline.is_empty() && item.headline != item.title).then(|| {
        let room = if selected {
            (width - meta_width - CHILD_TITLE_GAP).max(0.0)
        } else {
            width
        };
        txt(
            d,
            super::ellipsis::fit(&item.headline, CHILD_STATUS_SIZE, d.font(), room),
            CHILD_STATUS_SIZE,
        )
        .color(d.color("slate"))
        .wrapping(iced::widget::text::Wrapping::None)
    });
    let mut body = column![].spacing(CHILD_LINE_GAP);
    if selected {
        let kept = super::ellipsis::clamp(
            &[(item.title.as_str(), title_font)],
            CHILD_TITLE_SIZE,
            width,
            CHILD_SELECTED_LINES,
        );
        body = body.push(
            txt(d, kept.concat(), CHILD_TITLE_SIZE)
                .font(title_font)
                .color(title_color)
                .width(width),
        );
        let mut second = row![].spacing(CHILD_TITLE_GAP).align_y(iced::Center);
        if let Some(status) = status {
            second = second.push(status);
        }
        body = body.push(second.push(space::horizontal()).push(meta));
    } else {
        body = body.push(
            row![
                txt(
                    d,
                    super::ellipsis::fit(&item.title, CHILD_TITLE_SIZE, title_font, title_width),
                    CHILD_TITLE_SIZE,
                )
                .font(title_font)
                .color(title_color)
                .wrapping(iced::widget::text::Wrapping::None)
                .width(title_width),
                meta
            ]
            .spacing(CHILD_TITLE_GAP)
            .align_y(iced::alignment::Vertical::Top),
        );
        if let Some(status) = status {
            body = body.push(status);
        }
    }
    if selected {
        if let Some(context) = app.data.contexts.get(&session.id) {
            let mut fields = context
                .glance
                .iter()
                .filter(|field| super::context::visible(field))
                .peekable();
            if fields.peek().is_some() {
                body = body.push(
                    row(fields.map(|field| super::context::chip(d, session.id, field)))
                        .spacing(4)
                        .width(Fill)
                        .wrap(),
                );
            }
        }
    }
    let rail_color = Color {
        a: CHILD_RAIL_ALPHA,
        ..d.color("slate")
    };
    let line = move |width: f32, height: iced::Length| {
        container(space::horizontal())
            .width(width)
            .height(height)
            .style(move |_| container::Style {
                background: Some(rail_color.into()),
                ..Default::default()
            })
    };
    let rail_height = if last {
        iced::Length::Fixed(CHILD_TICK_Y + 1.0)
    } else {
        Fill
    };
    let gutter = stack![
        container(line(1.0, rail_height)).padding(iced::Padding {
            left: CHILD_RAIL_X,
            ..Default::default()
        }),
        container(line(CHILD_TICK_WIDTH, iced::Length::Fixed(1.0))).padding(iced::Padding {
            top: CHILD_TICK_Y,
            left: CHILD_RAIL_X + 1.0,
            ..Default::default()
        }),
        container(dot(state_color(d, state), CHILD_DOT)).padding(iced::Padding {
            top: CHILD_DOT_Y,
            left: CHILD_DOT_X,
            ..Default::default()
        }),
    ]
    .width(CHILD_GUTTER)
    .height(Fill);
    let content = stack![
        row![
            space().width(CHILD_GUTTER),
            container(body).padding(CHILD_PADDING).width(Fill)
        ],
        gutter
    ];
    let row = container(row![
        mouse_area(
            button(content)
                .padding(0)
                .width(Fill)
                .on_press(Message::Session(item.id))
                .style(move |_, status| iced::widget::button::Style {
                    background: if selected {
                        Some(d.color("row-selected-bg").into())
                    } else if status == iced::widget::button::Status::Hovered {
                        Some(d.color("hover-tint").into())
                    } else {
                        None
                    },
                    text_color: d.color("text"),
                    border: Border {
                        radius: d.px("radius-row").into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
        )
        .on_right_press(Message::Ui(Action::Overlay(Overlay::SessionMenu(item.id)))),
        container(super::probe::probe(
            session_menu_key(item.id),
            bucket_glyph_button(d, "⋮", Action::Overlay(Overlay::SessionMenu(item.id))),
        ))
        .padding(iced::Padding {
            top: SESSION_MENU_TOP,
            ..Default::default()
        }),
    ])
    .padding([0.0, d.px("row-inset")]);
    container(row)
        .id(super::session_search::result_id(item.id))
        .into()
}

pub(super) fn browser_viewport<'a>(app: &'a App, session: u64, id: &str) -> Element<'a, Message> {
    let d = app.ui.design;
    let Some(url) = app.browser_stream_url(session, id) else {
        return txt(d, "Browser unavailable", 12.0).into();
    };
    let viewport = app.browser_panes.get(&url).map(|(_, viewport)| viewport);
    let status = viewport.map(|viewport| &viewport.status);
    let state = match status.map(|status| status.state.as_str()) {
        Some("live") => "Live · read-only",
        Some("empty") => "No open tab",
        Some("disconnected") => "Disconnected",
        Some("reconnecting") => "Reconnecting…",
        _ => "Connecting…",
    };
    let location = status
        .and_then(|status| status.url.as_deref())
        .unwrap_or("Managed browser");
    let action = status
        .and_then(|status| status.action.as_deref())
        .unwrap_or("Waiting for the agent");
    let dimensions = status
        .and_then(|status| Some(format!("{} × {}", status.width?, status.height?)))
        .unwrap_or_default();
    let screen: Element<_> =
        if let Some(frame) = viewport.and_then(|viewport| viewport.frame.clone()) {
            iced::widget::image(frame)
                .width(Fill)
                .height(Fill)
                .content_fit(iced::ContentFit::Contain)
                .into()
        } else {
            space::vertical().height(Fill).into()
        };
    let mut top = row![
        txt(d, location, 12.0),
        space::horizontal(),
        txt(d, state, 11.0)
    ]
    .spacing(8)
    .align_y(iced::Center);
    if state == "Disconnected" {
        top = top.push(button(txt(d, "Reconnect", 11.0)).on_press(Message::RetryBrowserPane(url)));
    }
    column![
        container(top).padding([4, 8]),
        container(screen)
            .width(Fill)
            .height(Fill)
            .style(move |_| d.surface("chrome-bg")),
        container(row![
            txt(d, action, 11.0),
            space::horizontal(),
            txt(d, dimensions, 11.0)
        ])
        .padding([4, 8]),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

fn ended_session<'a>(app: &App, session: &pm_protocol::domain::Session) -> Element<'a, Message> {
    let d = app.ui.design;
    let label = super::session_status::state_label(session.state);
    let outcome = match session.exit_code {
        Some(code) => format!("session {label} with exit code {code}"),
        None => format!("session {label}"),
    };
    let mut card = column![
        state_badge(d, session.state),
        overlay_line(d, outcome, "bright")
    ];
    if !session.state_detail.is_empty() {
        card = card.push(overlay_line(d, session.state_detail.clone(), "muted"));
    }
    if super::session_status::recovery_label(session).is_some() {
        let unavailable = app.resume_unavailable(session.id);
        card = card.push(btn(
            d,
            if session.resumable {
                "resume conversation"
            } else {
                "restart session"
            },
            unavailable
                .is_none()
                .then_some(Message::Ui(Action::ResumeSession(session.id))),
            true,
        ));
        if let Some(reason) = unavailable {
            card = card.push(overlay_line(d, reason, "muted"));
        }
    } else {
        card = card.push(overlay_line(
            d,
            "no saved transcript for this session, so its conversation cannot be resumed".into(),
            "muted",
        ));
    }
    term_overlay(d, card)
}

fn sessions(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let main: Element<_> = if app.missing_session() {
        let label = if app.active_session_lookup.is_some() {
            "loading session…"
        } else {
            "this session no longer exists"
        };
        term_overlay(d, column![overlay_line(d, label.into(), "bright")])
    } else if let Some(session) = app.ended_agent() {
        ended_session(app, session)
    } else if let Some((session, work)) = app
        .session
        .and_then(|id| app.workspaces.get(&id).map(|work| (id, work)))
    {
        stack![super::panes::view(app, work, session)].into()
    } else {
        container(
            txt(
                d,
                if app.active_session_lookup.is_some() {
                    "loading session…"
                } else if app.sessions.is_empty() {
                    "no sessions yet"
                } else {
                    "select a session"
                },
                13.0,
            )
            .color(d.color("muted")),
        )
        .center(Fill)
        .into()
    };
    let mut body = column![].width(Fill).height(Fill);
    if let Some(reason) = app
        .session
        .and_then(|id| app.sessions.get(&id))
        .and_then(|session| {
            super::session_status::worker_unavailable(&app.data.workers, session.worker_id)
        })
    {
        body = body.push(recovery_banner(d, reason));
    }
    if !app.ui.focus {
        body = body.push(tabs(app));
    }
    body = body.push(main);
    container(body)
        .width(Fill)
        .height(Fill)
        .style(design::background)
        .into()
}
/// `.worker-recovery-banner`: why the session's worker is unavailable, on a
/// warning wash with a warning rule beneath.
fn recovery_banner<'a>(d: Design, reason: String) -> Element<'a, Message> {
    const SIZE: f32 = 10.0;
    const LINE: f32 = 1.5;
    const GAP: f32 = 8.0;
    const PADDING: [f32; 2] = [6.0, 16.0];
    const WASH: f32 = 0.72;
    let ink = d.color("warn-text");
    let wash = design::over(d.color("warn-bg").scale_alpha(WASH), d.color("bg"));
    column![
        container(
            row![
                txt(d, reason, SIZE)
                    .font(d.weight(iced::font::Weight::Bold))
                    .line_height(iced::widget::text::LineHeight::Relative(LINE))
                    .color(ink),
                txt(
                    d,
                    "Recovery is automatic when it reconnects. Terminal input is paused.",
                    SIZE
                )
                .line_height(iced::widget::text::LineHeight::Relative(LINE))
                .color(ink),
            ]
            .spacing(GAP)
            .align_y(iced::Center),
        )
        .padding(PADDING)
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(wash.into()),
            ..Default::default()
        }),
        container(space::horizontal())
            .width(Fill)
            .height(1)
            .style(move |_| d.surface("warn-line")),
    ]
    .into()
}

/// `.btn.ap-hidden-chip`: a dashed chip in the tab strip that brings a hidden
/// pane back.
fn hidden_chip<'a>(d: Design, id: String, title: String) -> Element<'a, Message> {
    const CHIP_SIZE: f32 = 11.0;
    const CHIP_LINE: f32 = 1.5;
    let label = d.btn_label(&format!("↺ {title}"));
    let chip = button(
        text(label)
            .size(CHIP_SIZE)
            .font(d.btn_font())
            .line_height(iced::widget::text::LineHeight::Absolute(
                (CHIP_SIZE * CHIP_LINE).into(),
            ))
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding(design::inside_border([1, 7], 1.0))
    .style(design::btn_dashed)
    .on_press(Message::Ui(Action::RestorePane(id)));
    super::dashed::dashed(chip, d.color("btn-line"), 1.0)
        .hover(d.color("slate"))
        .into()
}

const TAB_ICON_STROKE: f32 = 1.5;
const DISABLED_OPACITY: f32 = 40.0;

fn tab_action(d: Design, kind: Icon, action: Option<Action>) -> Element<'static, Message> {
    let idle = if action.is_some() {
        d.color("muted")
    } else {
        design::mix(d.color("muted"), DISABLED_OPACITY)
    };
    let hover = if action.is_some() {
        d.color("bright")
    } else {
        idle
    };
    button(super::icon_face::icon_face(
        kind,
        13.0,
        24.0,
        TAB_ICON_STROKE,
        idle,
        hover,
    ))
    .padding(0)
    .width(24)
    .height(24)
    .style(design::tab_icon_button)
    .on_press_maybe(action.map(Message::Ui))
    .into()
}
fn hidden_panes(app: &App) -> Vec<(String, String)> {
    app.session
        .and_then(|id| app.data.layouts.get(&id))
        .map(|layout| crate::pane_layout::hidden_panes(&layout.json))
        .unwrap_or_default()
}

fn session_shares(app: &App, session: u64) -> Vec<&SessionForward> {
    let mut forwards: Vec<_> = app
        .data
        .forwards
        .values()
        .filter(|forward| forward.session_id == session)
        .collect();
    forwards.sort_by_key(|forward| std::cmp::Reverse((forward.created_at_unix_ms, forward.id)));
    forwards
}

fn share_name(forward: &SessionForward) -> String {
    if !forward.label.is_empty() {
        forward.label.clone()
    } else if !forward.source_path.is_empty() {
        forward.source_path.clone()
    } else {
        format!("port {}", forward.worker_port)
    }
}

fn share_detail(forward: &SessionForward, now: i64) -> String {
    let folder = !forward.source_path.is_empty();
    if forward.target_reachable == Some(false) {
        return if folder {
            "not being served"
        } else {
            "not running"
        }
        .into();
    }
    let kind = if folder {
        "folder".into()
    } else {
        format!("port {}", forward.worker_port)
    };
    format!(
        "{kind} · {}",
        super::format::ago(now.saturating_sub(forward.created_at_unix_ms))
    )
}

const SHARE_ICON: f32 = 12.0;
const SHARE_STROKE: f32 = 1.5;

/// `.session-share-link`: the share's icon and name, opening it.
fn share_link<'a>(d: Design, forward: &SessionForward, wrap: bool) -> Element<'a, Message> {
    let unavailable = forward.target_reachable == Some(false) || forward.url.is_empty();
    let color = d.color(if unavailable { "muted" } else { "blue" });
    let icon = if forward.source_path.is_empty() {
        Icon::SharePort
    } else {
        Icon::ShareFolder
    };
    let name = txt(d, share_name(forward), 12.0)
        .line_height(iced::widget::text::LineHeight::Absolute(18.0.into()))
        .wrapping(if wrap {
            iced::widget::text::Wrapping::WordOrGlyph
        } else {
            iced::widget::text::Wrapping::None
        });
    let content = row![
        container(super::icon_face::icon_face(
            icon,
            SHARE_ICON,
            SHARE_ICON,
            SHARE_STROKE,
            color,
            color
        ))
        .padding(iced::Padding {
            top: if wrap { 3.0 } else { 0.0 },
            ..Default::default()
        }),
        name,
    ]
    .spacing(6)
    .align_y(if wrap {
        iced::alignment::Vertical::Top
    } else {
        iced::alignment::Vertical::Center
    });
    let id = forward.id;
    let link = button(content)
        .padding(0)
        .style(move |_, status| iced::widget::button::Style {
            text_color: color,
            ..design::link_button(status)
        })
        .on_press_maybe((!forward.url.is_empty()).then(|| Message::Ui(Action::OpenShare(id))));
    super::controls::on_right_press(link.into(), move |point| {
        Message::Ui(Action::Overlay(Overlay::ShareMenu(id, point)))
    })
}

fn share_context_menu(app: &App, forward: u64) -> (Element<'static, Message>, f32) {
    use super::popover::Entry;
    let share = app.data.forwards.get(&forward);
    let item = |label: &str, enabled: bool, action: Action| {
        Entry::Item(label.into(), enabled.then(|| Box::new(Message::Ui(action))))
    };
    let web = share.is_some_and(|share| matches!(share.scheme.as_str(), "http" | "https"));
    let entries = vec![
        item(
            "Open",
            share.is_some_and(|share| !share.url.is_empty()),
            Action::OpenShare(forward),
        ),
        Entry::Separator,
        item(
            "Open to the right",
            web,
            Action::OpenShareBeside(forward, crate::pane_tree::Position::Right),
        ),
        item(
            "Open below",
            web,
            Action::OpenShareBeside(forward, crate::pane_tree::Position::Below),
        ),
    ];
    let height = super::popover::height(&entries);
    (
        super::popover::menu(app.ui.design, TERMINAL_MENU_WIDTH, entries),
        height,
    )
}

/// `.session-shares`: a divider, the newest share, and the menu toggle.
fn share_control<'a>(app: &'a App, forwards: &[&SessionForward]) -> Element<'a, Message> {
    let d = app.ui.design;
    let Some(newest) = forwards.first() else {
        return space::horizontal().width(0).into();
    };
    let open = matches!(app.ui.overlay, Some(Overlay::Shares));
    let more = if forwards.len() > 1 {
        format!("{} more", forwards.len() - 1)
    } else {
        String::new()
    };
    let mut toggle = row![].spacing(2).align_y(iced::Center);
    if !more.is_empty() {
        toggle = toggle.push(
            txt(d, more, 11.0).line_height(iced::widget::text::LineHeight::Absolute(16.5.into())),
        );
    }
    let chevron = if open {
        d.color("bright")
    } else {
        d.color("dim")
    };
    toggle = toggle.push(super::icon_face::icon_face(
        Icon::ShareChevron,
        SHARE_ICON,
        SHARE_ICON,
        SHARE_STROKE,
        chevron,
        d.color("bright"),
    ));
    let toggle = button(toggle)
        .padding([2, 4])
        .style(move |theme, status| {
            let d = Design::of(theme);
            let hot = open
                || matches!(
                    status,
                    iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
                );
            iced::widget::button::Style {
                background: hot.then(|| d.color("panel-2").into()),
                text_color: d.color(if hot { "bright" } else { "dim" }),
                border: Border {
                    radius: d.px("radius-btn").into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        })
        .on_press(Message::Ui(if open {
            Action::CloseOverlay
        } else {
            Action::Overlay(Overlay::Shares)
        }));
    let menu = open.then(|| covering_pages(share_menu(app, forwards)));
    let toggle = super::anchored::anchored(toggle, menu, super::anchored::Placement::BelowEnd, 6.0);
    row![
        container(
            container(space::horizontal())
                .width(1)
                .height(16)
                .style(move |_| d.surface("line"))
        )
        .padding([0, 4]),
        container(
            row![share_link(d, newest, false), toggle]
                .spacing(4)
                .align_y(iced::Center)
        )
        .padding(iced::Padding {
            top: 0.0,
            right: 6.0,
            bottom: 0.0,
            left: 8.0,
        }),
    ]
    .align_y(iced::Center)
    .into()
}

/// `.session-shares-row`, with its hover wash when `highlighted`.
fn share_row<'a>(
    app: &'a App,
    forward: &SessionForward,
    highlighted: bool,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let down = forward.target_reachable == Some(false);
    let action = |icon: Icon, close: bool, message: Message| -> Element<'a, Message> {
        button(super::icon_face::icon_face(
            icon,
            SHARE_ICON,
            20.0,
            SHARE_STROKE,
            d.color("muted"),
            d.color(if close { "red" } else { "bright" }),
        ))
        .width(20)
        .height(20)
        .padding(0)
        .style(move |theme, status| {
            let d = Design::of(theme);
            let hot = matches!(
                status,
                iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
            );
            iced::widget::button::Style {
                background: hot.then(|| {
                    if close {
                        design::mix(d.color("red"), 10.0)
                    } else {
                        d.color("line-soft")
                    }
                    .into()
                }),
                border: Border {
                    radius: d.px("radius-btn").into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        })
        .on_press(message)
        .into()
    };
    let mut line = row![
        dot(d.color(if down { "red" } else { "green" }), 6.0),
        container(share_link(d, forward, true)).width(Fill),
        txt(d, share_detail(forward, app.ui.now), 11.0)
            .color(d.color(if down { "red" } else { "dim" }))
            .wrapping(iced::widget::text::Wrapping::None),
    ]
    .spacing(8)
    .align_y(iced::Center);
    if !forward.url.is_empty() {
        line = line.push(action(
            Icon::ShareCopy,
            false,
            Message::Ui(Action::Copy(forward.url.clone())),
        ));
    }
    line = line.push(action(
        Icon::ShareClose,
        true,
        Message::Ui(Action::Command(Box::new(ClientMsg::CloseForward {
            forward_id: forward.id,
        }))),
    ));
    container(line)
        .padding([5, 6])
        .width(Fill)
        .style(move |_| container::Style {
            background: highlighted.then(|| d.color("panel-2").into()),
            border: Border {
                radius: d.px("radius-btn").into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

/// `.session-shares-menu`: every share, newest first, with copy and close.
/// A menu that page panes cut themselves around, so it shows over a page
/// that stays live beneath it.
fn covering_pages<'a>(menu: Element<'a, Message>) -> Element<'a, Message> {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    return stack![
        menu,
        crate::page_pane::cover_probe(crate::page_pane::MENU_COVER)
    ]
    .into();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    menu
}

fn share_menu<'a>(app: &'a App, forwards: &[&SessionForward]) -> Element<'a, Message> {
    const MENU_WIDTH: f32 = 560.0;
    const MENU_MARGIN: f32 = 32.0;
    let d = app.ui.design;
    let mut list = column![container(row![
        txt(d, d.sentence("shared from this session"), 11.0)
            .color(d.color("dim"))
            .width(Fill),
        txt(d, forwards.len().to_string(), 11.0).color(d.color("dim")),
    ])
    .padding(iced::Padding {
        top: 2.0,
        right: 6.0,
        bottom: 6.0,
        left: 6.0,
    })];
    for forward in forwards {
        list = list.push(iced::widget::hover(
            share_row(app, forward, false),
            share_row(app, forward, true),
        ));
    }
    let width = MENU_WIDTH.min(app.ui.viewport.width - MENU_MARGIN);
    container(
        super::scroll_fade::fade(&app.ui.scroll_fade, "share-menu", scrollable(list))
            .height(iced::Shrink),
    )
    .width(width)
    .max_height((app.ui.viewport.height * 0.6).min(420.0))
    .padding(design::inside_border(6, 1.0))
    .style(move |_| container::Style {
        background: Some(d.color("panel").into()),
        border: Border {
            color: d.color("line-strong"),
            width: 1.0,
            radius: d.px("radius-card").into(),
        },
        shadow: d.shadow("shadow-md"),
        ..Default::default()
    })
    .into()
}

#[cfg(test)]
mod share_tests {
    use super::*;

    #[test]
    fn only_a_session_on_another_worker_names_it() {
        let (mut app, _) = App::boot();
        let mut session = super::super::session_status::test_session(7, SessionState::Working);
        session.worker_id = pm_protocol::domain::LOCAL_WORKER_ID;
        app.sessions.insert(7, session.clone());
        assert!(remote_worker(&app, 7).is_none());
        session.worker_id = 2;
        app.sessions.insert(7, session);
        assert!(
            remote_worker(&app, 7).is_none(),
            "an unknown worker shows nothing"
        );
        app.data.workers.insert(
            2,
            pm_protocol::domain::Worker {
                id: 2,
                name: "build-box".into(),
                hostname: String::new(),
                platform: String::new(),
                online: true,
                default_project_root: String::new(),
                last_seen_at_unix_ms: None,
                pm_version: String::new(),
                runtime: String::new(),
                container: String::new(),
                connect_mode: pm_protocol::domain::ConnectMode::Accept,
                endpoint: String::new(),
            },
        );
        assert_eq!(
            remote_worker(&app, 7).map(|worker| worker.name.as_str()),
            Some("build-box")
        );
    }

    #[test]
    fn only_a_freshly_finished_session_titles_in_green() {
        let d = Design::default();
        let fresh = session_title_color(d, SessionState::Idle, true);
        assert_ne!(fresh, d.color("bright"));
        assert_eq!(
            session_title_color(d, SessionState::Idle, false),
            d.color("bright")
        );
        assert_eq!(
            session_title_color(d, SessionState::Working, true),
            d.color("bright")
        );
    }

    #[test]
    fn labels_and_status_distinguish_folders_and_ports() {
        let mut forward = SessionForward {
            id: 1,
            session_id: 2,
            worker_port: 4321,
            listener_port: 0,
            slug: "preview".into(),
            label: String::new(),
            scheme: "http".into(),
            created_at_unix_ms: 1_000,
            url: String::new(),
            target_reachable: None,
            source_path: String::new(),
        };
        assert_eq!(share_name(&forward), "port 4321");
        assert_eq!(share_detail(&forward, 6_000), "port 4321 · 5s");
        forward.target_reachable = Some(false);
        assert_eq!(share_detail(&forward, 6_000), "not running");
        forward.source_path = "report".into();
        assert_eq!(share_name(&forward), "report");
        assert_eq!(share_detail(&forward, 6_000), "not being served");
        forward.label = "Report preview".into();
        forward.target_reachable = Some(true);
        assert_eq!(share_name(&forward), "Report preview");
        assert_eq!(share_detail(&forward, 6_000), "folder · 5s");
    }
}

const SHELL_TAB_TITLE_CHARS: usize = 32;

fn shell_tab_title(id: u64, configured: &str, live: &str) -> String {
    let live = live.trim();
    let configured = configured.trim();
    if live.is_empty() && (configured.is_empty() || configured.eq_ignore_ascii_case("shell")) {
        return format!("shell {id}");
    }
    let title = if live.is_empty() { configured } else { live };
    if title.chars().count() > SHELL_TAB_TITLE_CHARS {
        let prefix: String = title.chars().take(SHELL_TAB_TITLE_CHARS - 1).collect();
        format!("{prefix}…")
    } else {
        title.to_owned()
    }
}

/// `.terminal-tabs .pane-tab`: the 1px amber indicator is the visible part
/// of the tab's 2px border after the strip clips it.
fn terminal_tab<'a>(
    d: Design,
    active: bool,
    label: iced::widget::Row<'a, Message>,
    close: Option<Element<'a, Message>>,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    const TAB_GAP: f32 = 7.0;
    const TAB_PADDING: f32 = 12.0;
    const CLOSABLE_TAB_PADDING: f32 = 6.0;
    let right = if close.is_some() {
        CLOSABLE_TAB_PADDING
    } else {
        TAB_PADDING
    };
    let mut content = row![label.spacing(TAB_GAP).align_y(iced::Center)]
        .spacing(TAB_GAP)
        .height(Fill)
        .align_y(iced::Center);
    if let Some(close) = close {
        content = content.push(close);
    }
    let tab = button(content)
        .padding(iced::Padding {
            top: 0.0,
            right,
            bottom: 0.0,
            left: TAB_PADDING,
        })
        .height(TAB_HEIGHT - 2.0)
        .style(design::terminal_tab(active))
        .on_press_maybe(on_press);
    let indicator = container(space::horizontal())
        .width(Fill)
        .height(1)
        .style(move |_| container::Style {
            background: active.then(|| d.color("amber").into()),
            ..Default::default()
        });
    column![tab, indicator].width(iced::Shrink).into()
}

fn tab_close<'a>(d: Design, action: Option<Action>) -> Element<'a, Message> {
    let idle = if action.is_some() {
        d.color("dim")
    } else {
        design::mix(d.color("dim"), DISABLED_OPACITY)
    };
    let hover = if action.is_some() {
        d.color("red")
    } else {
        idle
    };
    button(super::icon_face::icon_face(
        Icon::Close,
        10.0,
        16.0,
        TAB_ICON_STROKE,
        idle,
        hover,
    ))
    .width(16)
    .height(16)
    .padding(0)
    .style(design::tab_close_button)
    .on_press_maybe(action.map(Message::Ui))
    .into()
}

fn tabs(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let mut tabs = row![].spacing(0).align_y(iced::Center);
    let mut actions = row![].spacing(0).align_y(iced::Center);
    if let Some(session_id) = app.session.filter(|id| app.sessions.contains_key(id)) {
        let unavailable = app.session_action_unavailable(session_id);
        let pane_terminals = app
            .data
            .layouts
            .get(&session_id)
            .map(|layout| crate::pane_layout::pane_terminals(&layout.json))
            .unwrap_or_default();
        let mut terminals: Vec<_> = app
            .terminals
            .values()
            .filter(|t| t.session_id == session_id && !pane_terminals.contains(&t.id))
            .collect();
        terminals.sort_by_key(|t| (t.kind != TerminalKind::Agent, t.created_at_unix_ms));
        let current = app
            .session_memory
            .terminal_tabs
            .get(&session_id)
            .copied()
            .filter(|id| terminals.iter().any(|terminal| terminal.id == *id));
        let session = &app.sessions[&session_id];
        let reviewing = matches!(app.ui.route, Route::Review(_));
        if !terminals
            .iter()
            .any(|terminal| terminal.kind == TerminalKind::Agent)
        {
            let active = current.is_none() && !reviewing;
            tabs = tabs.push(terminal_tab(
                d,
                active,
                row![
                    dot(state_color(d, session.state), 9.0),
                    txt(d, "agent", 12.0)
                ],
                None,
                Some(Message::Ui(Action::AgentTab)),
            ));
        }
        for terminal in terminals {
            let active = current
                .map_or(terminal.kind == TerminalKind::Agent, |id| id == terminal.id)
                && !matches!(app.ui.route, Route::Review(_));
            let mut label = row![];
            if terminal.kind == TerminalKind::Agent {
                if let Some(session) = app.sessions.get(&session_id) {
                    label = label.push(dot(state_color(d, session.state), 9.0));
                }
            }
            let name = if terminal.kind == TerminalKind::Agent {
                "agent".to_owned()
            } else {
                let live = app
                    .slots
                    .get(&terminal.id)
                    .filter(|slot| slot.generation == terminal.generation)
                    .map(|slot| slot.foreground_command.lock().unwrap());
                shell_tab_title(
                    terminal.id,
                    &terminal.title,
                    live.as_deref().map(String::as_str).unwrap_or(""),
                )
            };
            let close = if terminal.kind == TerminalKind::Agent {
                Action::Overlay(Overlay::Confirm {
                    title: "Stop this agent session?".into(),
                    detail: "The session remains available to resume.".into(),
                    action: Box::new(ClientMsg::KillSession { session_id }),
                })
            } else {
                Action::Command(Box::new(ClientMsg::CloseTerminal {
                    terminal_id: terminal.id,
                }))
            };
            let close = (terminal.kind != TerminalKind::Agent
                || !super::session_status::ended(session.state))
            .then(|| tab_close(d, unavailable.is_none().then_some(close)));
            tabs = tabs.push(terminal_tab(
                d,
                active,
                label.push(txt(d, name, 12.0)),
                close,
                Some(Message::Ui(Action::Tab(terminal.id))),
            ));
        }
        for review in app
            .data
            .reviews
            .values()
            .filter(|review| review.session_id == session_id)
        {
            let active = app.ui.route == Route::Review(review.id);
            let color = d.color(if active { "bright" } else { "muted" });
            let unseen =
                super::review_attention::tab_unseen(review, app.data.review_seen.get(&review.id));
            let mut label = row![
                Icon::Review.svg(12.0, color),
                txt(d, super::review_attention::tab_label(&review.label), 12.0),
            ];
            if unseen {
                label = label.push(dot(d.color("amber"), 6.0));
            }
            tabs = tabs.push(terminal_tab(
                d,
                active,
                label,
                None,
                Some(Message::Ui(Action::Review(super::reviews::Edit::OpenTab(
                    review.id,
                )))),
            ));
        }
        let new_shell_unavailable = app.new_shell_unavailable();
        tabs = tabs.push(tab_action(
            d,
            Icon::Plus,
            new_shell_unavailable.is_none().then_some(Action::NewShell),
        ));
        for (id, title) in hidden_panes(app) {
            actions = actions.push(hidden_chip(d, id, title));
        }
        let forwards = session_shares(app, session_id);
        if !forwards.is_empty() {
            actions = actions.push(share_control(app, &forwards));
        }
        if let Some(session) = app.sessions.get(&session_id) {
            if super::session_status::recovery_label(session).is_some() {
                let unavailable = app.resume_unavailable(session_id);
                actions = actions.push(
                    button(
                        txt(
                            d,
                            if session.resumable {
                                "resume"
                            } else {
                                "restart"
                            },
                            11.0,
                        )
                        .line_height(iced::widget::text::LineHeight::Absolute(16.5.into())),
                    )
                    .padding(design::inside_border([2, 9], 1.0))
                    .style(design::tab_resume)
                    .on_press_maybe(
                        unavailable
                            .is_none()
                            .then_some(Message::Ui(Action::ResumeSession(session_id))),
                    ),
                );
            }
        }
        if let Some(worker) = remote_worker(app, session_id) {
            actions = actions.push(container(sidebar_worker_chip(d, worker)).padding([0, 4]));
        }
        if let Some(name) = session_profile_name(app, session_id) {
            actions = actions.push(container(profile_chip(d, name)).padding([0, 4]));
        }
        actions = actions.push(session_info_hover(app, session_id));
    }
    let scroll =
        scrollable(tabs)
            .width(Fill)
            .direction(iced::widget::scrollable::Direction::Horizontal(
                iced::widget::scrollable::Scrollbar::new()
                    .width(0)
                    .scroller_width(0),
            ));
    container(column![
        container(row![scroll, actions].align_y(iced::Center))
            .padding([0, 6])
            .height(TAB_HEIGHT - 1.0),
        rule(d)
    ])
    .height(TAB_HEIGHT)
    .width(Fill)
    .style(design::panel)
    .into()
}
/// The worker a session runs on when it is not the controller's own.
fn session_profile_name(app: &App, session: u64) -> Option<String> {
    let id = app.sessions.get(&session)?.model_profile_id?;
    Some(
        app.data
            .models
            .get(&id)
            .map(|profile| profile.name.clone())
            .unwrap_or_else(|| format!("profile {id}")),
    )
}

fn profile_chip(d: Design, name: String) -> Element<'static, Message> {
    container(
        row![
            Icon::Cube.svg(11.0, d.color("muted")),
            container(
                txt(d, name, 10.0)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(d.color("muted")),
            )
            .max_width(110)
            .clip(true),
        ]
        .spacing(5)
        .align_y(iced::Center),
    )
    .padding([1, 6])
    .style(move |_| container::Style {
        border: Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-chip").into(),
        },
        ..Default::default()
    })
    .into()
}

fn remote_worker(app: &App, session: u64) -> Option<&pm_protocol::domain::Worker> {
    let worker = app.sessions.get(&session)?.worker_id;
    (worker != pm_protocol::domain::LOCAL_WORKER_ID)
        .then(|| app.data.workers.get(&worker))
        .flatten()
}

fn session_info_hover(app: &App, id: u64) -> Element<'_, Message> {
    let d = app.ui.design;
    let trigger = mouse_area(
        button(super::icon_face::icon_face(
            Icon::Info,
            13.0,
            24.0,
            TAB_ICON_STROKE,
            d.color("muted"),
            d.color("bright"),
        ))
        .width(24)
        .height(24)
        .padding(0)
        .style(design::tab_icon_button)
        .on_press(Message::Ui(Action::Tick)),
    )
    .on_enter(Message::Ui(Action::HoverCard(HoverCard::SessionInfo, true)))
    .on_exit(Message::Ui(Action::HoverCard(
        HoverCard::SessionInfo,
        false,
    )));
    let card = (app.ui.hover_card == Some(HoverCard::SessionInfo))
        .then(|| session_info_card(app, id))
        .flatten();
    super::anchored::anchored(
        trigger,
        card,
        super::anchored::Placement::BelowEnd,
        SESSION_INFO_GAP,
    )
    .into()
}

const SESSION_INFO_GAP: f32 = 4.0;
const SESSION_INFO_WIDTH: f32 = 340.0;
const SESSION_INFO_LABEL_CH: f32 = 7.0;

/// `.session-info-card`, the hover card for the session's (i) button.
fn session_info_card(app: &App, id: u64) -> Option<Element<'_, Message>> {
    use iced::widget::text::LineHeight;
    let d = app.ui.design;
    let session = app.sessions.get(&id)?;
    let row_text = |value: String, color: Color| -> Element<'_, Message> {
        txt(d, value, 12.0)
            .line_height(LineHeight::Absolute(18.0.into()))
            .wrapping(iced::widget::text::Wrapping::None)
            .color(color)
            .into()
    };
    let mut rows: Vec<(&str, Element<'_, Message>)> = Vec::new();
    let status = super::format::status_line(session);
    if !status.is_empty() {
        rows.push(("now", row_text(status, d.color("text"))));
    }
    rows.push(("state", state_badge(d, session.state)));
    rows.push((
        "agent",
        row_text(session.agent.as_str().into(), d.color("text")),
    ));
    rows.push((
        "project",
        row_text(
            app.projects
                .get(&session.project_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| format!("project {}", session.project_id)),
            d.color("text"),
        ),
    ));
    rows.push((
        "worker",
        row_text(
            app.data
                .workers
                .get(&session.worker_id)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| "local".into()),
            d.color("text"),
        ),
    ));
    rows.push((
        "running",
        row_text(super::format::elapsed(session, app.ui.now), d.color("text")),
    ));
    rows.push((
        "session",
        row_text(format!("#{}", session.id), d.color("text")),
    ));
    let label_width = d.ch(12.0) * SESSION_INFO_LABEL_CH;
    let rows = rows
        .into_iter()
        .fold(column![].spacing(5), |rows, (label, value)| {
            rows.push(
                row![
                    container(row_text(label.into(), d.color("dim"))).width(label_width),
                    value
                ]
                .spacing(10)
                .align_y(iced::Center),
            )
        });
    let card = container(
        column![
            txt(d, session.display_name(), 12.0)
                .font(d.weight(iced::font::Weight::Semibold))
                .line_height(LineHeight::Absolute(16.8.into()))
                .color(d.color("bright")),
            rows
        ]
        .spacing(8),
    )
    .width(SESSION_INFO_WIDTH)
    .padding(design::inside_border(
        iced::Padding {
            top: 10.0,
            right: 12.0,
            bottom: 12.0,
            left: 12.0,
        },
        1.0,
    ))
    .style(move |_| container::Style {
        border: Border {
            color: d.color("line-strong"),
            width: 1.0,
            radius: d.px("radius-card").into(),
        },
        shadow: d.shadow("shadow-md"),
        ..d.surface("panel")
    });
    Some(
        mouse_area(card)
            .on_enter(Message::Ui(Action::HoverCard(HoverCard::SessionInfo, true)))
            .on_exit(Message::Ui(Action::HoverCard(
                HoverCard::SessionInfo,
                false,
            )))
            .into(),
    )
}
pub(crate) const ACCOUNT_BUTTON: &str = "account-menu-trigger";
/// `.popover-menu` min-width.
const ACCOUNT_MENU_WIDTH: f32 = 208.0;
const ACCOUNT_MENU_RIGHT_MARGIN: f32 = 16.0;

fn account_menu_x(viewport: f32, width: f32) -> f32 {
    (viewport - width - ACCOUNT_MENU_RIGHT_MARGIN).max(0.0)
}

/// The account `Popover`: who is signed in, then Log out.
fn account_menu(app: &App, width: f32) -> Element<'static, Message> {
    let d = app.ui.design;
    let identity = container(
        iced::widget::rich_text([
            iced::widget::text::Span::<'static, ()>::new(d.sentence("signed in as "))
                .color(d.color("muted")),
            iced::widget::text::Span::new(app.username.clone()).color(d.color("text")),
        ])
        .size(11.0)
        .font(d.font()),
    )
    .padding([6, 8])
    .padding(iced::Padding {
        top: 6.0,
        right: 8.0,
        bottom: 8.0,
        left: 8.0,
    })
    .width(Fill);
    super::popover::frame(
        d,
        width,
        column![
            identity,
            rule(d),
            container(super::popover::item(
                d,
                "Log out".into(),
                Some(Message::Ui(Action::Logout)),
                false
            ))
            .padding(iced::Padding {
                top: 3.0,
                ..Default::default()
            }),
        ],
    )
}

/// `.popover-menu.ap-menu` min-width.
const TERMINAL_MENU_WIDTH: f32 = 180.0;
const TERMINAL_MENU_MARGIN: f32 = 8.0;

fn terminal_menu_position(anchor: f32, viewport: f32, size: f32) -> f32 {
    let available = (viewport - size).max(0.0);
    let margin = TERMINAL_MENU_MARGIN.min(available / 2.0);
    anchor.clamp(margin, available - margin)
}

/// The dashboard `PaneMenu`: new shells on each side, then zoom and hide.
fn terminal_menu(app: &App, terminal: u64) -> (Element<'static, Message>, f32) {
    use super::popover::Entry;
    let d = app.ui.design;
    let mut entries: Vec<Entry> = [
        ("New shell right", crate::pane_tree::Position::Right),
        ("New shell below", crate::pane_tree::Position::Below),
        ("New shell left", crate::pane_tree::Position::Left),
        ("New shell above", crate::pane_tree::Position::Above),
    ]
    .into_iter()
    .map(|(label, position)| {
        Entry::Item(
            label.into(),
            Some(Box::new(Message::Ui(Action::SplitShellAt(
                terminal, position,
            )))),
        )
    })
    .collect();
    let mut extra = Vec::new();
    if let Some(session) = app.session {
        if let Some(work) = app.workspaces.get(&session) {
            if let Some((pane, _)) = work
                .panes
                .iter()
                .find(|(_, view)| view.terminal() == Some(terminal))
            {
                if work.panes.len() > 1 {
                    let label = if work.panes.maximized() == Some(pane) {
                        "Restore"
                    } else {
                        "Zoom"
                    };
                    extra.push(Entry::Item(
                        label.into(),
                        Some(Box::new(Message::TogglePaneZoom(pane))),
                    ));
                }
                if app
                    .layout_root(session)
                    .is_some_and(|root| root.kind == TerminalKind::Agent && root.id != terminal)
                {
                    extra.push(Entry::Item(
                        "Hide".into(),
                        Some(Box::new(Message::Hide(pane))),
                    ));
                }
            }
        }
    }
    if !extra.is_empty() {
        entries.push(Entry::Separator);
        entries.extend(extra);
    }
    let height = super::popover::height(&entries);
    (
        super::popover::menu(d, TERMINAL_MENU_WIDTH, entries),
        height,
    )
}

/// The pane menu for a saved pane without a terminal: new shells beside it,
/// then zoom and hide.
fn pane_menu(
    app: &App,
    id: &str,
    pane: crate::pane_tree::Pane,
) -> (Element<'static, Message>, f32) {
    use super::popover::Entry;
    let d = app.ui.design;
    let mut entries: Vec<Entry> = [
        ("New shell right", crate::pane_tree::Position::Right),
        ("New shell below", crate::pane_tree::Position::Below),
        ("New shell left", crate::pane_tree::Position::Left),
        ("New shell above", crate::pane_tree::Position::Above),
    ]
    .into_iter()
    .map(|(label, position)| {
        Entry::Item(
            label.into(),
            Some(Box::new(Message::Ui(Action::SplitShellBeside(
                id.to_owned(),
                position,
            )))),
        )
    })
    .collect();
    let mut extra = Vec::new();
    if let Some(work) = app.session.and_then(|session| app.workspaces.get(&session)) {
        let collapsed = work
            .panes
            .get(pane)
            .is_some_and(|view| matches!(view, crate::PaneView::Collapsed(_)));
        if work.panes.len() > 1 && !collapsed {
            let label = if work.panes.maximized() == Some(pane) {
                "Restore"
            } else {
                "Zoom"
            };
            extra.push(Entry::Item(
                label.into(),
                Some(Box::new(Message::TogglePaneZoom(pane))),
            ));
        }
        extra.push(Entry::Item(
            "Hide".into(),
            Some(Box::new(Message::Hide(pane))),
        ));
    }
    if !extra.is_empty() {
        entries.push(Entry::Separator);
        entries.extend(extra);
    }
    let height = super::popover::height(&entries);
    (
        super::popover::menu(d, TERMINAL_MENU_WIDTH, entries),
        height,
    )
}

fn overlay_view<'a>(app: &'a App, overlay: &'a Overlay) -> Element<'a, Message> {
    let d = app.ui.design;
    let mut body = column![].spacing(12);
    let title = match overlay {
        Overlay::TerminalMenu(..) | Overlay::PaneMenu { .. } | Overlay::ShareMenu(..) => {
            return space::horizontal().into()
        }
        Overlay::ControllerUpdate => {
            let build = &app.data.build;
            if let Some(latest) = super::settings::published_update(build) {
                let running = build["version"].as_str().unwrap_or("unknown");
                let channel = build["channel"].as_str().unwrap_or("unknown");
                let mut detail = format!("channel {channel}");
                if let Some(at) = build["latestCheckedAtUnixMs"].as_i64() {
                    detail.push_str(&format!(
                        " · checked {}",
                        super::format::relative(app.ui.now.saturating_sub(at))
                    ));
                }
                body = body
                    .push(txt(d, format!("{running} → {latest}"), 16.0))
                    .push(txt(d, detail, 12.0).color(d.color("muted")))
                    .push(super::settings::update_instructions(d));
            }
            body = body.push(plain(d, "Close", Action::CloseOverlay));
            "Update available"
        }
        Overlay::ConnectionConfirm(id, operation) => {
            body = body.push(super::connection_actions::confirmation(
                app, *id, *operation,
            ));
            if *operation == super::connection_actions::Operation::Remove {
                "Remove connection"
            } else {
                "Activate without a successful test"
            }
        }
        Overlay::ConnectionEditor => {
            body = body.push(
                super::scroll_fade::fade(
                    &app.ui.scroll_fade,
                    "overlay-connection-editor",
                    iced::widget::scrollable(super::connection_editor::view(app)),
                )
                .height(iced::Shrink),
            );
            if app.ui.connection_editor.id.is_some() {
                "Edit connection"
            } else {
                "Add connection"
            }
        }
        Overlay::ConnectionCall(id) => {
            body = body.push(
                super::scroll_fade::fade(
                    &app.ui.scroll_fade,
                    "overlay-connection-call",
                    iced::widget::scrollable(super::connection_calls::detail(app, id)),
                )
                .height(iced::Shrink),
            );
            "Connection call"
        }
        Overlay::WorkerEnroll => return space::horizontal().into(),
        Overlay::WorkerConfirm(id, operation) => {
            body = body.push(super::workers::confirmation(app, *id, *operation));
            if *operation == super::workers::Operation::Remove {
                "Remove worker"
            } else {
                "Update worker"
            }
        }
        Overlay::Approval(id) => {
            body = body.push(super::approvals::detail(app, id));
            "Connection call approval"
        }
        Overlay::DiscardInstructions => {
            body = body
                .push(txt(
                    d,
                    "You have unsaved instruction edits. Discard them and load the selected layer?",
                    13.0,
                ))
                .push(
                    row![
                        plain(d, "Keep editing", Action::CloseOverlay),
                        plain(
                            d,
                            "Discard and load",
                            Action::Instruction(super::instructions::Edit::Discard)
                        )
                    ]
                    .spacing(8),
                );
            "Discard unsaved changes?"
        }
        Overlay::Account => return space::horizontal().into(),
        Overlay::SessionInfo(_) => "Session info",
        Overlay::Confirm { title, detail, .. } => {
            body = body.push(txt(d, detail.as_str(), 13.0)).push(
                row![
                    plain(d, "Cancel", Action::CloseOverlay),
                    plain(d, "Confirm", Action::Confirm)
                ]
                .spacing(8),
            );
            title.as_str()
        }
        Overlay::SessionMenu(_) => "Session",
        Overlay::BucketMenu(_) => "Bucket",
        Overlay::Shares => "Shared from this session",
        Overlay::StopPane { title, ended, .. } => {
            let (label, detail) = if *ended {
                (
                    "Dismiss pane",
                    format!("Remove {title} and its retained output from the layout?"),
                )
            } else {
                ("Stop pane", format!("Stop {title} and close its terminal?"))
            };
            body = body
                .push(txt(d, detail, 13.0))
                .push(plain(d, label, Action::ConfirmStopPane));
            label
        }
        Overlay::Spawn(_) => "New session",
    };
    container(
        column![
            row![
                txt(d, title, 16.0).width(Fill),
                icon(d, Icon::Close, Action::CloseOverlay)
            ]
            .align_y(iced::Center),
            rule(d),
            body
        ]
        .spacing(16),
    )
    .padding(22)
    .width(if matches!(overlay, Overlay::Approval(_)) {
        680
    } else {
        520
    })
    .max_height(700)
    .id(super::controls::MODAL_SCOPE)
    .style(move |_| d.card())
    .into()
}

#[cfg(test)]
mod terminal_menu_tests {
    #[test]
    fn shell_tabs_distinguish_default_titles_and_bound_unicode_labels() {
        assert_eq!(super::shell_tab_title(9, " Shell ", ""), "shell 9");
        assert_eq!(super::shell_tab_title(10, "", ""), "shell 10");
        assert_eq!(super::shell_tab_title(9, " my build ", ""), "my build");
        assert_eq!(
            super::shell_tab_title(9, "Shell", " cargo build "),
            "cargo build"
        );
        let long = "界".repeat(super::SHELL_TAB_TITLE_CHARS + 1);
        assert_eq!(
            super::shell_tab_title(9, &long, ""),
            format!("{}…", "界".repeat(super::SHELL_TAB_TITLE_CHARS - 1))
        );
    }

    use super::*;

    #[test]
    fn sidebar_toggle_names_its_action_and_platform_shortcut() {
        let (label, icon) = sidebar_toggle(false, true);
        assert_eq!(label, "Hide the session list (⌘\\)");
        assert!(matches!(icon, Icon::HideSessions));
        let (label, icon) = sidebar_toggle(true, false);
        assert_eq!(label, "Show the session list (Ctrl+Shift+\\)");
        assert!(matches!(icon, Icon::ShowSessions));
    }

    #[test]
    fn offline_worker_group_defaults_open_only_without_online_workers() {
        assert!(offline_workers_visible(None, 0));
        assert!(!offline_workers_visible(None, 1));
        assert!(!offline_workers_visible(Some(false), 0));
        assert!(offline_workers_visible(Some(true), 1));
    }

    #[test]
    fn sessions_with_unavailable_projects_still_have_an_unfiled_row() {
        let mut app = crate::App::boot().0;
        app.ui.all = true;
        app.sessions.insert(
            42,
            super::super::session_status::test_session(42, SessionState::Idle),
        );
        app.refresh_rows();
        assert_eq!(app.rows.first().map(|row| row.id), Some(42));
        assert_eq!(session_bucket(&app, 42), None);
        let _ = sidebar_row(&app, &app.rows[0], true);
        app.ui.all = false;
        app.ui.search = "42".into();
        app.ui.session_search.record(42);
        app.ui.session_search.added.insert(42);
        app.open_search_result(42);
        assert_eq!(app.session, Some(42));
        assert!(app.ui.search.is_empty());
        assert_eq!(app.rows.first().map(|row| row.id), Some(42));

        app.bucket = Some(5);
        app.refresh_rows();
        assert!(app.rows.is_empty());
    }

    #[test]
    fn removing_status_filter_recovers_hidden_search_results() {
        let mut app = crate::App::boot().0;
        app.ui.search = "fixture".into();
        app.sessions.insert(
            1,
            super::super::session_status::test_session(1, SessionState::Working),
        );
        app.sessions.insert(
            2,
            super::super::session_status::test_session(2, SessionState::Idle),
        );
        app.ui.session_search.record(2);
        let _ = app.ui_update(Action::State(Some(SessionState::Working)));
        assert!(app.rows.is_empty());
        assert!(app.ui.session_search.has_results());
        let _ = app.ui_update(Action::State(None));
        assert_eq!(app.rows.first().map(|row| row.id), Some(2));
        assert_eq!(app.ui.search, "fixture");
    }

    #[test]
    fn tally_filters_search_results_without_losing_their_server_order() {
        let mut app = crate::App::boot().0;
        app.show_ended = true;
        app.ui.search = "fixture".into();
        for (id, state) in [
            (1, SessionState::Failed),
            (2, SessionState::Working),
            (3, SessionState::Failed),
        ] {
            app.sessions
                .insert(id, super::super::session_status::test_session(id, state));
        }
        for id in [3, 2, 1] {
            app.ui.session_search.record(id);
        }
        app.ui.search_index = 2;
        let _ = app.ui_update(Action::State(Some(SessionState::Failed)));
        assert_eq!(
            app.rows.iter().map(|row| row.id).collect::<Vec<_>>(),
            [3, 1]
        );
        assert_eq!(app.ui.search_index, 1);
        let _ = app.ui_update(Action::State(None));
        assert_eq!(
            app.rows.iter().map(|row| row.id).collect::<Vec<_>>(),
            [3, 2, 1]
        );
    }

    #[test]
    fn failed_filter_uses_the_same_visibility_as_the_tally() {
        let mut app = crate::App::boot().0;
        app.show_ended = false;
        app.ui.all = true;
        app.sessions.insert(
            1,
            super::super::session_status::test_session(1, SessionState::Failed),
        );
        app.sessions.insert(
            2,
            super::super::session_status::test_session(2, SessionState::Working),
        );
        app.ui.state = Some(SessionState::Failed);
        app.refresh_rows();
        assert_eq!(app.active_state_filter(), None);
        assert_eq!(app.rows.iter().map(|row| row.id).collect::<Vec<_>>(), [2]);

        app.session = Some(1);
        app.refresh_rows();
        assert_eq!(app.active_state_filter(), Some(SessionState::Failed));
        assert_eq!(app.rows.iter().map(|row| row.id).collect::<Vec<_>>(), [1]);
        let _ = app.ui_update(Action::State(None));
        assert_eq!(app.active_state_filter(), None);
        assert_eq!(app.rows.len(), 2);
    }

    #[test]
    fn branch_tooltip_only_marks_a_linked_worktree_with_both_paths() {
        let mut git = pm_protocol::domain::SessionGit {
            branch: "feature".into(),
            worktree: "/repo/linked".into(),
            ..Default::default()
        };
        assert_eq!(branch_hint(&git), Some(("Branch feature".into(), false)));
        git.repo_root = "/repo".into();
        assert_eq!(
            branch_hint(&git),
            Some(("feature in worktree /repo/linked".into(), true))
        );
        git.worktree = git.repo_root.clone();
        assert_eq!(branch_hint(&git), Some(("Branch feature".into(), false)));
        git.branch.clear();
        assert_eq!(branch_hint(&git), None);
    }

    #[test]
    fn account_menu_keeps_the_top_bar_right_margin_when_space_allows() {
        assert_eq!(
            super::account_menu_x(1000.0, super::ACCOUNT_MENU_WIDTH),
            776.0
        );
        assert_eq!(super::account_menu_x(155.0, 155.0), 0.0);
    }

    #[test]
    fn context_menu_keeps_the_dashboard_margin_when_the_viewport_has_room() {
        assert_eq!(terminal_menu_position(0.0, 600.0, TERMINAL_MENU_WIDTH), 8.0);
        assert_eq!(
            terminal_menu_position(599.0, 600.0, TERMINAL_MENU_WIDTH),
            412.0
        );
        assert_eq!(
            terminal_menu_position(50.0, 600.0, TERMINAL_MENU_WIDTH),
            50.0
        );
        assert_eq!(
            terminal_menu_position(50.0, 120.0, TERMINAL_MENU_WIDTH),
            0.0
        );
    }
}
