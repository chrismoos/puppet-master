use super::{
    design,
    shell::{plain, txt},
    state::Action,
};
use crate::{App, Message};
use iced::{
    widget::{column, container, row, scrollable},
    Element, Fill,
};

pub(super) fn narrow_layout(width: f32) -> bool {
    width <= 760.0
}

pub(super) fn labeled_cell<'a>(
    d: design::Design,
    label: &'a str,
    value: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    row![
        txt(d, label, 11.0).color(d.color("dim")).width(92),
        container(value).width(Fill),
    ]
    .into()
}

fn settings_shell<'a>(
    app: &'a App,
    section: &'a str,
    page: Element<'a, Message>,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let mut navigation = column![].spacing(18);
    let mut mobile_choices = Vec::new();
    for (group, items) in [
        (
            "Your account",
            vec![
                ("appearance", "Appearance"),
                ("terminal-theme", "Terminal theme"),
                ("notifications", "Notifications"),
                ("password", "Password"),
            ],
        ),
        (
            "Workspace",
            vec![
                ("projects", "Projects"),
                ("connections", "Connections"),
                ("models", "Model profiles"),
                ("instructions", "Instructions"),
            ],
        ),
        (
            "Controller",
            vec![
                ("workers", "Workers"),
                ("mobile", "Devices"),
                ("daemon", "Daemon"),
                ("about", "About"),
            ],
        ),
    ] {
        let mut group_view = column![container(
            txt(d, group, 11.0)
                .line_height(iced::widget::text::LineHeight::Relative(1.5))
                .color(d.color("dim"))
        )
        .padding(iced::Padding {
            top: 0.0,
            right: 10.0,
            bottom: 4.0,
            left: 10.0
        })];
        for (name, label) in items {
            mobile_choices.push(super::spawn::Choice {
                id: name.into(),
                label: label.into(),
            });
            let selected = name == section;
            let marker = container(iced::widget::space::vertical())
                .width(2)
                .height(Fill)
                .style(move |_| container::Style {
                    background: selected.then(|| d.color("nav-bar").into()),
                    ..Default::default()
                });
            group_view = group_view.push(
                super::controls::button(
                    row![
                        marker,
                        container(txt(d, label, 13.0).color(d.color(if selected {
                            "bright"
                        } else {
                            "muted"
                        })))
                        .padding([0, 10])
                        .width(Fill)
                        .height(Fill)
                        .align_y(iced::Center),
                        container(
                            txt(
                                d,
                                match name {
                                    "projects" => app.projects.len().to_string(),
                                    "models" => app.data.models.len().to_string(),
                                    "workers" => app.data.workers.len().to_string(),
                                    _ => String::new(),
                                },
                                11.0
                            )
                            .color(d.color("dim"))
                        )
                        .padding([0, 10])
                        .height(Fill)
                        .align_y(iced::Center)
                    ]
                    .height(d.px("nav-item-h")),
                )
                .padding(0)
                .width(Fill)
                .style(move |theme, status| {
                    let mut style = design::quiet(theme, status);
                    if selected {
                        style.background = Some(d.color("panel-2").into());
                    }
                    style
                })
                .on_press(Message::Ui(Action::Settings(name.into()))),
            );
        }
        navigation = navigation.push(group_view);
    }
    let title = mobile_choices
        .iter()
        .find(|choice| choice.id == section)
        .map(|choice| format!("/ {}", choice.label));
    let footer = container(
        txt(d, nav_footer(&app.username, &app.data.build), 11.0)
            .color(d.color("dim"))
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
    )
    .padding(10)
    .width(Fill);
    let narrow = narrow_layout(super::sheet::page_width(app));
    let corner = super::sheet::corner(app);
    let main = super::scroll_fade::fade(
        &app.ui.scroll_fade,
        "settings-page",
        scrollable(container(page).width(Fill).padding(if narrow {
            iced::Padding {
                top: 20.0,
                right: 16.0,
                bottom: 40.0,
                left: 16.0,
            }
        } else {
            d.padding("page-pad")
        })),
    )
    .width(Fill)
    .height(Fill);
    let body: Element<'a, Message> = if narrow {
        let selected = mobile_choices
            .iter()
            .find(|choice| choice.id == section)
            .cloned();
        let picker = super::select::pick_list(mobile_choices, selected, |choice| {
            Message::Ui(Action::Settings(choice.id))
        })
        .width(Fill)
        .font(d.font())
        .text_size(d.px("base-font-size"))
        .padding([10, 10])
        .style(design::select)
        .menu_style(design::menu);
        let header = container(picker)
            .padding([10, 16])
            .width(Fill)
            .style(move |_| container::Style {
                border: iced::Border {
                    width: 1.0,
                    color: d.color("line"),
                    ..Default::default()
                },
                ..d.surface("nav-bg")
            });
        column![header, main].height(Fill).into()
    } else {
        row![
            container(column![
                super::scroll_fade::fade(
                    &app.ui.scroll_fade,
                    "settings-nav",
                    scrollable(navigation)
                )
                .height(Fill),
                container(iced::widget::space::horizontal())
                    .width(Fill)
                    .height(1)
                    .style(move |_| d.surface("line-soft")),
                footer
            ])
            .padding(d.padding("nav-pad"))
            .width(236)
            .height(Fill)
            .style(move |_| container::Style {
                border: iced::Border {
                    radius: iced::border::bottom_left(corner),
                    ..Default::default()
                },
                ..d.surface("nav-bg")
            }),
            main
        ]
        .height(Fill)
        .into()
    };
    super::sheet::layer(
        app,
        super::sheet::bar(app, "Settings", title.filter(|_| !narrow), None),
        container(body).height(Fill).width(Fill).into(),
    )
}

