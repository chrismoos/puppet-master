//! The session's split panes as the dashboard draws them: 24px `.ap-head`
//! headers, the agent's hover grip, and each pane kind's body.

use super::controls::button;
use super::design::{self, Design};
use super::icon_face::icon_face;
use super::icons::Icon;
use super::pane_area::{pane_area, Palette};
use super::shell::txt;
use super::state::{Action, Overlay, Route};
use crate::pane_layout::{self, Meta};
use crate::pane_tree::{Axis, Pane, HEAD_PX};
use crate::{App, Message, PaneView, Workspace};
use iced::widget::text::{LineHeight, Wrapping};
use iced::widget::{column, container, row, scrollable, text};
use iced::{Border, Color, Element, Fill};
use pm_protocol::domain::TerminalKind;
use std::collections::{HashMap, HashSet};

const HEAD_GAP: f32 = 4.0;
const BUTTON_PX: f32 = 20.0;
const BUTTON_ICON_PX: f32 = 14.0;
const BUTTON_STROKE: f32 = 1.4;
const CLOSE_STROKE: f32 = 1.6;
const GLYPH_ICON_PX: f32 = 12.0;
const GLYPH_STROKE: f32 = 1.6;
const TERMINAL_HOST_PADDING: f32 = 2.0;

pub fn view<'a>(app: &'a App, work: &'a Workspace, session: u64) -> Element<'a, Message> {
    let d = app.ui.design;
    let saved = app
        .data
        .layouts
        .get(&session)
        .map(|layout| layout.json.as_str());
    let root = app.layout_root(session);
    let root_pane = work
        .panes
        .iter()
        .find_map(|(pane, view)| {
            (view.terminal().is_some() && view.terminal() == root.map(|t| t.id)).then_some(pane)
        })
        .unwrap_or(work.focused);
    let single = work.panes.len() == 1;
    let mut collapsed = HashSet::new();
    let mut panes = Vec::new();
    let mut ghosts = HashMap::new();
    for (pane, view) in work.panes.iter() {
        let id = name_of(saved, view);
        let meta = id
            .as_deref()
            .and_then(|id| saved.and_then(|saved| pane_layout::meta(saved, id)));
        if matches!(view, PaneView::Collapsed(_)) {
            collapsed.insert(pane);
        }
        let element = if pane == root_pane {
            body(app, work, session, pane, view, meta.as_ref(), true)
        } else {
            let sideways = matches!(view, PaneView::Collapsed(_))
                && placed_axis(work, pane) == Some(Axis::Row);
            let title = shown_title(app, meta.as_ref(), view);
            ghosts.insert(pane, ghost(d, title.clone()));
            let head = head(
                app,
                session,
                pane,
                view,
                id.as_deref(),
                meta.as_ref(),
                title,
                sideways,
            );
            if matches!(view, PaneView::Collapsed(_)) {
                container(head)
                    .width(Fill)
                    .height(Fill)
                    .style(move |_| d.surface("panel-3"))
                    .into()
            } else {
                container(column![
                    head,
                    body(app, work, session, pane, view, meta.as_ref(), false)
                ])
                .width(Fill)
                .height(Fill)
                .style(move |_| d.surface("panel-3"))
                .into()
            }
        };
        panes.push((pane, element));
    }
    let agent_title = match root {
        Some(root) if crate::shell_tab(root).is_some() => "shell".to_owned(),
        _ => app
            .sessions
            .get(&session)
            .map(|s| s.display_name())
            .unwrap_or_else(|| "Agent".into()),
    };
    let kind = if root.and_then(crate::shell_tab).is_some() {
        "shell"
    } else {
        "agent"
    };
    ghosts.insert(root_pane, ghost(d, agent_title.clone()));
    let grip = (!single && !app.ui.focus).then(|| grip(d, agent_title, kind));
    let palette = Palette {
        line: d.color("line"),
        blue: d.color("blue"),
    };
    pane_area(
        work.panes.tree().clone(),
        root_pane,
        panes,
        grip,
        ghosts,
        collapsed,
        work.panes.maximized(),
        palette,
        |path, shares, done| Message::ResizePanes { path, shares, done },
        |source, target, position| Message::MovePane {
            source,
            target,
            position,
        },
        Message::TogglePaneZoom,
        Message::Focus,
    )
    .into()
}

