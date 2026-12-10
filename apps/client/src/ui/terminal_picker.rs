use super::{
    controls::button,
    design,
    shell::txt,
    state::{Action, Route},
};
use crate::{App, Message};
use iced::{
    widget::{column, container, row, space},
    Border, Element, Fill,
};
use serde_json::Value;

#[derive(Debug, Clone)]
pub enum Edit {
    Import,
    Export,
    FileLoaded(
        u64,
        u64,
        Result<Option<super::theme_import::Imported>, String>,
    ),
    Select(usize),
    Cancel,
    Apply,
    Reset,
}
#[derive(Default)]
pub struct Picker {
    pub selected: Option<Value>,
    pub imported: Option<Value>,
    pub file_busy: bool,
    pub file_version: u64,
    pub warnings: Vec<String>,
}
fn same_palette(a: &Value, b: &Value) -> bool {
    [
        "foreground",
        "background",
        "cursor",
        "cursorAccent",
        "selectionForeground",
        "selectionBackground",
    ]
    .into_iter()
    .chain(super::terminal_theme::ANSI)
    .all(|key| a["colors"][key] == b["colors"][key])
        && a["colors"]["extendedAnsi"] == b["colors"]["extendedAnsi"]
}
impl Picker {
    fn choices<'a>(&'a self, active: &'a Value) -> Vec<&'a Value> {
        let mut values: Vec<_> = super::terminal_theme::bundled().iter().collect();
        if let Some(imported) = self
            .imported
            .as_ref()
            .or_else(|| (!values.iter().any(|value| same_palette(value, active))).then_some(active))
        {
            values.push(imported);
        }
        values
    }
    fn active_index(&self, active: &Value) -> usize {
        let values = self.choices(active);
        let imported_index = super::terminal_theme::bundled().len();
        if let Some(imported) = values.get(imported_index) {
            if imported["name"] == active["name"] && same_palette(imported, active) {
                return imported_index;
            }
        }
        values
            .iter()
            .position(|value| same_palette(value, active))
            .unwrap_or_default()
    }
}
impl App {
    pub fn terminal_picker_edit(&mut self, edit: Edit) {
        let key = super::terminal_theme::USER_TERMINAL_THEME_KEY;
        if let Edit::FileLoaded(epoch, version, result) = edit {
            if epoch
                != self
                    .backend
                    .epoch
                    .load(std::sync::atomic::Ordering::Relaxed)
                || version != self.ui.terminal_picker.file_version
            {
                return;
            }
            self.ui.terminal_picker.file_busy = false;
            match result {
                Ok(Some((value, warnings))) => {
                    self.ui.terminal_picker.warnings = warnings;
                    self.ui.terminal_picker.imported = Some(value.clone());
                    self.ui.terminal_picker.selected = Some(value);
                    self.apply_terminal_theme();
                }
                Ok(None) => {}
                Err(error) => {
                    self.ui
                        .fields
                        .insert("preference-error:terminal.theme".into(), error);
                }
            }
            return;
        }
        if self.preference_busy(key) || self.ui.terminal_picker.file_busy {
            return;
        }
        match edit {
            Edit::Import | Edit::Export | Edit::FileLoaded(..) => {}
            Edit::Select(index) => {
                self.ui.fields.remove("preference-message:terminal.theme");
                self.ui.fields.remove("preference-error:terminal.theme");
                if index < super::terminal_theme::bundled().len() {
                    self.ui.terminal_picker.warnings.clear();
                }
                self.ui.terminal_picker.selected = self
                    .ui
                    .terminal_picker
                    .choices(&self.ui.terminal_theme)
                    .get(index)
                    .map(|value| (*value).clone());
                self.apply_terminal_theme();
            }
            Edit::Cancel => {
                self.ui.fields.insert(
                    "preference-message:terminal.theme".into(),
                    "Preview canceled; active theme restored.".into(),
                );
                self.ui.terminal_picker.warnings.clear();
                self.ui.terminal_picker.selected = None;
                self.apply_terminal_theme();
            }
            Edit::Apply => {
                if let Some(value) = self.ui.terminal_picker.selected.clone() {
                    self.preference(key, "api/user/settings/terminal-theme", Some(value));
                }
            }
            Edit::Reset => self.preference(key, "api/user/settings/terminal-theme", None),
        }
    }
    pub fn shown_terminal_theme(&self) -> &Value {
        if matches!(&self.ui.route, Route::Settings(section) if section == "terminal-theme") {
            if let Some(value) = &self.ui.terminal_picker.selected {
                return value;
            }
        }
        &self.ui.terminal_theme
    }
}
fn dispatch(edit: Edit) -> Message {
    Message::Ui(Action::TerminalTheme(edit))
}
fn color(value: &Value, key: &str) -> iced::Color {
    let raw = value["colors"][key].as_str().unwrap_or("#000000");
    let rgb = u32::from_str_radix(raw.get(1..7).unwrap_or_default(), 16).unwrap_or_default();
    let alpha = raw
        .get(7..9)
        .and_then(|s| u8::from_str_radix(s, 16).ok())
        .unwrap_or(u8::MAX);
    iced::Color::from_rgba8(
        (rgb >> 16) as u8,
        (rgb >> 8) as u8,
        rgb as u8,
        alpha as f32 / u8::MAX as f32,
    )
}
fn preview<'a>(app: &'a App, value: &'a Value) -> Element<'a, Message> {
    let d = app.ui.design;
    let foreground = color(value, "foreground");
    let background = color(value, "background");
    let border = color(value, "brightBlack");
    let text = |label: &'static str, key| {
        txt(d, label, 13.0)
            .font(design::MONO)
            .line_height(iced::widget::text::LineHeight::Absolute(22.1.into()))
            .color(color(value, key))
    };
    let selected_background = color(value, "selectionBackground");
    let cursor = color(value, "cursor");
    let mut path_color = foreground;
    path_color.a = 0.6;
    let screen = container(column![
        text("~/puppet-master", "foreground").color(path_color),
        row![text("✓", "green"), text(" tests passing", "foreground")],
        row![
            text("git", "blue"),
            text(" status ", "foreground"),
            text("--short", "yellow")
        ],
        row![
            text(" M", "red"),
            text(" web/src/views/SettingsPage.tsx", "foreground")
        ],
        container(text("selected terminal text", "selectionForeground")).style(move |_| {
            container::Style {
                background: Some(selected_background.into()),
                ..Default::default()
            }
        }),
        row![
            text("❯ ", "magenta"),
            container(space::horizontal())
                .width(8.06)
                .height(13.65)
                .style(move |_| container::Style {
                    background: Some(cursor.into()),
                    ..Default::default()
                })
        ]
        .align_y(iced::Center),
    ])
    .height(248)
    .padding([16, 18])
    .width(Fill)
    .style(move |_| container::Style {
        background: Some(background.into()),
        ..Default::default()
    });
    let ansi = row(super::terminal_theme::ANSI.iter().map(|key| {
        let fill = color(value, key);
        container(space::horizontal())
            .width(Fill)
            .height(14)
            .style(move |_| container::Style {
                background: Some(fill.into()),
                ..Default::default()
            })
            .into()
    }));
    container(column![screen, ansi])
        .padding(1)
        .style(move |_| container::Style {
            background: Some(border.into()),
            border: Border {
                radius: d.px("radius-card").into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

/// The 19.5px line a theme row's second line sits in, 3px below its top.
const BODY_LINE_PX: f32 = 19.5;
const SMALL_LINE: f32 = 14.0;
const SMALL_OFFSET: f32 = 3.0;

pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let active = &app.ui.terminal_theme;
    let shown = app.shown_terminal_theme();
    let active_index = app.ui.terminal_picker.active_index(active);
    let palettes = app.ui.terminal_picker.choices(active);
    let selected_index = app
        .ui
        .terminal_picker
        .selected
        .as_ref()
        .and_then(|selected| palettes.iter().position(|value| *value == selected))
        .unwrap_or(active_index);
    let previewing = selected_index != active_index;
    let busy = app.preference_busy(super::terminal_theme::USER_TERMINAL_THEME_KEY)
        || app.ui.terminal_picker.file_busy;
    let mut choices = column![];
    for (index, theme) in palettes.iter().copied().enumerate() {
        let selected = selected_index == index;
        let name = theme["name"].as_str().unwrap_or_default();
        let badge = if active_index == index {
            "Active"
        } else if selected {
            "Preview"
        } else {
            ""
        };
        let background = color(theme, "background");
        let bars = row(super::terminal_theme::ANSI[1..7].iter().map(|key| {
            let fill = color(theme, key);
            container(space::horizontal())
                .width(Fill)
                .height(5)
                .style(move |_| container::Style {
                    background: Some(fill.into()),
                    ..Default::default()
                })
                .into()
        }))
        .spacing(1)
        .align_y(iced::Alignment::End)
        .height(Fill);
        let swatch = container(bars)
            .width(44)
            .height(28)
            .padding(3)
            .style(move |_| container::Style {
                background: Some(background.into()),
                border: Border {
                    width: 1.0,
                    color: d.color("line-strong"),
                    radius: d.px("radius-btn").into(),
                },
                ..Default::default()
            });
        let luminance = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        let light = 0.2126 * luminance(background.r)
            + 0.7152 * luminance(background.g)
            + 0.0722 * luminance(background.b)
            > 0.5;
        if index > 0 {
            choices = choices.push(container(space::horizontal()).width(Fill).height(1).style(
                move |_| container::Style {
                    background: Some(d.color("line-soft").into()),
                    ..Default::default()
                },
            ));
        }
        let entry = button(
            row![
                swatch,
                column![
                    txt(d, name, 13.0)
                        .font(d.weight(iced::font::Weight::Medium))
                        .line_height(iced::widget::text::LineHeight::Relative(1.5))
                        .color(d.color("bright"))
                        .wrapping(iced::widget::text::Wrapping::None),
                    container(
                        txt(
                            d,
                            format!(
                                "{} · {}",
                                if index < super::terminal_theme::bundled().len() {
                                    "Built in"
                                } else {
                                    "Imported"
                                },
                                if light { "Light" } else { "Dark" }
                            ),
                            11.0
                        )
                        .line_height(iced::widget::text::LineHeight::Absolute(SMALL_LINE.into()))
                        .color(d.color("muted"))
                    )
                    .height(BODY_LINE_PX)
                    .padding(iced::Padding {
                        top: SMALL_OFFSET,
                        ..Default::default()
                    })
                ]
                .width(Fill),
                if badge.is_empty() {
                    Element::from(space::horizontal().width(0))
                } else {
                    super::kit::badge(
                        d,
                        badge,
                        if badge == "Active" {
                            super::kit::Tone::Ok
                        } else {
                            super::kit::Tone::Warn
                        },
                    )
                }
            ]
            .spacing(12)
            .align_y(iced::Center),
        )
        .width(Fill)
        .padding([9, 12])
        .style(move |theme, status| {
            let mut style = design::quiet(theme, status);
            if selected {
                style.background = Some(d.color("panel-2").into());
            }
            style.border = Border::default();
            style
        })
        .on_press_maybe((!busy).then(|| dispatch(Edit::Select(index))));
        let marker = container(space::vertical())
            .width(2)
            .height(Fill)
            .style(move |_| container::Style {
                background: selected.then(|| d.color("amber").into()),
                ..Default::default()
            });
        choices = choices.push(
            iced::widget::stack![entry, container(marker).height(Fill).width(Fill)]
                .height(iced::Shrink),
        );
    }
    let preview = preview(app, shown);
    let message = txt(
        d,
        if previewing {
            format!(
                "Previewing {}. Your terminals still use {}.",
                shown["name"].as_str().unwrap_or_default(),
                active["name"].as_str().unwrap_or_default()
            )
        } else {
            format!("{} is active.", shown["name"].as_str().unwrap_or_default())
        },
        12.0,
    )
    .color(d.color(if previewing { "warn-text" } else { "muted" }));
    let mut status = row![container(message).width(Fill)]
        .spacing(8)
        .align_y(iced::Center);
    if previewing {
        status = status.push(
            button(txt(d, "Cancel", 12.0))
                .padding([6, 12])
                .style(design::quiet)
                .on_press_maybe((!busy).then(|| dispatch(Edit::Cancel))),
        );
        status = status.push(
            button(txt(d, if busy { "Saving…" } else { "Apply theme" }, 12.0))
                .padding([6, 12])
                .style(design::primary)
                .on_press_maybe((!busy).then(|| dispatch(Edit::Apply))),
        );
    }
    let bar = container(row![space::vertical().height(26).width(0), status].align_y(iced::Center))
        .padding([10, 13])
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(d.color(if previewing { "warn-bg" } else { "panel" }).into()),
            border: Border {
                width: 1.0,
                color: d.color(if previewing { "warn-line" } else { "line" }),
                radius: d.px("radius-card").into(),
            },
            ..Default::default()
        });
    let mut side = column![preview, bar].spacing(12).width(Fill);
    if let Some(message) = app.ui.fields.get("preference-message:terminal.theme") {
        side = side.push(txt(d, message, 12.0).color(d.color("green")));
    }
    if !app.ui.terminal_picker.warnings.is_empty() {
        side = side.push(txt(d, "Import diagnostics", 12.0));
        for warning in &app.ui.terminal_picker.warnings {
            side = side.push(txt(d, warning, 12.0).color(d.color("muted")));
        }
    }
    side = side.push(super::kit::hint_text(
        d,
        "Import a Puppet Master JSON or Ghostty color theme, up to 64 KiB. Includes, paths, commands, and remote content in a file are never evaluated.",
    ));
    if let Some(error) = app.ui.fields.get("preference-error:terminal.theme") {
        side = side.push(txt(d, error, 12.0).color(d.color("red")));
    }
    let choices = container(choices)
        .padding(1)
        .style(move |_| container::Style {
            background: Some(d.color_or("list-bg", "panel").into()),
            border: Border {
                width: 1.0,
                color: d.color("line"),
                radius: d.px("radius-card").into(),
            },
            ..Default::default()
        });
    let content: Element<'_, Message> = if super::sheet::page_width(app) <= 760.0 {
        column![choices, side].spacing(20).into()
    } else {
        row![container(choices).width(300), side].spacing(16).into()
    };
    let reset_enabled = app
        .data
        .preferences
        .contains_key(super::terminal_theme::USER_TERMINAL_THEME_KEY)
        || previewing
        || app.ui.terminal_picker.imported.is_some();
    let actions = row![
        super::shell::btn_quiet(
            d,
            "Reset",
            (!busy && reset_enabled).then(|| dispatch(Edit::Reset))
        ),
        super::shell::btn(d, "Import", (!busy).then(|| dispatch(Edit::Import)), false),
        super::shell::btn(
            d,
            "Export JSON",
            (!busy).then(|| dispatch(Edit::Export)),
            false
        ),
    ]
    .spacing(8);
    let header: Element<'_, Message> = if super::sheet::page_width(app) <= 760.0 {
        column![
            super::settings::heading(
                app,
                "Terminal theme",
                "Colors for embedded terminals only. Pick one to preview it, then apply.",
            ),
            actions
        ]
        .spacing(12)
        .into()
    } else {
        super::kit::page_head(
            d,
            "Terminal theme",
            super::kit::description(
                d,
                "Colors for embedded terminals only. Pick one to preview it, then apply.",
            ),
            Some(actions.into()),
        )
    };
    column![header, content].into()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn file_results_reject_stale_epochs_and_versions_and_preserve_cancelled_preview() {
        let (mut app, _) = App::boot();
        let epoch = app.backend.epoch.load(std::sync::atomic::Ordering::Relaxed);
        let value = super::super::terminal_theme::bundled()[1].clone();
        app.ui.terminal_picker.file_version = 2;
        app.ui.terminal_picker.file_busy = true;
        app.terminal_picker_edit(Edit::FileLoaded(
            epoch,
            1,
            Ok(Some((value.clone(), Vec::new()))),
        ));
        assert!(app.ui.terminal_picker.imported.is_none());
        assert!(app.ui.terminal_picker.file_busy);
        app.terminal_picker_edit(Edit::FileLoaded(
            epoch.wrapping_add(1),
            2,
            Ok(Some((value.clone(), Vec::new()))),
        ));
        assert!(app.ui.terminal_picker.imported.is_none());
        app.terminal_picker_edit(Edit::FileLoaded(
            epoch,
            2,
            Ok(Some((value.clone(), Vec::new()))),
        ));
        assert_eq!(app.ui.terminal_picker.imported, Some(value.clone()));
        assert_eq!(app.ui.terminal_picker.selected, Some(value.clone()));
        assert!(!app.ui.terminal_picker.file_busy);
        app.terminal_picker_edit(Edit::FileLoaded(epoch, 2, Ok(None)));
        assert_eq!(app.ui.terminal_picker.selected, Some(value.clone()));
        app.terminal_picker_edit(Edit::FileLoaded(epoch, 2, Err("invalid file".into())));
        assert_eq!(app.ui.terminal_picker.selected, Some(value));
        assert_eq!(
            app.ui.fields["preference-error:terminal.theme"],
            "invalid file"
        );
    }
    #[test]
    fn custom_choices_match_by_palette_and_retain_import_identity() {
        let builtin = super::super::terminal_theme::builtin();
        let picker = Picker::default();
        let count = super::super::terminal_theme::bundled().len();
        let mut renamed = builtin.clone();
        renamed["name"] = serde_json::json!("Renamed");
        assert_eq!(picker.choices(&renamed).len(), count);
        assert_eq!(picker.active_index(&renamed), 0);
        let mut custom = renamed.clone();
        custom["colors"]["red"] = serde_json::json!("#123456");
        assert_eq!(picker.choices(&custom).len(), count + 1);
        assert_eq!(picker.active_index(&custom), count);
        let picker = Picker {
            selected: None,
            imported: Some(renamed.clone()),
            ..Default::default()
        };
        assert_eq!(picker.active_index(&renamed), count);
        assert_eq!(picker.active_index(builtin), 0);
        assert_eq!(picker.choices(builtin).last().unwrap()["name"], "Renamed");
    }
    #[test]
    fn preview_uses_individual_palette_colors_and_selection_alpha() {
        let mut value = super::super::terminal_theme::builtin().clone();
        value["colors"]["red"] = serde_json::json!("#123456");
        value["colors"]["selectionBackground"] = serde_json::json!("#abcdef80");
        assert_eq!(color(&value, "red"), iced::Color::from_rgb8(18, 52, 86));
        assert_eq!(
            color(&value, "selectionBackground"),
            iced::Color::from_rgba8(171, 205, 239, 128.0 / 255.0)
        );
        assert_ne!(color(&value, "red"), color(&value, "foreground"));
    }
    #[test]
    fn preview_is_local_failed_apply_is_retained_and_leaving_restores_persisted() {
        let (mut app, _) = App::boot();
        let _ = app.ui_update(Action::Settings("terminal-theme".into()));
        let original = app.ui.terminal_theme.clone();
        app.terminal_picker_edit(Edit::Select(1));
        assert_ne!(app.shown_terminal_theme(), &original);
        assert_eq!(app.ui.terminal_theme, original);
        assert!(!app
            .data
            .preferences
            .contains_key(super::super::terminal_theme::USER_TERMINAL_THEME_KEY));
        app.terminal_picker_edit(Edit::Apply);
        let request = app.ui.next_request - 1;
        app.api_result(request, Err("rejected".into()));
        assert_ne!(app.shown_terminal_theme(), &original);
        assert_eq!(app.ui.terminal_theme, original);
        let _ = app.ui_update(Action::Sessions);
        assert_eq!(app.shown_terminal_theme(), &original);
        let _ = app.ui_update(Action::Settings("terminal-theme".into()));
        app.terminal_picker_edit(Edit::Select(1));
        app.terminal_picker_edit(Edit::Apply);
        app.api_result(app.ui.next_request - 1, Ok(Arc::new(Value::Null)));
        assert_eq!(
            app.ui.terminal_theme,
            super::super::terminal_theme::bundled()[1]
        );
        assert!(app.ui.terminal_picker.selected.is_none());
        app.terminal_picker_edit(Edit::Reset);
        app.api_result(app.ui.next_request - 1, Ok(Arc::new(Value::Null)));
        assert_eq!(app.ui.terminal_theme, original);
    }
}