pub fn heading<'a>(app: &App, title: &'a str, description: &'a str) -> Element<'a, Message> {
    let d = app.ui.design;
    column![
        txt(d, title, d.px("page-title-size"))
            .color(d.color("bright"))
            .font(iced::Font {
                weight: iced::font::Weight::Semibold,
                ..d.font()
            })
            .line_height(iced::widget::text::LineHeight::Relative(1.3)),
        container(
            txt(d, description, 13.0)
                .line_height(iced::widget::text::LineHeight::Relative(1.5))
                .color(d.color("muted"))
        )
        .max_width(624)
        .width(Fill),
    ]
    .spacing(3)
    .into()
}

pub fn view<'a>(app: &'a App, section: &'a str) -> Element<'a, Message> {
    let d = app.ui.design;
    let page = column![txt(
        d,
        if section == "appearance" {
            "Appearance".into()
        } else {
            section.replace('-', " ")
        },
        d.px("page-title-size")
    )]
    .spacing(20);
    if section == "terminal-theme" {
        return settings_shell(app, section, super::terminal_picker::view(app));
    }
    if section == "appearance" {
        return settings_shell(app, section, super::appearance::view(app));
    }
    if section == "connections" {
        let page = if matches!(
            app.ui.overlay,
            Some(super::state::Overlay::ConnectionEditor)
        ) {
            super::connection_editor::page(app)
        } else {
            super::connections::view(app)
        };
        return settings_shell(app, section, page);
    }
    if section == "workers" {
        return settings_shell(app, section, super::workers::view(app));
    }
    if section == "projects" {
        return settings_shell(app, section, super::catalog_view::view(app));
    }
    if section == "mobile" {
        return settings_shell(app, section, super::devices::view(app));
    }
    if section == "instructions" {
        return settings_shell(app, section, super::instructions::view(app));
    }
    if section == "daemon" {
        return settings_shell(app, section, super::daemon::view(app));
    }
    if section == "notifications" {
        return settings_shell(app, section, notifications(app));
    }
    if section == "password" {
        return settings_shell(app, section, password(app));
    }
    if section == "models" {
        return settings_shell(app, section, super::models::view(app));
    }
    if section == "about" {
        return settings_shell(app, section, about(app));
    }
    settings_shell(app, section, page.into())
}

