use super::{
    controls::button,
    design::{self, Appearance, Design, UiTheme},
    shell::txt,
    state::Action,
};
use crate::{App, Message};
use iced::{
    widget::{column, container, row, space},
    Border, Element, Fill,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SidebarStyle {
    Dropdown,
    #[default]
    Rail,
}
impl SidebarStyle {
    pub fn name(self) -> &'static str {
        match self {
            Self::Dropdown => "dropdown",
            Self::Rail => "rail",
        }
    }
    pub fn parse(value: &str) -> Self {
        if value == "dropdown" {
            Self::Dropdown
        } else {
            Self::Rail
        }
    }
}
fn list_style(d: Design) -> container::Style {
    container::Style {
        background: Some(d.color_or("list-bg", "panel").into()),
        border: Border {
            color: d.color_or("card-line", "line"),
            width: if d.value("list-border-width").is_empty() {
                1.0
            } else {
                d.px("list-border-width")
            },
            radius: if d.value("list-radius").is_empty() {
                6.0
            } else {
                d.px("list-radius")
            }
            .into(),
        },
        ..Default::default()
    }
}
fn choices<'a>(
    app: &App,
    items: impl IntoIterator<Item = (&'static str, Action, bool)>,
    key: &str,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let busy = app.preference_busy(key);
    let buttons = items.into_iter().map(|(label, action, selected)| {
        button(txt(d, label, 12.0).line_height(iced::widget::text::LineHeight::Relative(1.5)))
            .height(24)
            .padding([0, 10])
            .style(move |theme, status| {
                let mut style = design::quiet(theme, status);
                if selected {
                    style.background = Some(d.color("panel-2").into());
                    style.border = Border {
                        width: 1.0,
                        color: d.color("line-strong"),
                        radius: d.px("radius-input").into(),
                    };
                    style.text_color = d.color("bright");
                }
                style
            })
            .on_press_maybe((!busy).then_some(Message::Ui(action)))
            .into()
    });
    container(iced::widget::Row::with_children(buttons).spacing(2))
        .padding(3)
        .style(move |_| container::Style {
            background: Some(d.color("panel-3").into()),
            border: Border {
                width: 1.0,
                color: d.color("line"),
                radius: d.px("radius-seg").into(),
            },
            ..Default::default()
        })
        .into()
}
fn setting_row<'a>(
    app: &App,
    title: &'static str,
    description: &'static str,
    control: Element<'a, Message>,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let text = column![
        txt(d, title, 13.0)
            .color(d.color("bright"))
            .line_height(iced::widget::text::LineHeight::Relative(1.5)),
        container(
            txt(d, description, 12.0)
                .line_height(iced::widget::text::LineHeight::Relative(1.5))
                .color(d.color("muted"))
        )
        .max_width(if d.theme == UiTheme::Midnight {
            490.0
        } else {
            560.0
        })
    ]
    .spacing(1)
    .width(Fill);
    let content: Element<'a, Message> = if super::sheet::page_width(app) <= 760.0 {
        column![text, control].spacing(10).into()
    } else {
        row![text, control].spacing(18).align_y(iced::Center).into()
    };
    let mut padding = d.padding("row-pad");
    let style = list_style(d);
    let sides = d.padding("list-border-width");
    if sides.top != sides.left || sides.bottom != sides.right {
        let edge = |height| {
            container(space::horizontal())
                .height(height)
                .width(Fill)
                .style(move |_| container::Style {
                    background: Some(style.border.color.into()),
                    ..Default::default()
                })
        };
        return container(column![
            edge(sides.top),
            container(content).padding(padding),
            edge(sides.bottom)
        ])
        .style(move |_| style)
        .into();
    }
    padding.top += style.border.width;
    padding.bottom += style.border.width;
    padding.left += style.border.width;
    padding.right += style.border.width;
    container(content)
        .padding(padding)
        .style(move |_| style)
        .into()
}
fn error<'a>(app: &'a App, key: &str) -> Option<Element<'a, Message>> {
    app.ui
        .fields
        .get(&format!("preference-error:{key}"))
        .map(|error| {
            txt(app.ui.design, error, 12.0)
                .color(app.ui.design.color("red"))
                .into()
        })
}
fn card<'a>(app: &App, theme: UiTheme) -> Element<'a, Message> {
    let d = app.ui.design;
    let preview = Design {
        theme,
        dark: d.dark,
    };
    let selected = d.theme == theme;
    let typeface = if theme == UiTheme::Midnight {
        "JetBrains Mono"
    } else {
        "Inter"
    };
    let mut accents = row![space::horizontal()].spacing(4).align_y(iced::Center);
    let apply = container(
        txt(preview, preview.button_label("Apply".into()), 10.0).font(preview.button_font(false)),
    )
    .padding([2, 7])
    .style(move |_| container::Style {
        background: Some(preview.color("panel").into()),
        text_color: Some(preview.color("blue")),
        border: Border {
            width: 1.0,
            color: preview.color("blue"),
            radius: 3.0.into(),
        },
        ..Default::default()
    });
    for key in ["amber", "green", "red"] {
        accents = accents.push(container(space::horizontal()).width(8).height(8).style(
            move |_| container::Style {
                background: Some(preview.color(key).into()),
                border: Border {
                    radius: 999.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            },
        ));
    }
    let swatch = container(
        column![
            row![
                txt(preview, "Aa", 16.0).line_height(iced::widget::text::LineHeight::Relative(1.0)),
                space::horizontal(),
                txt(preview, typeface, 10.0).color(preview.color("muted"))
            ]
            .align_y(iced::Alignment::End),
            space::vertical(),
            row![apply, accents].align_y(iced::Center)
        ]
        .height(Fill),
    )
    .height(96)
    .width(Fill)
    .padding([13, 15])
    .style(move |_| container::Style {
        background: Some(preview.color("bg").into()),
        text_color: Some(preview.color("bright")),
        border: Border {
            width: 1.0,
            color: preview.color("line"),
            radius: preview.px("radius-input").into(),
        },
        ..Default::default()
    });
    let mut meta = row![txt(d, typeface.to_uppercase(), 9.0)
        .line_height(iced::widget::text::LineHeight::Relative(1.5))
        .color(d.color("muted"))]
    .spacing(6);
    if selected {
        meta = meta.push(
            txt(d, "ACTIVE", 9.0)
                .line_height(iced::widget::text::LineHeight::Relative(1.5))
                .color(d.color("amber")),
        );
    }
    button(
        column![
            swatch,
            container(
                txt(d, theme.label(), 12.0)
                    .line_height(iced::widget::text::LineHeight::Relative(1.5))
                    .color(d.color("bright"))
            )
            .padding(iced::Padding {
                top: 6.0,
                ..Default::default()
            }),
            meta
        ]
        .spacing(0),
    )
    .width(Fill)
    .padding(11)
    .style(move |_, status| iced::widget::button::Style {
        background: Some(d.color("panel").into()),
        text_color: d.color("text"),
        border: Border {
            width: if selected { 2.0 } else { 1.0 },
            color: d.color(if selected {
                "amber"
            } else if status == iced::widget::button::Status::Hovered {
                "slate"
            } else {
                "line"
            }),
            radius: d.px("radius-card").into(),
        },
        ..Default::default()
    })
    .on_press_maybe(
        (!app.preference_busy("app.theme")).then_some(Message::Ui(Action::Theme(theme))),
    )
    .into()
}
pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let modes = Appearance::ALL.map(|mode| {
        (
            mode,
            match mode {
                Appearance::System => "System",
                Appearance::Light => "Light",
                Appearance::Dark => "Dark",
            },
        )
    });
    let mode = choices(
        app,
        modes
            .into_iter()
            .map(|(mode, label)| (label, Action::Appearance(mode), app.ui.appearance == mode)),
        "app.appearance",
    );
    let sidebar = choices(
        app,
        [
            (
                "Dropdown",
                Action::SidebarStyle(SidebarStyle::Dropdown),
                app.ui.sidebar_style == SidebarStyle::Dropdown,
            ),
            (
                "Rail",
                Action::SidebarStyle(SidebarStyle::Rail),
                app.ui.sidebar_style == SidebarStyle::Rail,
            ),
        ],
        "app.sidebar_style",
    );
    let head = container(super::settings::heading(
        app,
        "Appearance",
        "Saved to your account and applied in every browser you sign in from.",
    ))
    .padding(iced::Padding {
        bottom: 22.0,
        ..Default::default()
    });
    let mut body = column![
        head,
        setting_row(
            app,
            "Mode",
            "System follows your operating system's light or dark setting.",
            mode
        )
    ]
    .spacing(0);
    if let Some(error) = error(app, "app.appearance") {
        body = body.push(error);
    }
    body=body.push(container(setting_row(app,"Sidebar buckets","Switch buckets from a dropdown above the sessions, or from a rail of bucket buttons beside them.",sidebar)).padding(iced::Padding{top:26.0,..Default::default()}));
    if let Some(error) = error(app, "app.sidebar_style") {
        body = body.push(error);
    }
    let cards: Element<'_, Message> = if super::sheet::page_width(app) <= 760.0 {
        column(UiTheme::ALL.map(|theme| card(app, theme)))
            .spacing(12)
            .into()
    } else {
        row(UiTheme::ALL.map(|theme| card(app, theme)))
            .spacing(12)
            .into()
    };
    body = body.push(
        container(
            column![
                row![
                    txt(d, "Interface theme", 13.0)
                        .line_height(iced::widget::text::LineHeight::Relative(1.5))
                        .font(iced::Font {
                            weight: iced::font::Weight::Semibold,
                            ..d.font()
                        }),
                    txt(
                        d,
                        "Colors and typeface of everything outside the terminal",
                        12.0
                    )
                    .line_height(iced::widget::text::LineHeight::Relative(1.5))
                    .color(d.color("muted"))
                ]
                .spacing(12)
                .align_y(iced::Alignment::End),
                cards
            ]
            .spacing(8),
        )
        .padding(iced::Padding {
            top: 26.0,
            ..Default::default()
        }),
    );
    if let Some(error) = error(app, "app.theme") {
        body = body.push(error);
    }
    if let Some(message) = app.ui.fields.get("preference-message:app.theme") {
        body = body.push(txt(d, message, 12.0).color(d.color("green")));
    }
    body.into()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn preference_failures_do_not_apply_and_late_replies_preserve_newer_state() {
        let (mut app, _) = App::boot();
        let _ = app.ui_update(Action::Theme(UiTheme::Graphite));
        let first = app.ui.next_request - 1;
        assert_eq!(app.ui.design.theme, UiTheme::Midnight);
        assert!(app.preference_busy("app.theme"));
        let _ = app.ui_update(Action::Theme(UiTheme::Studio));
        assert_eq!(app.ui.next_request - 1, first);
        app.api_result(first, Err("rejected".into()));
        assert_eq!(app.ui.design.theme, UiTheme::Midnight);
        assert_eq!(app.ui.fields["preference-error:app.theme"], "rejected");
        assert!(!app.preference_busy("app.theme"));
        let _ = app.ui_update(Action::Theme(UiTheme::Graphite));
        app.api_result(
            app.ui.next_request - 1,
            Ok(Arc::new(serde_json::Value::Null)),
        );
        assert_eq!(app.ui.design.theme, UiTheme::Graphite);
        let _ = app.ui_update(Action::Theme(UiTheme::Studio));
        let pending = app.ui.next_request - 1;
        app.data.preferences.remove("app.theme");
        app.ui.preference_revision += 1;
        app.apply_preferences();
        app.api_result(pending, Ok(Arc::new(serde_json::Value::Null)));
        assert_eq!(app.ui.design.theme, UiTheme::Midnight);
    }
}