fn placed_axis(work: &Workspace, pane: Pane) -> Option<Axis> {
    fn find(
        node: &crate::pane_tree::Node,
        pane: Pane,
        parent: Option<Axis>,
    ) -> Option<Option<Axis>> {
        match node {
            crate::pane_tree::Node::Leaf { pane: p, .. } => (*p == pane).then_some(parent),
            crate::pane_tree::Node::Split { axis, items, .. } => {
                items.iter().find_map(|item| find(item, pane, Some(*axis)))
            }
        }
    }
    find(work.panes.tree(), pane, None).flatten()
}

fn name_of(saved: Option<&str>, view: &PaneView) -> Option<String> {
    match view {
        PaneView::Terminal(id) => {
            saved.and_then(|saved| pane_layout::pane_for_terminal(saved, *id))
        }
        other => other.pane_id().map(str::to_owned),
    }
}

/// `shownTitle`: a program's live command when it has no title of its own.
fn shown_title(app: &App, meta: Option<&Meta>, view: &PaneView) -> String {
    let Some(meta) = meta else {
        return view.pane_id().unwrap_or("pane").to_owned();
    };
    if !meta.titled {
        let live = meta
            .terminal_id
            .and_then(|id| app.slots.get(&id))
            .map(|slot| slot.foreground_command.lock().unwrap().trim().to_owned())
            .unwrap_or_default();
        if !live.is_empty() {
            let program = live.split_whitespace().next().unwrap_or_default();
            return program.trim_start_matches('-').to_owned();
        }
    }
    meta.title.clone()
}

fn line(_size: f32, height: f32) -> LineHeight {
    LineHeight::Absolute(height.into())
}