fn password(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let busy = app
        .ui
        .requests
        .values()
        .any(|r| matches!(r, super::state::Request::Password));
    let secret = |key: &'static str| {
        let input = super::kit::input(
            d,
            "",
            super::forms::value(app, key, ""),
            true,
            move |value| Message::Ui(Action::Field(key.into(), value)),
        );
        super::kit::sized(super::controls::gate(input, busy), super::kit::FIELD_MEDIUM)
    };
    let mut fields = vec![
        super::kit::field(d, "Current password", secret("password:current"), None),
        super::kit::field(
            d,
            "New password",
            secret("password:new"),
            Some("At least 8 characters."),
        ),
        super::kit::field(d, "Confirm new password", secret("password:confirm"), None),
    ];
    if let Some(error) = app.ui.fields.get("password:error") {
        fields.push(
            txt(d, error, d.px("base-font-size"))
                .color(d.color("red"))
                .into(),
        );
    }
    if let Some(message) = app.ui.fields.get("password:status") {
        fields.push(status_box(d, message));
    }
    column![
        super::kit::page_head(
            d,
            "Password",
            super::kit::description(
                d,
                "Changing it signs out your other browsers. This one stays signed in, and devices stay enrolled because they carry their own token."
            ),
            None,
        ),
        super::kit::form_card(
            d,
            None,
            fields,
            vec![super::shell::btn_lg(
                d,
                if busy { "Changing…" } else { "Change password" },
                (!busy).then_some(Message::Ui(Action::Password)),
                true,
            )],
            NARROW_CARD,
        ),
    ]
    .into()
}
/// `.set-narrow-card`.
const NARROW_CARD: f32 = 560.0;

/// `.set-status`: a bordered note under a form's fields.
fn status_box<'a>(d: design::Design, message: &str) -> Element<'a, Message> {
    const STATUS_PADDING: [f32; 2] = [8.0, 11.0];
    container(txt(d, message.to_owned(), 12.0).color(d.color("ok-text")))
        .padding(design::inside_border(STATUS_PADDING, 1.0))
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(d.color("ok-bg").into()),
            border: iced::Border {
                color: d.color("ok-line"),
                width: 1.0,
                radius: d.px("radius-input").into(),
            },
            ..Default::default()
        })
        .into()
}

