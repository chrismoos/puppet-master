use crate::{backend, geometry::Fit, gpu, Message};
use iced::advanced::{input_method, InputMethod};
use iced::advanced::{
    layout, mouse, renderer,
    widget::{tree, Tree},
    Clipboard, Layout, Shell, Widget,
};
use iced::{Element, Event, Fill, Length, Pixels, Rectangle, Renderer, Size, Theme};
use std::sync::Arc;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = pmClientTerminalIme, js_name = setTarget)]
    pub fn set_browser_ime_target(owner: &str);
    #[wasm_bindgen(js_namespace = pmClientTerminalIme)]
    fn position(owner: &str, x: f32, y: f32, height: f32, font: f32);
}

#[cfg(target_arch = "wasm32")]
pub fn browser_ime_owner(slot: &backend::Slot) -> String {
    format!("{}:{}:{}", slot.epoch, slot.id, slot.generation)
}

/// `.ghostty-scrollbar-thumb` opacity and corner radius.
/// The veil over a terminal waiting for the remote grid to match its pane.
const CURTAIN_ALPHA: f32 = 0.55;
const CURTAIN_LABEL: &str = "Updating…";
const CURTAIN_TEXT_SIZE: f32 = 13.0;
/// The label sits on a darker pill so it reads over any terminal colors.
const CURTAIN_PILL: Size = Size::new(112.0, 28.0);
const CURTAIN_PILL_ALPHA: f32 = 0.6;
const SCROLLBAR_THUMB_OPACITY: f32 = 0.65;
const SCROLLBAR_THUMB_RADIUS: f32 = 3.0;
/// Redraw interval while the scrollbar fades out.
const FADE_FRAME_MS: i64 = 16;

/// `.terminal-pm-link-hint`: 11px/1.35 system sans, offset from the pointer.
const HINT_SIZE: f32 = 11.0;
const HINT_LINE: f32 = 1.35;
const HINT_PADDING: [f32; 2] = [5.0, 8.0];
const HINT_OFFSET: (f32, f32) = (10.0, 14.0);
const HINT_MAX_WIDTH: f32 = 420.0;
const HINT_MARGIN: f32 = 16.0;

/// The hint's wording, as the dashboard writes it.
pub fn link_hint_text(href: &str, tracking: bool) -> String {
    if tracking {
        format!(
            "Shift-click (Option-click on macOS) to open {href} while terminal mouse tracking is active"
        )
    } else {
        format!("Click to open {href} (Command-click, Ctrl-click, and Shift-click also work)")
    }
}

