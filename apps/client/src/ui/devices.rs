use super::{
    format, forms,
    shell::{dot, rule, txt},
    state::{Action, Request},
};
use crate::{App, Message};
use iced::{
    widget::{column, container, row},
    Element, Fill,
};
use serde::Deserialize;

pub(super) const ERROR_KEY: &str = "page-error:devices";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Device {
    id: String,
    name: String,
    platform: String,
    app_installation_id: String,
    created_at_unix_ms: i64,
    last_seen_at_unix_ms: Option<i64>,
}
fn platform(value: &str) -> &str {
    match value.to_ascii_lowercase().as_str() {
        "ios" => "iOS",
        "android" => "Android",
        "cli" => "Command line",
        _ => value,
    }
}
fn last_seen(at: Option<i64>, now: i64) -> (String, bool) {
    let Some(at) = at else {
        return ("never".into(), false);
    };
    let age = now.saturating_sub(at).max(0);
    if age < format::MS_PER_DAY {
        (format!("{} ago", format::ago(age)), true)
    } else {
        (format::day(at), false)
    }
}

impl App {
    pub fn load_devices(&mut self) {
        self.api(
            Request::Page("devices".into()),
            "GET",
            "api/mobile/devices",
            None,
        );
    }
    pub fn revoke_device(&mut self, id: String) {
        if self
            .ui
            .requests
            .values()
            .any(|r| matches!(r, Request::RevokeDevice(other) if other == &id))
        {
            return;
        }
        self.ui.fields.remove(ERROR_KEY);
        let path = format!("api/mobile/devices/{}", super::approvals::segment(&id));
        self.api(Request::RevokeDevice(id), "DELETE", &path, None);
    }
}
pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let mut page = column![super::kit::page_head(
        d,
        "Devices",
        super::kit::description(
            d,
            "Phones and command-line logins signed in to this controller. To add one, sign in from the Puppet Master app or with pm login, using your username and password."
        ),
        None,
    )];
    if let Some(error) = app.ui.fields.get(ERROR_KEY) {
        page = page.push(
            container(
                row![
                    txt(d, error, 12.0).color(d.color("red")).width(Fill),
                    forms::action(app, "Dismiss", Action::DismissDeviceError, false)
                ]
                .spacing(12)
                .align_y(iced::Center),
            )
            .padding(12)
            .style(move |_| d.card()),
        );
    }
    if let Some(value) = app.ui.pages.get("devices") {
        match value
            .get("devices")
            .cloned()
            .and_then(|v| serde_json::from_value::<Vec<Device>>(v).ok())
        {
            Some(devices) if devices.is_empty() => {
                page = page.push(super::kit::empty(
                    d,
                    "No devices enrolled",
                    "Sign in from the app or with pm login, using your username and password, to enroll one.",
                    Vec::new(),
                ));
            }
            Some(devices) => {
                let narrow = super::settings::narrow_layout(super::sheet::page_width(app));
                let mut table = column![];
                if !narrow {
                    table = table.push(
                        container(
                            row![
                                txt(d, "Device", 11.0).width(Fill),
                                txt(d, "Device ID", 11.0).width(Fill),
                                txt(d, "Enrolled", 11.0).width(125),
                                txt(d, "Last seen", 11.0).width(125),
                                container(iced::widget::space::horizontal()).width(70)
                            ]
                            .spacing(12),
                        )
                        .padding([10, 14]),
                    );
                }
                for (index, device) in devices.into_iter().enumerate() {
                    let busy =
                        app.ui.requests.values().any(
                            |r| matches!(r, Request::RevokeDevice(other) if other == &device.id),
                        );
                    let (seen_label, recent) = last_seen(device.last_seen_at_unix_ms, app.ui.now);
                    let mut seen = row![].spacing(5).align_y(iced::Center);
                    if recent {
                        seen = seen.push(dot(d.color("green"), 7.0));
                    }
                    let label = txt(d, seen_label, 12.0);
                    seen = seen.push(if recent {
                        label
                    } else {
                        label.color(d.color("muted"))
                    });
                    let name = if device.name.is_empty() {
                        "Unnamed device".into()
                    } else {
                        device.name
                    };
                    let mut identity = column![txt(d, name, 13.0)].spacing(4);
                    if !device.platform.is_empty() {
                        identity = identity.push(
                            txt(d, platform(&device.platform).to_owned(), 11.0)
                                .color(d.color("muted")),
                        );
                    }
                    let cells: [(&str, iced::Length, Element<'_, Message>); 4] = [
                        ("Device", Fill, identity.into()),
                        (
                            "Device ID",
                            Fill,
                            txt(d, device.app_installation_id, 11.0).into(),
                        ),
                        (
                            "Enrolled",
                            125.into(),
                            txt(d, format::day(device.created_at_unix_ms), 12.0).into(),
                        ),
                        ("Last seen", 125.into(), seen.into()),
                    ];
                    let revoke =
                        forms::action(app, "Revoke", Action::RevokeDevice(device.id), busy);
                    let content: Element<'_, Message> = if narrow {
                        column(cells.into_iter().map(|(label, _, value)| {
                            super::settings::labeled_cell(d, label, value)
                        }))
                        .spacing(4)
                        .push(container(revoke).padding(iced::Padding::ZERO.top(4)))
                        .into()
                    } else {
                        row(cells
                            .into_iter()
                            .map(|(_, width, value)| container(value).width(width).into()))
                        .spacing(12)
                        .align_y(iced::Center)
                        .push(container(revoke).width(70).align_x(iced::Right))
                        .into()
                    };
                    if index > 0 || !narrow {
                        table = table.push(rule(d));
                    }
                    table = table.push(container(content).padding([10, 14]));
                }
                page = page.push(container(table).width(Fill).style(move |_| d.card()));
            }
            None => {
                page = page.push(
                    txt(d, "The controller returned an invalid device list.", 13.0)
                        .color(d.color("red")),
                )
            }
        }
    } else {
        page = page.push(txt(d, "Loading devices…", 13.0));
    }
    const HINT_SIZE: f32 = 12.0;
    const HINT_CHARS: f32 = 68.0;
    const SET_BELOW_GAP: f32 = 10.0;
    use iced::widget::text::Span;
    let hint = iced::widget::rich_text([
        Span::<'static, Message>::new(
            "Revoking signs the device out at once. Token lifetimes are under ",
        )
        .color(d.color("muted")),
        Span::new("Daemon")
            .color(d.color("blue"))
            .link(Message::Ui(Action::Settings("daemon".into()))),
        Span::new(".").color(d.color("muted")),
    ])
    .size(HINT_SIZE)
    .font(d.font())
    .line_height(iced::widget::text::LineHeight::Relative(1.5))
    .on_link_click(|message| message);
    page.push(
        container(container(hint).max_width(d.ch(HINT_SIZE) * HINT_CHARS)).padding(iced::Padding {
            top: SET_BELOW_GAP,
            ..Default::default()
        }),
    )
    .into()
}
#[cfg(test)]
mod tests {
    #[test]
    fn device_cards_share_the_settings_navigation_breakpoint() {
        assert!(super::super::settings::narrow_layout(760.0));
        assert!(!super::super::settings::narrow_layout(761.0));
    }