pub fn password_problem(current: &str, next: &str, confirm: &str) -> Option<&'static str> {
    if current.is_empty() || next.is_empty() || confirm.is_empty() {
        Some("Fill in every field.")
    } else if next != confirm {
        Some("The new passwords do not match.")
    } else if next.chars().count() < MIN_PASSWORD_CHARS {
        Some("The new password must be at least 8 characters.")
    } else if next == current {
        Some("The new password must differ from the current one.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn stepping_the_idle_threshold_saves_and_stays_in_range() {
        use super::super::state::{Action, Request};
        let mut app = crate::App::boot().0;
        app.data
            .preferences
            .insert("push.web_idle_minutes".into(), "0".into());
        let _ = app.ui_update(Action::NotificationStep(false));
        assert_eq!(
            app.ui
                .fields
                .get("notifications:minutes")
                .map(String::as_str),
            None
        );
        assert!(app.ui.requests.is_empty(), "stepping below zero is a no-op");
        let _ = app.ui_update(Action::NotificationStep(true));
        assert_eq!(app.ui.fields["notifications:minutes"], "1");
        assert!(app
            .ui
            .requests
            .values()
            .any(|r| matches!(r, Request::Notifications)));
    }

    #[test]
    fn a_rejected_password_change_reports_an_error_not_a_status() {
        use super::super::state::Action;
        let mut app = crate::App::boot().0;
        app.ui
            .fields
            .insert("password:current".into(), "old-password".into());
        app.ui
            .fields
            .insert("password:new".into(), "new-password".into());
        app.ui
            .fields
            .insert("password:confirm".into(), "different".into());
        let _ = app.ui_update(Action::Password);
        assert!(app.ui.fields.contains_key("password:error"));
        assert!(!app.ui.fields.contains_key("password:status"));
        assert!(app.ui.requests.is_empty());
    }

    #[test]
    fn idle_threshold_messages_read_as_the_dashboard_words_them() {
        assert_eq!(
            super::idle_threshold_message(0),
            "Your phone is notified even while you are working here."
        );
        assert!(super::idle_threshold_message(1).ends_with("for a minute."));
        assert!(super::idle_threshold_message(5).ends_with("for 5 minutes."));
    }

    #[test]
    fn nav_footer_names_the_build_and_any_non_stable_channel() {
        let build = serde_json::json!({"version": "1.2.3", "gitRev": "abc1234", "channel": "dev"});
        assert_eq!(
            super::nav_footer("ada", &build),
            "Signed in as ada\npm 1.2.3+abc1234 on the dev channel"
        );
        let stable =
            serde_json::json!({"version": "1.2.3", "gitRev": "abc1234", "channel": "stable"});
        assert_eq!(
            super::nav_footer("ada", &stable),
            "Signed in as ada\npm 1.2.3+abc1234"
        );
        assert_eq!(
            super::nav_footer("ada", &serde_json::Value::Null),
            "Signed in as ada"
        );
    }

    use super::password_problem;

    #[test]
    fn published_update_requires_a_nonempty_version() {
        for value in [
            serde_json::Value::Null,
            serde_json::json!(""),
            serde_json::json!(true),
        ] {
            assert_eq!(
                super::published_update(&serde_json::json!({"updateAvailable": value})),
                None
            );
        }
        assert_eq!(
            super::published_update(&serde_json::json!({"updateAvailable":"1.2.3"})),
            Some("1.2.3")
        );
    }

    #[test]
    fn about_refresh_uses_its_own_page_and_does_not_clear_the_top_bar_build() {
        let mut app = crate::App::boot().0;
        app.ui
            .pages
            .insert("about".into(), serde_json::json!({"version":"old"}));
        app.ui
            .fields
            .insert("page-error:about".into(), "Offline".into());
        app.data.build = serde_json::json!({"version":"running"});
        let _ = app.ui_update(super::Action::Settings("about".into()));
        assert!(!app.ui.pages.contains_key("about"));
        assert!(!app.ui.fields.contains_key("page-error:about"));
        let id = app.ui.latest["about"];
        app.api_result(id, Err(String::from("Offline").into()));
        assert!(app.ui.fields.contains_key("page-error:about"));
        assert_eq!(app.data.build["version"], "running");
    }

    #[test]
    fn about_controller_auto_check_toggle_writes_setting_without_daemon_page() {
        let mut app = crate::App::boot().0;
        assert!(!app.ui.pages.contains_key("daemon"));
        let _ = app.ui_update(super::Action::SetControllerAutoCheck(false));
        assert!(app.ui.requests.values().any(|request| matches!(
            request,
            super::super::state::Request::Setting(key) if key == "updates.check_enabled"
        )));
    }

    #[test]
    fn an_unread_release_channel_does_not_claim_the_controller_is_current() {
        assert_eq!(super::release_note(true, false), "This controller has not read its release channel yet, so there is nothing to compare its build against.");
        assert_eq!(
            super::release_note(true, true),
            "This controller runs the newest published build."
        );
        assert_eq!(
            super::release_note(false, false),
            "Automatic update checks are turned off. Use Check now to check manually."
        );
    }

    #[test]
    fn password_validation_matches_account_contract() {
        assert_eq!(
            password_problem("", "abcdefgh", "abcdefgh"),
            Some("Fill in every field.")
        );
        assert_eq!(
            password_problem("old", "abcdefgh", "different"),
            Some("The new passwords do not match.")
        );
        assert_eq!(
            password_problem("old", "😀😀😀😀", "😀😀😀😀"),
            Some("The new password must be at least 8 characters.")
        );
        assert_eq!(
            password_problem("abcdefgh", "abcdefgh", "abcdefgh"),
            Some("The new password must differ from the current one.")
        );
        assert_eq!(
            password_problem("old", "😀😀😀😀😀😀😀😀", "😀😀😀😀😀😀😀😀"),
            None
        );
    }
}