impl Terminal<'_> {
    fn draw_link_hint(&self, renderer: &mut Renderer, theme: &Theme, bounds: Rectangle) {
        use iced::advanced::text::{self, Paragraph as _, Renderer as _};
        use iced::advanced::Renderer as _;
        let Some(hint) = self.slot.link_hint.lock().unwrap().clone() else {
            return;
        };
        let d = crate::ui::design::Design::of(theme);
        let max_text = HINT_MAX_WIDTH.min(bounds.width - HINT_MARGIN) - HINT_PADDING[1] * 2.0 - 2.0;
        let content = link_hint_text(&hint.href, hint.tracking);
        let spec = text::Text {
            content: content.clone(),
            bounds: Size::new(max_text.max(1.0), f32::INFINITY),
            size: Pixels(HINT_SIZE),
            line_height: text::LineHeight::Relative(HINT_LINE),
            font: crate::ui::design::system_ui(),
            align_x: text::Alignment::Left,
            align_y: iced::alignment::Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::WordOrGlyph,
        };
        let size =
            <Renderer as text::Renderer>::Paragraph::with_text(spec.with_content(content.as_str()))
                .min_bounds();
        let natural = <Renderer as text::Renderer>::Paragraph::with_text(text::Text {
            bounds: Size::INFINITE,
            ..spec.with_content(content.as_str())
        })
        .min_bounds()
        .width;
        let text_width = if natural > max_text {
            max_text
        } else {
            size.width
        };
        let card = Rectangle {
            x: bounds.x + hint.at.x + HINT_OFFSET.0,
            y: bounds.y + hint.at.y + HINT_OFFSET.1,
            width: text_width + HINT_PADDING[1] * 2.0 + 2.0,
            height: size.height + HINT_PADDING[0] * 2.0 + 2.0,
        };
        renderer.with_layer(card.expand(1.0), |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: card,
                    border: iced::Border {
                        color: d.color("line"),
                        width: 1.0,
                        radius: d.px("radius-menu").into(),
                    },
                    ..Default::default()
                },
                d.color("panel-2"),
            );
            renderer.fill_text(
                text::Text {
                    bounds: Size::new(text_width + 1.0, size.height + 1.0),
                    ..spec
                },
                iced::Point::new(
                    card.x + 1.0 + HINT_PADDING[1],
                    card.y + 1.0 + HINT_PADDING[0],
                ),
                d.color("bright"),
                card,
            );
        });
    }

    /// Veils the terminal while the remote grid has yet to match the pane's,
    /// so a frame laid out for the old size reads as in progress.
    fn draw_size_curtain(&self, renderer: &mut Renderer, bounds: Rectangle) {
        let since = self
            .slot
            .size_pending_since_ms
            .load(std::sync::atomic::Ordering::Relaxed);
        let matched = self
            .slot
            .size_matched
            .load(std::sync::atomic::Ordering::Relaxed);
        if !crate::slot::size_curtain(since, crate::ui::state::now(), matched) {
            return;
        }
        self.draw_curtain(renderer, bounds);
    }

    fn draw_curtain(&self, renderer: &mut Renderer, bounds: Rectangle) {
        use iced::advanced::text::{self, Renderer as _};
        use iced::advanced::Renderer as _;
        let center = bounds.center();
        let pill = Rectangle {
            x: center.x - CURTAIN_PILL.width / 2.0,
            y: center.y - CURTAIN_PILL.height / 2.0,
            width: CURTAIN_PILL.width,
            height: CURTAIN_PILL.height,
        };
        renderer.with_layer(bounds, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    ..Default::default()
                },
                iced::Color::BLACK.scale_alpha(CURTAIN_ALPHA),
            );
            renderer.fill_quad(
                renderer::Quad {
                    bounds: pill,
                    border: iced::Border {
                        radius: (CURTAIN_PILL.height / 2.0).into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                iced::Color::BLACK.scale_alpha(CURTAIN_PILL_ALPHA),
            );
            renderer.fill_text(
                text::Text {
                    content: CURTAIN_LABEL.to_owned(),
                    bounds: bounds.size(),
                    size: Pixels(CURTAIN_TEXT_SIZE),
                    line_height: text::LineHeight::default(),
                    font: crate::ui::design::system_ui(),
                    align_x: text::Alignment::Center,
                    align_y: iced::alignment::Vertical::Center,
                    shaping: text::Shaping::Advanced,
                    wrapping: text::Wrapping::None,
                },
                center,
                iced::Color::WHITE,
                bounds,
            );
        });
    }

    fn draw_scrollbar(&self, renderer: &mut Renderer, bounds: Rectangle) {
        use iced::advanced::Renderer as _;
        let opacity = self.slot.scrollbar_opacity(crate::ui::state::now());
        if opacity <= 0.0 {
            return;
        }
        let Some(fit) = *self.slot.fit.lock().unwrap() else {
            return;
        };
        let Some(foreground) = self
            .slot
            .frame
            .lock()
            .unwrap()
            .as_ref()
            .map(|f| f.foreground)
        else {
            return;
        };
        let Some((_, thumb)) = self
            .slot
            .with_vt(|vt| vt.scrollbar())
            .flatten()
            .and_then(|bar| {
                gpu::scrollbar_geometry(bar, fit.width as f32, fit.height as f32, fit.scale)
            })
        else {
            return;
        };
        let rect = Rectangle {
            x: bounds.x + thumb[0] / fit.scale,
            y: bounds.y + thumb[1] / fit.scale,
            width: thumb[2] / fit.scale,
            height: thumb[3] / fit.scale,
        };
        renderer.with_layer(bounds, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: rect,
                    border: iced::Border {
                        radius: SCROLLBAR_THUMB_RADIUS.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                iced::Color::from_rgba8(
                    foreground.r,
                    foreground.g,
                    foreground.b,
                    SCROLLBAR_THUMB_OPACITY * opacity,
                ),
            );
        });
    }
}