#[allow(clippy::too_many_arguments)]
fn head<'a>(
    app: &'a App,
    session: u64,
    pane: Pane,
    view: &PaneView,
    id: Option<&str>,
    meta: Option<&Meta>,
    title: String,
    sideways: bool,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let kind = meta.map(|m| m.kind.as_str()).unwrap_or("shell");
    let collapsed = matches!(view, PaneView::Collapsed(_));
    let web = matches!(kind, "page" | "browser");
    let glyph_color = match kind {
        "page" => d.color("blue"),
        "browser" => d.color("muted"),
        _ => d.color("amber"),
    };
    let pending = id.is_some_and(|id| app.pane_mutation_pending(session, id));
    let glyph = button(icon_face(
        if collapsed {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        },
        GLYPH_ICON_PX,
        BUTTON_PX,
        GLYPH_STROKE,
        glyph_color,
        glyph_color,
    ))
    .width(BUTTON_PX)
    .height(BUTTON_PX)
    .padding(0)
    .style(pane_button(None))
    .on_press_maybe(id.filter(|_| !pending).map(|id| {
        Message::Ui(Action::PaneCollapse {
            session,
            pane: id.to_owned(),
            collapsed: !collapsed,
        })
    }));
    if sideways {
        return container(
            column![
                glyph,
                super::vertical_text::vertical_text(
                    &title,
                    11.0,
                    HEAD_PX,
                    d.font(),
                    d.color("bright")
                ),
            ]
            .spacing(HEAD_GAP)
            .align_x(iced::Center),
        )
        .padding(iced::Padding {
            top: 2.0,
            ..Default::default()
        })
        .width(Fill)
        .height(Fill)
        .align_x(iced::Center)
        .style(move |_| d.surface("panel"))
        .into();
    }
    let mut bar = row![
        glyph,
        txt(d, title, 11.0)
            .line_height(line(11.0, HEAD_PX))
            .wrapping(Wrapping::None)
            .color(d.color("bright"))
            .width(Fill),
    ]
    .spacing(HEAD_GAP)
    .align_y(iced::Center);
    if kind != "browser" {
        let (status, color) = match meta {
            _ if web => ("live".to_owned(), d.color("green")),
            Some(Meta {
                exit_code: Some(code),
                ..
            }) => (
                format!("exit {code}"),
                d.color(if *code == 0 { "muted" } else { "red" }),
            ),
            _ if view
                .terminal()
                .is_some_and(|t| app.terminals.contains_key(&t)) =>
            {
                ("running".to_owned(), d.color("green"))
            }
            Some(Meta {
                terminal_id: Some(t),
                ..
            }) if app.terminals.contains_key(t) => ("running".to_owned(), d.color("green")),
            _ => ("starting".to_owned(), d.color("muted")),
        };
        bar = bar.push(
            container(
                txt(d, status, 10.0)
                    .line_height(line(10.0, HEAD_PX))
                    .wrapping(Wrapping::None)
                    .color(color),
            )
            .padding(iced::Padding {
                right: 2.0,
                ..Default::default()
            }),
        );
    }
    if !web {
        let on = meta.is_some_and(|m| m.user_input);
        bar = bar.push(pane_icon_button(
            d,
            if on {
                Icon::Keyboard
            } else {
                Icon::KeyboardOff
            },
            BUTTON_STROKE,
            on.then(|| d.color("amber")),
            false,
            id.filter(|_| !pending).map(|id| {
                Message::Ui(Action::PaneInput {
                    session,
                    pane: id.to_owned(),
                    enabled: !on,
                })
            }),
        ));
    }
    if kind == "page" {
        if let Some((_, Some(path))) = id.and_then(|id| {
            app.data
                .layouts
                .get(&session)
                .and_then(|layout| pane_layout::page(&layout.json, id))
        }) {
            #[cfg(any(target_arch = "wasm32", target_os = "macos", target_os = "linux"))]
            {
                bar = bar.push(pane_icon_button(
                    d,
                    Icon::PaneReload,
                    BUTTON_STROKE,
                    None,
                    false,
                    Some(Message::Ui(Action::ReloadPage(path.clone()))),
                ));
            }
            bar = bar.push(pane_icon_button(
                d,
                Icon::PaneOpen,
                BUTTON_STROKE,
                None,
                false,
                app.resolve_pane_page(&path)
                    .map(|url| Message::Ui(Action::Open(url))),
            ));
        }
    }
    bar = bar.push(pane_icon_button(
        d,
        Icon::PaneHide,
        BUTTON_STROKE,
        None,
        false,
        app.layout_root(session)
            .filter(|root| root.kind == TerminalKind::Agent)
            .map(|_| Message::Hide(pane)),
    ));
    let close = id.filter(|_| !pending).map(|id| {
        if web {
            Message::Ui(Action::CloseWebPane(session, id.to_owned()))
        } else {
            Message::Ui(Action::Overlay(Overlay::StopPane {
                ended: meta.is_some_and(|m| m.exit_code.is_some()),
                session,
                id: id.to_owned(),
                title: meta
                    .map(|m| m.title.clone())
                    .unwrap_or_else(|| id.to_owned()),
            }))
        }
    });
    bar = bar.push(pane_icon_button(
        d,
        Icon::PaneClose,
        CLOSE_STROKE,
        None,
        true,
        close,
    ));
    let line_color = d.color("line");
    let head: Element<'a, Message> = container(
        container(bar)
            .padding(iced::Padding {
                top: 0.0,
                right: 3.0,
                bottom: 0.0,
                left: 2.0,
            })
            .height(HEAD_PX - if collapsed { 0.0 } else { 1.0 })
            .width(Fill)
            .align_y(iced::Center)
            .style(move |_| d.surface("panel")),
    )
    .height(HEAD_PX)
    .width(Fill)
    .padding(iced::Padding {
        bottom: if collapsed { 0.0 } else { 1.0 },
        ..Default::default()
    })
    .style(move |_| {
        let panel = d.color("panel");
        container::Style {
            background: Some(if collapsed { panel } else { line_color }.into()),
            ..Default::default()
        }
    })
    .into();
    match (view.terminal(), id) {
        (Some(terminal), _) => super::controls::on_right_press(head, move |point| {
            Message::Ui(Action::Overlay(Overlay::TerminalMenu(terminal, point)))
        }),
        (None, Some(id)) => {
            let id = id.to_owned();
            super::controls::on_right_press(head, move |point| {
                Message::Ui(Action::Overlay(Overlay::PaneMenu {
                    id: id.clone(),
                    pane,
                    point,
                }))
            })
        }
        (None, None) => head,
    }
}