pub const MIN_PASSWORD_CHARS: usize = 8;
pub const MAX_IDLE_MINUTES: u16 = 1440;

fn notifications(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let busy = app
        .ui
        .requests
        .values()
        .any(|r| matches!(r, super::state::Request::Notifications));
    let active = app
        .data
        .preferences
        .get("push.web_idle_minutes")
        .map(String::as_str)
        .unwrap_or("3");
    let shown = super::forms::value(app, "notifications:minutes", active).to_owned();
    let field = super::controls::input("", &shown)
        .font(d.font())
        .size(d.px("base-font-size"))
        .line_height(iced::widget::text::LineHeight::Relative(1.5))
        .padding(iced::Padding {
            top: 4.0,
            bottom: 4.0,
            ..Default::default()
        })
        .align_center()
        .style(super::kit::stepper_field)
        .width(Fill)
        .on_input(|value| Message::Ui(Action::Field("notifications:minutes".into(), value)))
        .on_submit(Message::Ui(Action::Notifications))
        .commit_on_blur(
            Message::Ui(Action::Notifications),
            Message::Ui(Action::Field(
                "notifications:minutes".into(),
                active.to_owned(),
            )),
            busy,
        );
    let stepper = super::kit::stepper(
        d,
        field,
        (!busy).then(|| Message::Ui(Action::NotificationStep(false))),
        (!busy).then(|| Message::Ui(Action::NotificationStep(true))),
        "minutes",
    );
    let row = super::kit::list_row(
        d,
        super::kit::row_main(
            d,
            "Hold phone notifications while I work here",
            "Your phone stays quiet while you click, type, scroll, or touch in this browser, and resumes after you have been idle this long. A tab left open does not count. Set 0 to always notify your phone.",
            None,
        ),
        stepper,
        false,
    );
    let mut page = column![
        super::kit::page_head(
            d,
            "Notifications",
            super::kit::description(
                d,
                "How your phone and this browser share the job of getting your attention."
            ),
            None,
        ),
        super::kit::list(d, vec![row]),
    ];
    if shown
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|minutes| *minutes <= MAX_IDLE_MINUTES)
        .is_none()
    {
        page = page.push(
            txt(
                d,
                format!("Enter a whole number of minutes between 0 and {MAX_IDLE_MINUTES}."),
                d.px("base-font-size"),
            )
            .color(d.color("red")),
        );
    }
    if let Some(error) = app.ui.fields.get("notifications:error") {
        page = page.push(txt(d, error, d.px("base-font-size")).color(d.color("red")));
    }
    let status = if busy {
        "Saving…".to_owned()
    } else {
        app.ui
            .fields
            .get("notifications:status")
            .cloned()
            .unwrap_or_else(|| "Changes save as you make them.".into())
    };
    page.push(
        container(super::kit::hint_text(d, &status)).padding(iced::Padding {
            top: SET_BELOW_GAP,
            ..Default::default()
        }),
    )
    .into()
}
/// The idle threshold before the stored value loads.
pub const DEFAULT_IDLE_MINUTES: u16 = 3;

/// What the page says once the controller saved a threshold.
pub fn idle_threshold_message(minutes: u64) -> String {
    match minutes {
        0 => "Your phone is notified even while you are working here.".into(),
        1 => "Notifications wait until you have been idle here for a minute.".into(),
        minutes => {
            format!("Notifications wait until you have been idle here for {minutes} minutes.")
        }
    }
}

/// `.set-page .set-below` sits 10px under what it follows.
const SET_BELOW_GAP: f32 = 10.0;