struct Terminal<'a> {
    shader: Element<'a, Message>,
    slot: Arc<backend::Slot>,
    enabled: bool,
    font_points: f32,
    background: iced::Color,
    /// The window is still reaching the size a launch restores, so any frame
    /// would be laid out for a size about to change.
    settling: bool,
}

#[derive(Default)]
struct Composition {
    terminal: (u64, u64),
    preedit: Option<input_method::Preedit>,
}

impl Widget<Message, Theme, Renderer> for Terminal<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Composition>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Composition::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.shader)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.shader));
        let state = tree.state.downcast_mut::<Composition>();
        let terminal = (self.slot.id, self.slot.generation);
        if !self.enabled || state.terminal != terminal {
            state.preedit = None;
            state.terminal = terminal;
        }
    }

    fn size(&self) -> Size<Length> {
        self.shader.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.shader
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        #[cfg(target_arch = "wasm32")]
        if self.enabled && !self.slot.input_blocked() {
            let fit = *self.slot.fit.lock().unwrap();
            let caret = self
                .slot
                .frame
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|frame| frame.cursor);
            if let Some(fit) = fit {
                let (col, row) = caret.map_or((0, 0), |caret| (caret.x, caret.y));
                let rect = ime_cursor(layout.bounds(), fit, col, row);
                position(
                    &browser_ime_owner(&self.slot),
                    rect.x,
                    rect.y,
                    rect.height,
                    self.font_points,
                );
            }
        }
        // The terminal skips a frame whose grid no longer fits the pane, so its
        // own background fills the pane until one that fits arrives. Before
        // its first frame, such as just after launch, the theme's does.
        let background =
            self.slot
                .frame
                .lock()
                .unwrap()
                .as_ref()
                .map_or(self.background, |frame| {
                    iced::Color::from_rgb8(
                        frame.background.r,
                        frame.background.g,
                        frame.background.b,
                    )
                });
        {
            use iced::advanced::Renderer as _;
            renderer.fill_quad(
                renderer::Quad {
                    bounds: layout.bounds(),
                    ..Default::default()
                },
                if self.settling {
                    self.background
                } else {
                    background
                },
            );
        }
        if self.settling {
            self.draw_curtain(renderer, layout.bounds());
            return;
        }
        self.shader.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        self.draw_scrollbar(renderer, layout.bounds());
        self.draw_link_hint(renderer, theme, layout.bounds());
        self.draw_size_curtain(renderer, layout.bounds());
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.shader.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Event::Window(iced::window::Event::RedrawRequested(_)) = event {
            let revealed = self
                .slot
                .scrollbar_revealed_ms
                .load(std::sync::atomic::Ordering::Relaxed);
            let now = crate::ui::state::now();
            let hide_at = revealed + crate::slot::SCROLLBAR_IDLE_MS;
            let blinking = self.slot.focused.load(std::sync::atomic::Ordering::Relaxed)
                && self
                    .slot
                    .frame
                    .lock()
                    .unwrap()
                    .as_ref()
                    .and_then(|frame| frame.cursor)
                    .is_some_and(|cursor| cursor.blinking);
            if blinking {
                let toggle = self
                    .slot
                    .cursor_toggle_ms
                    .load(std::sync::atomic::Ordering::Relaxed);
                shell.request_redraw_at(
                    iced::time::Instant::now()
                        + std::time::Duration::from_millis((toggle - now).max(1) as u64),
                );
            }
            let pending = self.slot.track_size_pending(now);
            for at in [
                pending + crate::slot::SIZE_CURTAIN_DELAY_MS,
                pending + crate::slot::SIZE_CURTAIN_GIVE_UP_MS,
            ] {
                if pending != 0 && at > now {
                    shell.request_redraw_at(
                        iced::time::Instant::now()
                            + std::time::Duration::from_millis((at - now) as u64),
                    );
                    break;
                }
            }
            let held = self
                .slot
                .held_since_ms
                .load(std::sync::atomic::Ordering::Relaxed);
            if held != 0 {
                shell.request_redraw_at(
                    iced::time::Instant::now()
                        + std::time::Duration::from_millis(
                            (held + crate::slot::PRESENT_WAIT_MS - now).max(1) as u64,
                        ),
                );
            }
            if revealed != 0 && now < hide_at + crate::slot::SCROLLBAR_FADE_MS {
                let wait = if now < hide_at {
                    hide_at - now
                } else {
                    FADE_FRAME_MS
                };
                shell.request_redraw_at(
                    iced::time::Instant::now()
                        + std::time::Duration::from_millis(wait.max(1) as u64),
                );
            }
        }
        let state = tree.state.downcast_mut::<Composition>();
        if self.enabled && !self.slot.input_blocked() {
            match event {
                Event::InputMethod(event) => {
                    match event {
                        input_method::Event::Preedit(content, selection) => {
                            state.preedit = (!content.is_empty()).then(|| input_method::Preedit {
                                content: content.clone(),
                                selection: selection.clone(),
                                text_size: Some(Pixels(self.font_points)),
                            });
                        }
                        input_method::Event::Commit(content) => {
                            state.preedit = None;
                            if !content.is_empty() {
                                self.slot
                                    .enqueue_input(backend::Input::Text(content.clone()));
                            }
                        }
                        input_method::Event::Closed => state.preedit = None,
                        input_method::Event::Opened => {}
                    }
                    shell.capture_event();
                    shell.request_redraw();
                    return;
                }
                Event::Window(iced::window::Event::Unfocused) => state.preedit = None,
                Event::Window(iced::window::Event::RedrawRequested(_)) => {
                    let fit = *self.slot.fit.lock().unwrap();
                    let caret = self
                        .slot
                        .frame
                        .lock()
                        .unwrap()
                        .as_ref()
                        .and_then(|frame| frame.cursor);
                    if let Some(fit) = fit {
                        let (col, row) = caret.map_or((0, 0), |caret| (caret.x, caret.y));
                        shell.request_input_method(&InputMethod::Enabled {
                            cursor: ime_cursor(layout.bounds(), fit, col, row),
                            purpose: input_method::Purpose::Terminal,
                            preedit: state.preedit.as_ref().map(input_method::Preedit::as_ref),
                        });
                    }
                }
                _ => {}
            }
        } else {
            state.preedit = None;
        }
        self.shader.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }
}

