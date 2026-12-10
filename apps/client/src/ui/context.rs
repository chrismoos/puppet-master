use super::{
    design::{self, Design},
    shell::txt,
    state::Action,
};
use crate::Message;
use iced::{
    widget::{container, row, space},
    Element,
};
use pm_protocol::domain::{ContextField, ContextKind, ContextSeverity};

pub fn visible(field: &ContextField) -> bool {
    !field.key.trim().is_empty() && !field.value.trim().is_empty()
}

fn progress(field: &ContextField) -> Option<f32> {
    (field.kind == ContextKind::Progress)
        .then(|| field.value.trim().parse::<f32>().ok())
        .flatten()
        .filter(|value| value.is_finite())
        .map(|value| value.clamp(0.0, 100.0))
}

pub fn chip(d: Design, session: u64, field: &ContextField) -> Element<'static, Message> {
    let label = if field.label.is_empty() {
        &field.key
    } else {
        &field.label
    };
    let pct = progress(field);
    let action = (field.kind == ContextKind::Url)
        .then(|| {
            if field.value.starts_with("pm:session/") {
                Some(Action::SessionReference(session, field.value.clone()))
            } else if field.value.starts_with("http://") || field.value.starts_with("https://") {
                Some(Action::Open(field.value.clone()))
            } else {
                None
            }
        })
        .flatten();
    let color = if action.is_some() {
        "blue"
    } else if field.kind == ContextKind::Code {
        "amber"
    } else if matches!(field.kind, ContextKind::Badge | ContextKind::Metric) {
        match field.severity {
            ContextSeverity::Neutral => "text",
            ContextSeverity::Info => "blue",
            ContextSeverity::Good => "green",
            ContextSeverity::Warn => "amber",
            ContextSeverity::Bad => "red",
        }
    } else {
        "text"
    };
    let value = if action.is_some() {
        "↗".into()
    } else if let Some(pct) = pct {
        format!("{}%", pct.round())
    } else {
        field.value.clone()
    };
    let mut content = row![txt(d, label.to_lowercase(), 10.5).color(d.color("muted"))]
        .spacing(4)
        .align_y(iced::Center);
    if let Some(pct) = pct {
        let fill = container(space::horizontal().width(40.0 * pct / 100.0).height(5))
            .style(move |_| d.surface("blue"));
        content = content.push(
            container(fill)
                .width(40)
                .height(5)
                .style(move |_| d.surface("line")),
        );
    }
    let mut value = txt(d, value, 10.5)
        .color(d.color(color))
        .wrapping(iced::widget::text::Wrapping::None);
    if field.kind == ContextKind::Code {
        value = value.font(design::MONO);
    }
    content = content.push(value);
    let chip = container(content)
        .height(17)
        .padding([0, 6])
        .align_y(iced::Center)
        .style(move |_| {
            let mut style = d.surface("panel-2");
            style.border.radius = d.px("radius-chip").into();
            style
        });
    if let Some(action) = action {
        super::controls::button(chip)
            .padding(0)
            .style(design::quiet)
            .on_press(Message::Ui(action))
            .into()
    } else {
        chip.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_context_stays_hidden_and_progress_is_bounded() {
        let mut field = ContextField {
            key: "progress".into(),
            label: String::new(),
            value: "120".into(),
            kind: ContextKind::Progress,
            severity: ContextSeverity::Neutral,
        };
        assert!(visible(&field));
        assert_eq!(progress(&field), Some(100.0));
        field.value = "-8".into();
        assert_eq!(progress(&field), Some(0.0));
        field.value = "NaN".into();
        assert_eq!(progress(&field), None);
        field.value = "  ".into();
        assert!(!visible(&field));
    }
}