/// `.ap-btn` and `.ap-glyph`: 20px, radius 2, `--panel-2` while hovered.
fn pane_button(
    _on: Option<Color>,
) -> impl Fn(&iced::Theme, iced::widget::button::Status) -> iced::widget::button::Style {
    move |theme, status| {
        let d = Design::of(theme);
        iced::widget::button::Style {
            background: matches!(
                status,
                iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
            )
            .then(|| d.color("panel-2").into()),
            border: Border {
                radius: 2.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

fn pane_icon_button<'a>(
    d: Design,
    icon: Icon,
    stroke: f32,
    on: Option<Color>,
    close: bool,
    message: Option<Message>,
) -> Element<'a, Message> {
    let idle = on.unwrap_or_else(|| d.color("muted"));
    let hover = if close {
        d.color("red")
    } else {
        on.unwrap_or_else(|| d.color("bright"))
    };
    button(icon_face(
        icon,
        BUTTON_ICON_PX,
        BUTTON_PX,
        stroke,
        idle,
        hover,
    ))
    .width(BUTTON_PX)
    .height(BUTTON_PX)
    .padding(0)
    .style(pane_button(on))
    .on_press_maybe(message)
    .into()
}

/// `.ap-agent-head`: the agent's header, shown over its terminal on hover.
fn grip<'a>(d: Design, title: String, kind: &'static str) -> Element<'a, Message> {
    let line_color = d.color("line");
    container(
        container(
            row![
                container(
                    txt(d, ">_", 10.0)
                        .line_height(line(10.0, HEAD_PX))
                        .color(d.color("blue"))
                )
                .width(20)
                .align_x(iced::Center),
                txt(d, title, 11.0)
                    .line_height(line(11.0, HEAD_PX))
                    .wrapping(Wrapping::None)
                    .color(d.color("bright"))
                    .width(Fill),
                container(
                    txt(d, kind, 10.0)
                        .line_height(line(10.0, HEAD_PX))
                        .color(d.color("muted"))
                )
                .padding(iced::Padding {
                    right: 2.0,
                    ..Default::default()
                }),
            ]
            .spacing(HEAD_GAP)
            .align_y(iced::Center),
        )
        .padding(iced::Padding {
            top: 0.0,
            right: 3.0,
            bottom: 0.0,
            left: 2.0,
        })
        .height(HEAD_PX - 1.0)
        .width(Fill)
        .align_y(iced::Center)
        .style(move |_| d.surface("panel")),
    )
    .padding(iced::Padding {
        bottom: 1.0,
        ..Default::default()
    })
    .height(HEAD_PX)
    .width(Fill)
    .style(move |_| container::Style {
        background: Some(line_color.into()),
        shadow: iced::Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.25),
            offset: iced::Vector::new(0.0, 1.0),
            blur_radius: 12.0,
        },
        ..Default::default()
    })
    .into()
}

/// `.pane-drag-ghost.ap-move-ghost`, the label that follows a moving pane.
fn ghost<'a>(d: Design, title: String) -> Element<'a, Message> {
    const GHOST_OPACITY: f32 = 0.9;
    let fade = |c: Color| Color {
        a: c.a * GHOST_OPACITY,
        ..c
    };
    container(
        row![
            txt(d, ">_", 10.0).color(fade(d.color("blue"))),
            txt(d, title, 12.0)
                .wrapping(Wrapping::None)
                .color(fade(d.color("bright"))),
        ]
        .spacing(7)
        .align_y(iced::Center),
    )
    .max_width(220)
    .padding(design::inside_border([5, 10], 1.0))
    .style(move |_| container::Style {
        background: Some(fade(design::mix(d.color("panel-2"), 92.0)).into()),
        border: Border {
            color: fade(design::over(
                design::mix(d.color("bright"), 18.0),
                design::mix(d.color("panel-2"), 92.0),
            )),
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: d.shadow("shadow-sm"),
        ..Default::default()
    })
    .into()
}

#[allow(clippy::too_many_arguments)]
fn body<'a>(
    app: &'a App,
    work: &'a Workspace,
    session: u64,
    pane: Pane,
    view: &PaneView,
    meta: Option<&Meta>,
    root: bool,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let wait = || -> Element<'a, Message> {
        container(txt(d, "starting…", 11.0).color(d.color("muted")))
            .center(Fill)
            .into()
    };
    match view {
        PaneView::Terminal(id) => {
            let Some(slot) = app.slots.get(id) else {
                return wait();
            };
            let ime_enabled = app.ui.route == Route::Sessions
                && app.ui.overlay.is_none()
                && !app.ui.control_focus
                && work.panes.maximized().unwrap_or(work.focused) == pane;
            slot.focused.store(
                ime_enabled && app.ui.window_focused,
                std::sync::atomic::Ordering::Relaxed,
            );
            let terminal = crate::terminal_widget::view(
                slot.clone(),
                app.font,
                ime_enabled,
                super::terminal_theme::background(app.shown_terminal_theme()),
                app.window_settling(),
            );
            let terminal: Element<'a, Message> = if slot.size_prompt() {
                iced::widget::stack![terminal, size_prompt(d, *id)].into()
            } else {
                terminal
            };
            let drop_target = app.layout_root(session).map(|terminal| terminal.id) == Some(*id);
            let terminal: Element<'a, Message> = if drop_target {
                let mut layers = iced::widget::stack![terminal];
                #[cfg(not(target_arch = "wasm32"))]
                {
                    layers = layers.push(super::drag_pointer::Area);
                }
                if let Some(drop) =
                    super::file_drop::overlay(d, app.ui.file_drop.state_for(session))
                {
                    layers = layers.push(drop);
                }
                layers.into()
            } else {
                terminal
            };
            if root {
                terminal
            } else {
                container(terminal)
                    .padding(TERMINAL_HOST_PADDING)
                    .width(Fill)
                    .height(Fill)
                    .into()
            }
        }
        PaneView::Ended(id) => ended_output(app, session, id, meta),
        PaneView::Browser(id) => super::shell::browser_viewport(app, session, id),
        PaneView::Page(id) => {
            let page = app
                .data
                .layouts
                .get(&session)
                .and_then(|layout| pane_layout::page(&layout.json, id));
            let (title, path) = page.unwrap_or_else(|| (id.clone(), None));
            let url = path.as_deref().and_then(|path| app.resolve_pane_page(path));
            match url {
                #[cfg(target_arch = "wasm32")]
                Some(url) => crate::page_pane::view(url, title),
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                Some(url) => {
                    let _ = title;
                    crate::page_pane::view(
                        url,
                        app.native_pages_visible()
                            && work.panes.maximized().is_none_or(|zoom| zoom == pane),
                    )
                }
                #[cfg(not(any(target_arch = "wasm32", target_os = "macos", target_os = "linux")))]
                Some(url) => {
                    let _ = title;
                    container(super::shell::plain(d, "Open page", Action::Open(url)))
                        .center(Fill)
                        .into()
                }
                None => wait(),
            }
        }
        PaneView::Collapsed(_) | PaneView::Pending(_) => wait(),
    }
}