    #[test]
    fn dismiss_only_clears_the_devices_error() {
        let (mut app, _) = crate::App::boot();
        app.ui
            .fields
            .insert(super::ERROR_KEY.into(), "Offline".into());
        app.ui
            .fields
            .insert("page-error:daemon".into(), "Offline".into());

        let _ = app.ui_update(super::Action::DismissDeviceError);

        assert!(!app.ui.fields.contains_key(super::ERROR_KEY));
        assert_eq!(app.ui.fields["page-error:daemon"], "Offline");
    }

    #[test]
    fn device_activity_uses_recent_indicator_until_exactly_one_day() {
        let at = 1_700_000_000_000;
        assert_eq!(super::last_seen(None, at), ("never".into(), false));
        assert_eq!(super::last_seen(Some(at), at - 1), ("0s ago".into(), true));
        let day = super::format::MS_PER_DAY;
        assert_eq!(
            super::last_seen(Some(at), at + day - 1),
            ("23h ago".into(), true)
        );
        assert_eq!(
            super::last_seen(Some(at), at + day),
            (super::format::day(at), false)
        );
    }

    #[test]
    fn device_ids_keep_their_full_wire_precision() {
        let device: super::Device = serde_json::from_value(serde_json::json!({"id":"18446744073709551615", "name":"", "platform":"ios", "appInstallationId":"test-installation", "createdAtUnixMs":0, "lastSeenAtUnixMs":null})).unwrap();
        assert_eq!(device.id, "18446744073709551615");
        assert!(device.last_seen_at_unix_ms.is_none());
        assert_eq!(super::platform("iOS"), "iOS");
        assert_eq!(super::platform("other"), "other");
    }
}