fn ime_cursor(bounds: Rectangle, fit: Fit, col: u16, row: u16) -> Rectangle {
    Rectangle {
        x: bounds.x + (fit.padding + f32::from(col.min(fit.cols - 1)) * fit.cell_width) / fit.scale,
        y: bounds.y
            + (fit.padding + f32::from(row.min(fit.rows - 1)) * fit.cell_height) / fit.scale,
        width: fit.cell_width / fit.scale,
        height: fit.cell_height / fit.scale,
    }
}

pub fn view(
    slot: Arc<backend::Slot>,
    font_points: f32,
    enabled: bool,
    background: iced::Color,
    settling: bool,
) -> Element<'static, Message> {
    let shader = iced::widget::shader(gpu::Terminal {
        slot: slot.clone(),
        font_points,
    })
    .width(Fill)
    .height(Fill)
    .into();
    Element::new(Terminal {
        shader,
        slot,
        enabled,
        font_points,
        background,
        settling,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_hint_names_the_dashboard_gestures_for_each_mouse_mode() {
        assert_eq!(
            link_hint_text("https://example.test/a", false),
            "Click to open https://example.test/a (Command-click, Ctrl-click, and Shift-click also work)"
        );
        assert_eq!(
            link_hint_text("pm:session/4", true),
            "Shift-click (Option-click on macOS) to open pm:session/4 while terminal mouse tracking is active"
        );
    }

    #[test]
    fn ime_candidate_anchor_uses_logical_coordinates_at_terminal_scale() {
        let bounds = Rectangle {
            x: 50.0,
            y: 40.0,
            width: 300.0,
            height: 150.0,
        };
        let fit = Fit::measured(bounds, 2.0, 16.0, 36.0, 13.0).unwrap();
        assert_eq!(
            ime_cursor(bounds, fit, 3, 2),
            Rectangle {
                x: 78.0,
                y: 80.0,
                width: 8.0,
                height: 18.0,
            }
        );
    }
}
