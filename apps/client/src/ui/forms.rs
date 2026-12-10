use super::controls::button;
use super::{design, shell::txt, state::Action};
use crate::{App, Message};
use iced::{widget::column, Element};

pub fn input<'a>(
    app: &'a App,
    key: impl Into<String>,
    label: &'a str,
    default: &str,
    secret: bool,
) -> Element<'a, Message> {
    column![
        txt(app.ui.design, label, 12.0),
        field_input(app, key, default, secret)
    ]
    .spacing(5)
    .into()
}

pub(super) fn field_input<'a>(
    app: &App,
    key: impl Into<String>,
    default: &str,
    secret: bool,
) -> super::controls::Input<'a> {
    let d = app.ui.design;
    let key = key.into();
    super::controls::input("", value(app, &key, default))
        .secure(secret)
        .font(d.font())
        .size(d.px("base-font-size"))
        .line_height(iced::widget::text::LineHeight::Relative(1.5))
        .padding(d.control_padding())
        .style(design::input)
        .on_input(move |value| Message::Ui(Action::Field(key.clone(), value)))
}
#[derive(Clone, Copy)]
pub enum Tone {
    Normal,
    Primary,
    Danger,
}
pub fn action<'a>(
    app: &App,
    label: impl Into<String>,
    action: Action,
    busy: bool,
) -> Element<'a, Message> {
    action_tone(app, label, action, busy, Tone::Normal)
}
fn action_padding(d: design::Design) -> iced::Padding {
    design::inside_border(d.padding("btn-pad"), 1.0)
}
/// The width of an `action` button holding `label`.
pub fn action_width(app: &App, label: &str) -> f32 {
    let d = app.ui.design;
    let padding = action_padding(d);
    super::ellipsis::width(
        &d.button_label(label.into()),
        d.px("btn-size"),
        d.button_font(false),
    ) + padding.left
        + padding.right
}
pub fn action_tone<'a>(
    app: &App,
    label: impl Into<String>,
    action: Action,
    busy: bool,
    tone: Tone,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let padding = action_padding(d);
    button(
        txt(d, d.button_label(label.into()), d.px("btn-size"))
            .font(d.button_font(matches!(tone, Tone::Primary)))
            .line_height(iced::widget::text::LineHeight::Relative(1.5)),
    )
    .padding(padding)
    .style(move |theme, status| match tone {
        Tone::Normal => design::control(theme, status),
        Tone::Primary => design::primary(theme, status),
        Tone::Danger => design::danger(theme, status),
    })
    .on_press_maybe((!busy).then_some(Message::Ui(action)))
    .into()
}
pub fn value<'a>(app: &'a App, key: &str, default: &'a str) -> &'a str {
    app.ui
        .fields
        .get(key)
        .map(String::as_str)
        .unwrap_or(default)
}

pub fn segment<'a>(
    app: &App,
    items: impl IntoIterator<Item = (&'a str, Action, bool)>,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let mut choices = iced::widget::row![].spacing(2);
    for (label, action, selected) in items {
        choices = choices.push(
            button(txt(d, label, 12.0))
                .height(24)
                .padding([0, 10])
                .style(move |theme, status| {
                    let mut style = design::quiet(theme, status);
                    if selected {
                        style.background = Some(d.color("panel-2").into());
                        style.text_color = d.color("bright");
                        style.border = iced::Border {
                            color: d.color("line-strong"),
                            width: 1.0,
                            radius: d.px("radius-btn").into(),
                        };
                    }
                    style
                })
                .on_press(Message::Ui(action)),
        );
    }
    iced::widget::container(choices)
        .padding(3)
        .style(move |_| iced::widget::container::Style {
            background: Some(d.color("panel-3").into()),
            border: iced::Border {
                color: d.color("line"),
                width: 1.0,
                radius: d.px("radius-seg").into(),
            },
            ..Default::default()
        })
        .into()
}