/// `.set-nav-foot`: who is signed in, then the controller's build and,
/// off the stable channel, which channel it follows.
fn nav_footer(username: &str, build: &serde_json::Value) -> String {
    let field = |key: &str| {
        build
            .get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
    };
    let mut text = format!("Signed in as {username}");
    if !field("version").is_empty() {
        text.push_str(&format!("\npm {}+{}", field("version"), field("gitRev")));
        let channel = field("channel");
        if !channel.is_empty() && channel != "stable" {
            text.push_str(&format!(" on the {channel} channel"));
        }
    }
    text
}

fn about(app: &App) -> Element<'_, Message> {
    const BUILD_PADDING: [f32; 2] = [14.0, 16.0];
    const BUILD_GAP: f32 = 12.0;
    const HEAD_GAP: f32 = 8.0;
    const FACT_LABEL_WIDTH: f32 = 150.0;
    const FACT_COLUMN_GAP: f32 = 14.0;
    const FACT_ROW_GAP: f32 = 8.0;
    const FACT_SIZE: f32 = 12.0;
    const FACT_LABEL_SIZE: f32 = 11.0;
    const NOTE_SIZE: f32 = 11.5;
    const NOTE_LINE: f32 = 1.6;
    let d = app.ui.design;
    let build = app.ui.pages.get("about");
    let string = |key| {
        build
            .and_then(|build| build.get(key))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
    };
    let checking_controller = app
        .ui
        .requests
        .values()
        .any(|request| matches!(request, super::state::Request::CheckVersion));
    let checking_any = checking_controller || app.ui.client_update.checking;
    let check_button = super::shell::btn(
        d,
        if checking_any {
            "Checking…"
        } else {
            "Check now"
        },
        (!checking_any).then_some(Message::Ui(Action::CheckAllUpdates)),
        false,
    );
    let mut page = column![super::kit::page_head(
        d,
        "About",
        super::kit::description(
            d,
            if cfg!(target_arch = "wasm32") {
                "The build this controller runs, and the newest one published on the channel it follows."
            } else {
                "The desktop app installed on this machine, and the controller it is connected to."
            }
        ),
        Some(check_button),
    )]
    .spacing(16);
    #[cfg(not(target_arch = "wasm32"))]
    {
        page = page.push(super::client_updates::about_desktop_section(app));
    }
    if build.is_none() && !app.ui.fields.contains_key("page-error:about") {
        return page.into();
    }
    let Some(build) = build.filter(|_| !string("version").is_empty()) else {
        return page
            .push(super::kit::empty(
                d,
                "The controller did not answer",
                "Its build is read from /api/version, which this page could not reach.",
                Vec::new(),
            ))
            .into();
    };
    let running = if string("gitRev").is_empty() {
        string("version").to_owned()
    } else {
        format!("{} · {}", string("version"), string("gitRev"))
    };
    let check_enabled = build
        .get("updateCheckEnabled")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    let newest = build
        .get("latestVersion")
        .and_then(serde_json::Value::as_str);
    let behind = published_update(build).is_some();
    let mut head = row![txt(
        d,
        if cfg!(target_arch = "wasm32") {
            "Build"
        } else {
            "Controller"
        },
        13.0
    )
    .font(d.weight(iced::font::Weight::Semibold))
    .line_height(iced::widget::text::LineHeight::Relative(1.5))
    .color(d.color("bright"))]
    .spacing(12)
    .align_y(iced::alignment::Vertical::Bottom);
    if behind {
        head = head.push(super::kit::badge(
            d,
            "update available",
            super::kit::Tone::Warn,
        ));
    }
    let mut facts = vec![("Running", running, false)];
    let mut extra_facts = vec![
        ("Channel", string("channel").to_owned(), false),
        (
            "Newest published",
            newest.map(str::to_owned).unwrap_or_else(|| {
                if !check_enabled {
                    "checks disabled".to_owned()
                } else {
                    "not read yet".to_owned()
                }
            }),
            behind,
        ),
    ];
    if let Some(at) = build
        .get("latestCheckedAtUnixMs")
        .and_then(serde_json::Value::as_i64)
    {
        extra_facts.push((
            "Last checked",
            super::format::relative(app.ui.now - at),
            false,
        ));
    }
    let line = iced::widget::text::LineHeight::Absolute((FACT_SIZE * 1.5).into());
    let render_fact = |(label, value, warn): (&str, String, bool)| -> Element<'_, Message> {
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
    let saving_check = app.ui.requests.values().any(|request| {
        matches!(request, super::state::Request::Setting(key) if key == "updates.check_enabled")
    });
    let auto_check_row: Element<'_, Message> = row![
        txt(d, d.label("Automatic checks"), FACT_LABEL_SIZE)
            .font(d.font())
            .line_height(line)
            .color(d.color("slate"))
            .width(FACT_LABEL_WIDTH),
        super::kit::switch(
            d,
            check_enabled,
            (!saving_check).then_some(Message::Ui(Action::SetControllerAutoCheck(!check_enabled))),
        ),
    ]
    .spacing(FACT_COLUMN_GAP)
    .align_y(iced::Center)
    .into();
    let mut fact_rows: Vec<Element<'_, Message>> = facts.drain(..).map(render_fact).collect();
    fact_rows.push(auto_check_row);
    fact_rows.extend(extra_facts.into_iter().map(render_fact));
    let mut block = column![
        container(head).padding(iced::Padding {
            bottom: HEAD_GAP,
            ..Default::default()
        }),
        iced::widget::Column::with_children(fact_rows).spacing(FACT_ROW_GAP),
    ]
    .spacing(BUILD_GAP);
    if let Some(error) = app.ui.fields.get("about:check-error") {
        block = block.push(
            txt(d, error.as_str(), NOTE_SIZE)
                .line_height(iced::widget::text::LineHeight::Relative(NOTE_LINE))
                .color(d.color("danger-text")),
        );
    }
    block = if behind {
        if let Some(notes) = super::client_updates::release_notes_box(
            d,
            &app.ui.scroll_fade,
            "about-controller-notes",
            &app.ui.client_update.controller_notes,
            super::client_updates::ABOUT_NOTES_MAX_HEIGHT,
        ) {
            block = block.push(notes);
        }
        block.push(update_instructions(d))
    } else {
        block.push(
            txt(d, release_note(check_enabled, newest.is_some()), NOTE_SIZE)
                .line_height(iced::widget::text::LineHeight::Relative(NOTE_LINE))
                .color(d.color("muted")),
        )
    };
    page.push(
        container(block)
            .padding(BUILD_PADDING)
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(d.color("panel").into()),
                border: iced::Border {
                    color: d.color("line"),
                    width: 1.0,
                    radius: d.px("radius-card").into(),
                },
                ..Default::default()
            }),
    )
    .into()
}
pub(super) fn published_update(build: &serde_json::Value) -> Option<&str> {
    build
        .get("updateAvailable")?
        .as_str()
        .filter(|version| !version.is_empty())
}

pub(super) fn update_instructions(d: design::Design) -> Element<'static, Message> {
    column![
        txt(
            d,
            "Run the following on the controller to get the latest version:",
            13.0
        ),
        container(
            row![
                txt(d, "$ pm update", 13.0).font(design::MONO).width(Fill),
                plain(d, "copy", Action::Copy("pm update".into())),
            ]
            .align_y(iced::Center)
        )
        .padding([4, 8])
        .style(move |_| d.surface("panel-3")),
        txt(d, "After the update is fetched, restart your daemon.", 13.0),
    ]
    .spacing(10)
    .into()
}

fn release_note(check_enabled: bool, has_latest: bool) -> &'static str {
    if !check_enabled && !has_latest {
        "Automatic update checks are turned off. Use Check now to check manually."
    } else if has_latest {
        "This controller runs the newest published build."
    } else {
        "This controller has not read its release channel yet, so there is nothing to compare its build against."
    }
}