/// `EndedOutput`: the program's last output with its exit status appended.
fn ended_output<'a>(
    app: &'a App,
    session: u64,
    id: &str,
    meta: Option<&Meta>,
) -> Element<'a, Message> {
    let d = app.ui.design;
    let key = app
        .data
        .layouts
        .get(&session)
        .and_then(|layout| pane_layout::ended_output(&layout.json, session, id));
    let output = key
        .as_ref()
        .and_then(|key| app.ui.pane_output.get(key))
        .and_then(|output| output.as_ref().ok())
        .map(|text| text.trim_end().to_owned())
        .unwrap_or_default();
    let code = meta.and_then(|m| m.exit_code).unwrap_or_default();
    let status: text::Span<'_, ()> = text::Span::new(format!("\n[exited with status {code}]"))
        .color(d.color(if code == 0 { "muted" } else { "red" }));
    let body = iced::widget::rich_text([text::Span::new(output).color(d.color("text")), status])
        .size(12.0)
        .font(design::MONO)
        .line_height(LineHeight::Relative(1.45));
    scrollable(container(body).padding([6, 8]).width(Fill))
        .anchor_bottom()
        .width(Fill)
        .height(Fill)
        .into()
}

/// The offer to take a terminal's size back from another viewer, over the top
/// of the pane so showing it does not change the size the pane fits.
fn size_prompt<'a>(d: super::design::Design, id: u64) -> Element<'a, Message> {
    let banner = container(
        iced::widget::row![
            super::shell::txt(
                d,
                "This terminal is sized for another view. Resize it to fit this window?",
                SIZE_PROMPT_TEXT,
            )
            .color(d.color("text")),
            super::shell::btn(d, "Update", Some(Message::TakeTerminalSize(id, true)), true),
            super::shell::btn(
                d,
                "Dismiss",
                Some(Message::TakeTerminalSize(id, false)),
                false
            ),
        ]
        .spacing(SIZE_PROMPT_GAP)
        .align_y(iced::Center)
        .wrap()
        .vertical_spacing(SIZE_PROMPT_GAP),
    )
    .padding(SIZE_PROMPT_PADDING)
    .style(move |_| iced::widget::container::Style {
        background: Some(d.color("panel").into()),
        border: iced::Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-block").into(),
        },
        ..Default::default()
    });
    container(banner)
        .padding(SIZE_PROMPT_INSET)
        .width(Fill)
        .align_x(iced::Center)
        .into()
}

const SIZE_PROMPT_TEXT: f32 = 12.0;
const SIZE_PROMPT_GAP: f32 = 10.0;
const SIZE_PROMPT_PADDING: [f32; 2] = [8.0, 12.0];
const SIZE_PROMPT_INSET: f32 = 10.0;
