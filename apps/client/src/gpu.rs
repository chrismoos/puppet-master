use crate::{
    backend::{Event as BackendEvent, Slot},
    geometry::Fit,
    Message,
};
use iced::wgpu;
use iced::widget::shader::{self, Viewport};
use iced::{keyboard, mouse, Event, Rectangle};
use pm_native_terminal::{
    pointer::{LinkRange, MouseAction, MouseButton, MouseGeometry},
    renderer::Renderer,
    vt::Frame,
};
use std::collections::HashMap;
use std::sync::{atomic::Ordering, Arc, Mutex};

#[derive(Clone)]
pub struct Terminal {
    pub slot: Arc<Slot>,
    pub font_points: f32,
}

#[derive(Default)]
pub struct Pointer {
    terminal: (u64, u64),
    drag: Option<(u16, u32)>,
    anchor: Option<(u16, u32)>,
    scrollbar_drag: Option<f32>,
    wheel_remainder: f32,
    click: Option<iced::advanced::mouse::Click>,
    pending_link: Option<LinkPress>,
    modifiers: keyboard::Modifiers,
    hovering: bool,
    /// The button a tracking program has seen pressed, reported with motion.
    held: Option<MouseButton>,
    /// The last motion report sent, so a move within one cell is not repeated.
    last_motion: Vec<u8>,
}

impl Pointer {
    fn clear_transient(&mut self) -> bool {
        let had = !self.modifiers.is_empty()
            || self.pending_link.is_some()
            || self.drag.is_some()
            || self.scrollbar_drag.is_some()
            || self.held.is_some()
            || self.hovering;
        self.modifiers = keyboard::Modifiers::empty();
        self.pending_link = None;
        self.drag = None;
        self.scrollbar_drag = None;
        self.held = None;
        self.hovering = false;
        self.last_motion.clear();
        had
    }
}

struct LinkPress {
    href: String,
    origin: iced::Point,
}

impl LinkPress {
    fn near(&self, point: iced::Point) -> bool {
        const DRAG_THRESHOLD: f32 = 4.0;
        self.origin.distance(point) <= DRAG_THRESHOLD
    }

    fn completes(&self, point: iced::Point, hit: Option<&str>) -> bool {
        self.near(point) && hit == Some(self.href.as_str())
    }
}

/// Rows a wheel notch scrolls the scrollback.
const ROWS_PER_WHEEL_LINE: f32 = 3.0;
/// Wheel reports a notch sends a program tracking the mouse, which scrolls
/// by its own step per report.
const REPORTS_PER_WHEEL_LINE: f32 = 1.0;

/// The most wheel reports one scroll event sends a program tracking the
/// mouse, so a single flung trackpad event cannot flood it.
const MAX_WHEEL_REPORTS: u64 = 12;

impl Pointer {
    /// Whole rows `delta` scrolls, carrying the fraction to the next event so
    /// a trackpad's many small events add up instead of each moving a row.
    fn wheel_rows(&mut self, delta: &mouse::ScrollDelta, cell_height: f32) -> i64 {
        self.wheel_rows_per_line(delta, cell_height, ROWS_PER_WHEEL_LINE)
    }

    fn wheel_rows_per_line(
        &mut self,
        delta: &mouse::ScrollDelta,
        cell_height: f32,
        rows_per_line: f32,
    ) -> i64 {
        let rows = match delta {
            mouse::ScrollDelta::Lines { y, .. } => *y * rows_per_line,
            mouse::ScrollDelta::Pixels { y, .. } => *y / cell_height,
        };
        if !rows.is_finite() {
            return 0;
        }
        let total = self.wheel_remainder + rows;
        let whole = total.trunc();
        self.wheel_remainder = total.fract();
        whole as i64
    }

    fn select(
        &mut self,
        vt: &mut pm_native_terminal::vt::Vt,
        (x, y): (u16, u16),
        kind: iced::advanced::mouse::click::Kind,
    ) {
        use iced::advanced::mouse::click::Kind;
        self.drag = None;
        if let Some(anchor) = self.anchor.filter(|_| self.modifiers.shift()) {
            vt.select_screen(anchor, vt.screen_point(x, y));
            self.drag = Some(anchor);
            return;
        }
        match kind {
            Kind::Single => {
                vt.clear_selection();
                let here = vt.screen_point(x, y);
                self.anchor = Some(here);
                self.drag = Some(here);
            }
            Kind::Double => {
                vt.select_word(x, y);
            }
            Kind::Triple => {
                vt.select_line(x, y);
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod selection_tests {
    use super::*;
    use iced::advanced::mouse::click::Kind;
    use pm_native_terminal::vt::Vt;

    #[test]
    fn small_trackpad_events_add_up_before_a_tracking_program_gets_a_report() {
        let mut pointer = Pointer::default();
        let pixel = |y| mouse::ScrollDelta::Pixels { x: 0.0, y };
        let reports: i64 = (0..10)
            .map(|_| pointer.wheel_rows_per_line(&pixel(2.0), 20.0, REPORTS_PER_WHEEL_LINE))
            .sum();
        assert_eq!(
            reports, 1,
            "twenty pixels is one row, not one report per event"
        );
        let notch = mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 };
        assert_eq!(
            pointer.wheel_rows_per_line(&notch, 20.0, REPORTS_PER_WHEEL_LINE),
            1
        );
    }

    #[test]
    fn fractional_pixel_deltas_accumulate_and_reverse_without_losing_distance() {
        let mut pointer = Pointer::default();
        let pixel = |y| mouse::ScrollDelta::Pixels { x: 0.0, y };
        assert_eq!(pointer.wheel_rows(&pixel(5.0), 20.0), 0);
        assert_eq!(pointer.wheel_rows(&pixel(5.0), 20.0), 0);
        assert_eq!(pointer.wheel_rows(&pixel(-5.0), 20.0), 0);
        assert_eq!(pointer.wheel_rows(&pixel(15.0), 20.0), 1);
        for _ in 0..3 {
            assert_eq!(pointer.wheel_rows(&pixel(-5.0), 20.0), 0);
        }
        assert_eq!(pointer.wheel_rows(&pixel(-5.0), 20.0), -1);
        assert_eq!(
            pointer.wheel_rows(&mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 }, 20.0),
            3
        );
    }

    #[test]
    fn the_cursor_is_a_hand_on_links_and_an_arrow_for_tracking_programs() {
        assert_eq!(grid_interaction(true, false), mouse::Interaction::Pointer);
        assert_eq!(grid_interaction(true, true), mouse::Interaction::Pointer);
        assert_eq!(grid_interaction(false, true), mouse::Interaction::Idle);
        assert_eq!(grid_interaction(false, false), mouse::Interaction::Text);
    }

    #[test]
    fn browser_links_leave_an_unmodified_second_click_for_word_selection() {
        assert!(browser_opens_link(true, keyboard::Modifiers::empty()));
        assert!(!browser_opens_link(false, keyboard::Modifiers::empty()));
        assert!(browser_opens_link(false, keyboard::Modifiers::SHIFT));
    }

    #[test]
    fn opening_a_browser_link_requires_small_motion_and_the_same_url() {
        let origin = iced::Point::new(20.0, 30.0);
        let press = LinkPress {
            origin,
            href: "pm:session/4".into(),
        };
        assert!(press.completes(iced::Point::new(24.0, 30.0), Some("pm:session/4")));
        assert!(!press.completes(iced::Point::new(24.1, 30.0), Some("pm:session/4")));
        assert!(!press.completes(origin, Some("pm:session/5")));
        assert!(!press.completes(origin, None));
    }

    #[test]
    fn link_hits_use_the_live_grid_without_clamping_into_padding() {
        let fit = Fit::measured(
            Rectangle::with_size(iced::Size::new(100.0, 60.0)),
            2.0,
            16.0,
            36.0,
            13.0,
        )
        .unwrap();
        assert_eq!(link_cell(fit, (fit.padding - 1.0, fit.padding)), None);
        assert_eq!(link_cell(fit, (fit.padding, fit.padding - 1.0)), None);
        assert_eq!(
            link_cell(fit, (fit.padding + fit.cell_width, fit.padding)),
            Some((1, 0))
        );
        assert_eq!(
            link_cell(
                fit,
                (
                    fit.padding + f32::from(fit.cols) * fit.cell_width,
                    fit.padding
                )
            ),
            None
        );
        assert_eq!(
            link_cell(
                fit,
                (
                    fit.padding,
                    fit.padding + f32::from(fit.rows) * fit.cell_height
                )
            ),
            None
        );
    }

    #[test]
    fn the_scrollbar_matches_the_dashboard_track_and_thumb() {
        let bar = pm_native_terminal::pointer::Scrollbar {
            total: 80,
            offset: 0,
            len: 40,
        };
        let (track, thumb) = scrollbar_geometry(bar, 976.0, 722.0, 1.0).unwrap();
        assert_eq!(track, [965.0, 4.0, 10.0, 714.0]);
        assert_eq!(thumb, [966.0, 4.0, 8.0, 357.0]);
        let retina = scrollbar_geometry(bar, 1952.0, 1444.0, 2.0).unwrap();
        assert_eq!(retina.1[2], 16.0);
        let none = pm_native_terminal::pointer::Scrollbar {
            total: 40,
            offset: 0,
            len: 40,
        };
        assert!(scrollbar_geometry(none, 976.0, 722.0, 1.0).is_none());
    }

    #[test]
    fn pressing_the_track_centers_the_thumb_and_dragging_keeps_the_grip() {
        let track = [90.0, 4.0, 10.0, 100.0];
        let thumb = [91.0, 64.0, 8.0, 20.0];
        let grip = scrollbar_grip((95.0, 34.0), track, thumb).unwrap();
        assert_eq!(grip, 10.0);
        assert_eq!(scrollbar_offset(34.0, grip, track, thumb[3], 200), 50);
        assert_eq!(scrollbar_grip((95.0, 70.0), track, thumb), Some(6.0));
        assert_eq!(scrollbar_grip((89.0, 34.0), track, thumb), None);
        assert_eq!(scrollbar_offset(200.0, 10.0, track, 20.0, 200), 200);
    }

    #[test]
    fn the_cursor_blinks_after_quiet_intervals_and_output_holds_its_phase() {
        use crate::slot::blink;
        assert_eq!(blink(false, 0, 1_000, false, false), (true, 1_500));
        assert_eq!(blink(true, 1_500, 1_200, true, false), (true, 1_500));
        assert_eq!(blink(true, 1_500, 1_500, true, false), (false, 2_000));
        assert_eq!(blink(false, 2_000, 1_800, true, true), (false, 2_300));
    }

    #[test]
    fn the_scrollbar_holds_after_a_scroll_then_fades() {
        use crate::slot::scrollbar_opacity;
        assert_eq!(scrollbar_opacity(0, 5_000), 0.0);
        assert_eq!(scrollbar_opacity(1_000, 1_750), 1.0);
        assert_eq!(scrollbar_opacity(1_000, 1_830), 0.5);
        assert_eq!(scrollbar_opacity(1_000, 1_910), 0.0);
    }

    #[test]
    fn clicks_select_words_and_lines_and_shift_extends_the_anchor() {
        let mut vt = Vt::new(20, 2).unwrap();
        vt.write(b"hello world");
        let mut pointer = Pointer::default();
        pointer.select(&mut vt, (1, 0), Kind::Double);
        assert_eq!(vt.selected_text(), "hello");
        pointer.select(&mut vt, (1, 0), Kind::Triple);
        assert_eq!(vt.selected_text(), "hello world");
        pointer.select(&mut vt, (0, 0), Kind::Single);
        pointer.modifiers = keyboard::Modifiers::SHIFT;
        pointer.select(&mut vt, (4, 0), Kind::Single);
        assert_eq!(vt.selected_text(), "hello");
    }
}

/// Libghostty encodes mouse positions against whole-pixel cells. Cells follow
/// the fractional browser advance, so the pointer is mapped into an
/// equivalent grid of whole cells that reports the same column and row.
fn mouse_space(fit: Fit, position: (f32, f32)) -> (MouseGeometry, (f32, f32)) {
    let cell_width = fit.cell_width.ceil().max(1.0);
    let cell_height = fit.cell_height.ceil().max(1.0);
    let col = (position.0 - fit.padding) / fit.cell_width;
    let row = (position.1 - fit.padding) / fit.cell_height;
    let geometry = MouseGeometry {
        width: (fit.padding * 2.0 + f32::from(fit.cols) * cell_width) as u32,
        height: (fit.padding * 2.0 + f32::from(fit.rows) * cell_height) as u32,
        cell_width: cell_width as u32,
        cell_height: cell_height as u32,
        padding: fit.padding as u32,
    };
    (
        geometry,
        (
            fit.padding + col * cell_width,
            fit.padding + row * cell_height,
        ),
    )
}

fn browser_opens_link(single_click: bool, modifiers: keyboard::Modifiers) -> bool {
    single_click || !modifiers.is_empty()
}

/// The dashboard's cursor over the grid: a hand on a link, the arrow while a
/// tracking program receives the mouse, and the text beam otherwise.
fn grid_interaction(over_link: bool, reports_mouse: bool) -> mouse::Interaction {
    if over_link {
        mouse::Interaction::Pointer
    } else if reports_mouse {
        mouse::Interaction::Idle
    } else {
        mouse::Interaction::Text
    }
}

fn link_cell(fit: Fit, position: (f32, f32)) -> Option<(u16, u16)> {
    let col = (position.0 - fit.padding) / fit.cell_width;
    let row = (position.1 - fit.padding) / fit.cell_height;
    if (0.0..f32::from(fit.cols)).contains(&col) && (0.0..f32::from(fit.rows)).contains(&row) {
        Some((col as u16, row as u16))
    } else {
        None
    }
}

/// `.ghostty-scrollbar`: a 10px track 1px from the right edge, inset 4px
/// top and bottom, holding an 8px thumb at least 18px tall.
const SCROLLBAR_TRACK_RIGHT: f32 = 1.0;
const SCROLLBAR_TRACK_WIDTH: f32 = 10.0;
const SCROLLBAR_TRACK_INSET: f32 = 4.0;
const SCROLLBAR_THUMB_INSET: f32 = 1.0;
const SCROLLBAR_MIN_THUMB: f32 = 18.0;

/// The scrollbar's track and thumb as `[x, y, width, height]` in the
/// terminal's physical pixels, or `None` when there is nothing to scroll.
pub fn scrollbar_geometry(
    bar: pm_native_terminal::pointer::Scrollbar,
    width: f32,
    height: f32,
    scale: f32,
) -> Option<([f32; 4], [f32; 4])> {
    let total = bar.total;
    let len = bar.len.min(total);
    let max = total.saturating_sub(len);
    let track = [
        width - (SCROLLBAR_TRACK_RIGHT + SCROLLBAR_TRACK_WIDTH) * scale,
        SCROLLBAR_TRACK_INSET * scale,
        SCROLLBAR_TRACK_WIDTH * scale,
        height - SCROLLBAR_TRACK_INSET * 2.0 * scale,
    ];
    if track[3] <= 0.0 || len == 0 || max == 0 {
        return None;
    }
    let thumb_height = (track[3] * len as f32 / total as f32)
        .max(SCROLLBAR_MIN_THUMB * scale)
        .min(track[3]);
    let travel = (track[3] - thumb_height).max(0.0);
    let top = travel * bar.offset.min(max) as f32 / max as f32;
    Some((
        track,
        [
            track[0] + SCROLLBAR_THUMB_INSET * scale,
            track[1] + top,
            track[2] - SCROLLBAR_THUMB_INSET * 2.0 * scale,
            thumb_height,
        ],
    ))
}

fn scrollbar_offset(
    pointer_y: f32,
    grip: f32,
    track: [f32; 4],
    thumb_height: f32,
    max: u64,
) -> u64 {
    let travel = track[3] - thumb_height;
    if travel <= 0.0 {
        return 0;
    }
    (((pointer_y - track[1] - grip) / travel).clamp(0.0, 1.0) * max as f32).round() as u64
}

/// Where a press grabs the thumb, or `None` outside the track. A press on
/// the track centers the thumb under the pointer.
fn scrollbar_grip(position: (f32, f32), track: [f32; 4], thumb: [f32; 4]) -> Option<f32> {
    if !(track[0]..=track[0] + track[2]).contains(&position.0)
        || !(track[1]..=track[1] + track[3]).contains(&position.1)
    {
        return None;
    }
    Some(if (thumb[1]..=thumb[1] + thumb[3]).contains(&position.1) {
        position.1 - thumb[1]
    } else {
        thumb[3] / 2.0
    })
}

impl Terminal {
    fn hover_enabled(&self, state: &Pointer) -> bool {
        let hover_links = !self.reports_mouse(state.modifiers);
        state.terminal == (self.slot.id, self.slot.generation)
            && (state.drag.is_none() || state.pending_link.is_some())
            && state.scrollbar_drag.is_none()
            && hover_links
    }

    fn reports_mouse(&self, modifiers: keyboard::Modifiers) -> bool {
        let bypass = !modifiers.is_empty();
        !bypass
            && !self.slot.input_blocked()
            && self.slot.with_vt(|vt| vt.mouse_tracking()).unwrap_or(false)
    }

    fn link_hint(
        &self,
        state: &Pointer,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<crate::slot::LinkHint> {
        if !self.hover_enabled(state) {
            return None;
        }
        let point = cursor.position_in(bounds)?;
        let fit = (*self.slot.fit.lock().unwrap())?;
        let href = self.link_at(fit, (point.x * fit.scale, point.y * fit.scale))?;
        let tracking = self.slot.with_vt(|vt| vt.mouse_tracking()).unwrap_or(false);
        Some(crate::slot::LinkHint {
            href,
            at: point,
            tracking,
        })
    }

    fn link_at(&self, fit: Fit, position: (f32, f32)) -> Option<String> {
        let (x, y) = link_cell(fit, position)?;
        self.slot.with_vt(|vt| vt.link_at(x, y)).flatten()
    }

    fn scrollbar_gesture(
        &self,
        state: &mut Pointer,
        event: &mouse::Event,
        position: (f32, f32),
        fit: Fit,
    ) -> Option<shader::Action<Message>> {
        let drag = state.scrollbar_drag;
        if drag.is_some() && matches!(event, mouse::Event::ButtonReleased(mouse::Button::Left)) {
            state.scrollbar_drag = None;
            return Some(shader::Action::capture());
        }
        if !matches!(event, mouse::Event::ButtonPressed(mouse::Button::Left))
            && !(drag.is_some() && matches!(event, mouse::Event::CursorMoved { .. }))
        {
            return None;
        }
        if drag.is_none() && self.slot.scrollbar_opacity(crate::ui::state::now()) <= 0.0 {
            return None;
        }
        let (bar, (track, thumb)) = self
            .slot
            .with_vt(|vt| {
                let bar = vt.scrollbar()?;
                Some((
                    bar,
                    scrollbar_geometry(bar, fit.width as f32, fit.height as f32, fit.scale)?,
                ))
            })
            .flatten()?;
        let grip = drag.or_else(|| scrollbar_grip(position, track, thumb))?;
        self.slot.reveal_scrollbar();
        if drag.is_none() {
            state.scrollbar_drag = Some(grip);
            state.click = None;
        }
        let target = scrollbar_offset(
            position.1,
            grip,
            track,
            thumb[3],
            bar.total.saturating_sub(bar.len),
        );
        if target == bar.offset {
            return Some(shader::Action::capture());
        }
        self.slot.scroll_viewport(target < bar.offset, |_| target);
        Some(shader::Action::request_redraw().and_capture())
    }
}

impl shader::Program<Message> for Terminal {
    type State = Pointer;
    type Primitive = Primitive;
    fn draw(&self, state: &Pointer, cursor: mouse::Cursor, bounds: Rectangle) -> Primitive {
        // Output and modifiers change what is under a still pointer, so the
        // hint follows each frame rather than only pointer motion.
        *self.slot.link_hint.lock().unwrap() = self.link_hint(state, bounds, cursor);
        Primitive {
            slot: self.slot.clone(),
            bounds,
            font_points: self.font_points,
            hover: self
                .hover_enabled(state)
                .then(|| cursor.position_in(bounds))
                .flatten(),
        }
    }
    fn mouse_interaction(
        &self,
        state: &Pointer,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if !cursor.is_over(bounds) {
            return mouse::Interaction::default();
        }
        grid_interaction(
            self.link_hint(state, bounds, cursor).is_some(),
            self.reports_mouse(state.modifiers),
        )
    }
    fn update(
        &self,
        state: &mut Pointer,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<shader::Action<Message>> {
        let terminal = (self.slot.id, self.slot.generation);
        if state.terminal != terminal {
            *state = Pointer {
                terminal,
                ..Default::default()
            };
        }
        if matches!(event, Event::Window(iced::window::Event::Unfocused)) {
            let had_hint = self.slot.link_hint.lock().unwrap().take().is_some();
            return (state.clear_transient() || had_hint).then(shader::Action::request_redraw);
        }
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) = event {
            state.modifiers = *modifiers;
            if cursor.is_over(bounds) {
                return Some(shader::Action::request_redraw());
            }
        }
        let Event::Mouse(event) = event else {
            return None;
        };
        let hover_redraw = if matches!(
            event,
            mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft
        ) {
            let inside = cursor.is_over(bounds);
            if !inside {
                state.wheel_remainder = 0.0;
            }
            let hovering = inside && self.hover_enabled(state);
            std::mem::replace(&mut state.hovering, hovering) || hovering
        } else {
            false
        };
        let pending_link = state.pending_link.is_some();
        if !cursor.is_over(bounds)
            && state.drag.is_none()
            && state.scrollbar_drag.is_none()
            && state.held.is_none()
            && !pending_link
        {
            return hover_redraw.then(shader::Action::request_redraw);
        }
        let point = cursor.position().unwrap_or(bounds.position());
        let tracking = self.reports_mouse(state.modifiers) && !pending_link;
        let right_click = matches!(event, mouse::Event::ButtonPressed(mouse::Button::Right));
        let modifiers = state.modifiers;
        if right_click && (!tracking || modifiers.alt() || modifiers.control() || modifiers.logo())
        {
            return Some(
                shader::Action::publish(Message::Ui(crate::ui::state::Action::Overlay(
                    crate::ui::state::Overlay::TerminalMenu(self.slot.id, point),
                )))
                .and_capture(),
            );
        }
        let fit = (*self.slot.fit.lock().unwrap())?;
        let position = (
            (point.x - bounds.x) * fit.scale,
            (point.y - bounds.y) * fit.scale,
        );
        if let Some(press) = &state.pending_link {
            if matches!(event, mouse::Event::CursorMoved { .. }) && !press.near(point) {
                state.pending_link = None;
            } else if matches!(event, mouse::Event::ButtonReleased(mouse::Button::Left)) {
                let press = state.pending_link.take().unwrap();
                state.drag = None;
                let hit = cursor
                    .is_over(bounds)
                    .then(|| self.link_at(fit, position))
                    .flatten();
                if press.completes(point, hit.as_deref()) {
                    return Some(
                        shader::Action::publish(Message::Ui(
                            crate::ui::state::Action::TerminalLink(self.slot.id, press.href),
                        ))
                        .and_capture(),
                    );
                }
                return Some(shader::Action::request_redraw().and_capture());
            } else if matches!(event, mouse::Event::CursorMoved { .. }) {
                return Some(shader::Action::capture());
            }
        }
        if let Some(action) = self.scrollbar_gesture(state, event, position, fit) {
            return Some(action);
        }
        let x = ((position.0 - fit.padding) / fit.cell_width)
            .floor()
            .max(0.0) as u16;
        let y = ((position.1 - fit.padding) / fit.cell_height)
            .floor()
            .max(0.0) as u16;
        let cell = (x.min(fit.cols - 1), y.min(fit.rows - 1));
        if matches!(
            event,
            mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft
        ) && state.drag.is_none()
            && !tracking
        {
            return hover_redraw.then(shader::Action::request_redraw);
        }
        let (geometry, mouse_position) = mouse_space(fit, position);
        let mods = crate::keys::modifiers(state.modifiers);
        let mouse = match event {
            mouse::Event::ButtonPressed(button) => Some((MouseAction::Press, button_code(*button))),
            mouse::Event::ButtonReleased(button) => {
                Some((MouseAction::Release, button_code(*button)))
            }
            mouse::Event::CursorMoved { .. } => Some((MouseAction::Motion, None)),
            _ => None,
        };
        if tracking {
            if matches!(event, mouse::Event::ButtonPressed(_)) {
                state.click = None;
            }
            if let mouse::Event::WheelScrolled { delta } = event {
                let rows =
                    state.wheel_rows_per_line(delta, fit.cell_height, REPORTS_PER_WHEEL_LINE);
                let button = if rows > 0 {
                    MouseButton::WheelUp
                } else {
                    MouseButton::WheelDown
                };
                for _ in 0..rows.unsigned_abs().min(MAX_WHEEL_REPORTS) {
                    if let Some(data) = self.slot.with_vt(|vt| {
                        vt.encode_mouse(
                            MouseAction::Press,
                            Some(button),
                            mouse_position,
                            mods,
                            geometry,
                        )
                    }) {
                        self.slot.send(data, false);
                    }
                }
            } else if let Some((action, button)) = mouse {
                let button = match action {
                    MouseAction::Press => {
                        state.held = button;
                        button
                    }
                    MouseAction::Release => state.held.take().or(button),
                    MouseAction::Motion => state.held,
                };
                if let Some(data) = self
                    .slot
                    .with_vt(|vt| vt.encode_mouse(action, button, mouse_position, mods, geometry))
                {
                    let repeat = action == MouseAction::Motion && data == state.last_motion;
                    state.last_motion = if action == MouseAction::Motion {
                        data.clone()
                    } else {
                        Vec::new()
                    };
                    if !repeat && !data.is_empty() {
                        self.slot.send(data, false);
                    }
                }
            }
        } else {
            match event {
                mouse::Event::ButtonPressed(mouse::Button::Left) => {
                    let click =
                        iced::advanced::mouse::Click::new(point, mouse::Button::Left, state.click);
                    state.click = Some(click);
                    if browser_opens_link(
                        click.kind() == iced::advanced::mouse::click::Kind::Single,
                        state.modifiers,
                    ) {
                        state.pending_link = self.link_at(fit, position).map(|href| LinkPress {
                            href,
                            origin: point,
                        });
                    }
                    self.slot.with_vt(|vt| state.select(vt, cell, click.kind()));
                }
                mouse::Event::CursorMoved { .. } => {
                    if let Some(start) = state.drag {
                        self.slot.with_vt(|vt| {
                            let end = vt.screen_point(cell.0, cell.1);
                            vt.select_screen(start, end);
                        });
                        self.slot.revision.fetch_add(1, Ordering::Relaxed);
                    }
                }
                mouse::Event::ButtonReleased(mouse::Button::Left) => {
                    state.drag = None;
                }
                mouse::Event::WheelScrolled { delta } => {
                    let rows = state.wheel_rows(delta, fit.cell_height);
                    if rows == 0 {
                        return Some(shader::Action::capture());
                    }
                    self.slot.reveal_scrollbar();
                    self.slot.scroll_viewport(rows > 0, |bar| {
                        bar.offset.saturating_add_signed(rows.saturating_neg())
                    });
                }
                _ => return None,
            }
        }
        if !tracking {
            self.slot.revision.fetch_add(1, Ordering::Relaxed);
        }
        Some(if matches!(event, mouse::Event::ButtonPressed(_)) {
            shader::Action::publish(Message::FocusTerminal(self.slot.id)).and_capture()
        } else if tracking {
            shader::Action::capture()
        } else {
            shader::Action::request_redraw().and_capture()
        })
    }
}
fn button_code(button: mouse::Button) -> Option<MouseButton> {
    match button {
        mouse::Button::Left => Some(MouseButton::Left),
        mouse::Button::Right => Some(MouseButton::Right),
        mouse::Button::Middle => Some(MouseButton::Middle),
        _ => None,
    }
}

#[derive(Debug)]
pub struct Primitive {
    slot: Arc<Slot>,
    bounds: Rectangle,
    font_points: f32,
    hover: Option<iced::Point>,
}
type Key = (u64, u64, u64);
struct Entry {
    slot: std::sync::Weak<Slot>,
    renderer: Renderer,
    fit: Option<Fit>,
    frame: Option<Arc<Frame>>,
    revision: u64,
    font_px: f32,
    activation: u64,
    presented: bool,
    hover_cell: Option<(u16, u16)>,
    hovered_link: Option<LinkRange>,
    focused: bool,
}
pub struct Pipeline {
    entries: Mutex<HashMap<Key, Entry>>,
    format: wgpu::TextureFormat,
}
impl shader::Pipeline for Pipeline {
    fn new(_: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            format,
        }
    }
    fn trim(&mut self) {
        self.entries.get_mut().unwrap().retain(|_, entry| {
            entry.slot.upgrade().is_some_and(|slot| {
                slot.active.load(Ordering::Relaxed) || slot.stream.lock().unwrap().is_some()
            })
        });
    }
}
impl shader::Primitive for Primitive {
    type Pipeline = Pipeline;
    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &Rectangle,
        viewport: &Viewport,
    ) {
        let scale = viewport.scale_factor();
        crate::ui::snap::set_scale(scale);
        let key = (self.slot.epoch, self.slot.id, self.slot.generation);
        let entry = pipeline
            .entries
            .get_mut()
            .unwrap()
            .entry(key)
            .or_insert_with(|| Entry {
                slot: Arc::downgrade(&self.slot),
                renderer: Renderer::new(
                    device.clone(),
                    queue.clone(),
                    pipeline.format,
                    self.font_points * scale,
                ),
                fit: None,
                frame: None,
                revision: u64::MAX,
                focused: false,
                font_px: self.font_points * scale,
                activation: self.slot.activation.load(Ordering::Relaxed),
                presented: false,
                hover_cell: None,
                hovered_link: None,
            });
        let activation = self.slot.activation.load(Ordering::Relaxed);
        let reactivated = entry.activation != activation;
        if reactivated {
            entry.activation = activation;
            entry.presented = false;
        }
        let font_changed = entry.font_px != self.font_points * scale;
        if font_changed {
            entry.font_px = self.font_points * scale;
            entry.renderer.set_font_px(entry.font_px);
        }
        entry
            .renderer
            .set_selection(*self.slot.selection.lock().unwrap());
        entry.renderer.set_shaped_runs(true);
        entry
            .renderer
            .set_focused(self.slot.focused.load(Ordering::Relaxed));
        if font_changed || entry.fit.is_none() {
            entry
                .renderer
                .set_metrics(pm_native_terminal::font::scaled_metrics(
                    self.font_points,
                    scale,
                ));
        }
        let metrics = entry.renderer.metrics();
        let Some(fit) = Fit::measured(
            self.bounds,
            scale,
            metrics.width,
            metrics.height,
            self.font_points,
        ) else {
            entry.fit = None;
            return;
        };
        let changed = self.slot.record_fit(fit);
        if changed || reactivated {
            let _ = self
                .slot
                .events
                .unbounded_send((self.slot.epoch, BackendEvent::Measured(self.slot.id, fit)));
        }
        let resized = entry.fit.is_none_or(|old| {
            old.width != fit.width || old.height != fit.height || old.padding != fit.padding
        });
        entry.fit = Some(fit);
        let revision = self.slot.revision.load(Ordering::Relaxed);
        let changed = revision != entry.revision || entry.frame.is_none();
        if changed {
            // A frame for another grid size keeps the pane presenting: during a
            // resize every frame trails the pane, and hiding each one blanks it.
            if let Some(frame) = self.slot.snapshot() {
                entry.frame = Some(frame);
                entry.revision = revision;
            }
        }
        let hover_cell = self
            .hover
            .filter(|_| {
                entry
                    .frame
                    .as_ref()
                    .is_some_and(|frame| frame.cols == fit.cols && frame.rows == fit.rows)
            })
            .and_then(|point| link_cell(fit, (point.x * fit.scale, point.y * fit.scale)));
        let hover_changed = if changed || entry.hover_cell != hover_cell {
            entry.hover_cell = hover_cell;
            let range = hover_cell
                .and_then(|(x, y)| self.slot.with_vt(|vt| vt.link_range_at(x, y)).flatten());
            let changed = entry.hovered_link != range;
            entry.hovered_link = range;
            entry.renderer.set_hovered_link(range);
            changed
        } else {
            false
        };
        let focused = self.slot.focused.load(Ordering::Relaxed);
        let blinking = focused
            && entry
                .frame
                .as_ref()
                .and_then(|frame| frame.cursor)
                .is_some_and(|cursor| cursor.blinking);
        let was_on = self.slot.cursor_on.load(Ordering::Relaxed);
        let (on, deadline) = crate::slot::blink(
            was_on && focused == entry.focused,
            self.slot.cursor_toggle_ms.load(Ordering::Relaxed),
            crate::ui::state::now(),
            blinking,
            changed || resized || font_changed || hover_changed || focused != entry.focused,
        );
        entry.focused = focused;
        self.slot.cursor_on.store(on, Ordering::Relaxed);
        self.slot
            .cursor_toggle_ms
            .store(deadline, Ordering::Relaxed);
        entry.renderer.set_cursor_shown(on);
        let blink_changed = on != was_on;
        let now = crate::ui::state::now();
        let held = self.slot.held_since_ms.load(Ordering::Relaxed);
        let expired = Slot::hold_expired(held, now);
        if changed || resized || font_changed || hover_changed || blink_changed || expired {
            if let Some(frame) = &entry.frame {
                if !self
                    .slot
                    .may_present(frame, fit, entry.presented || expired)
                {
                    if held == 0 {
                        self.slot.held_since_ms.store(now, Ordering::Relaxed);
                    }
                    return;
                }
                entry.renderer.set_scrollbar(None);
                entry
                    .renderer
                    .prepare_frame(frame, fit.width, fit.height, fit.padding);
            }
        }
    }
    fn render(
        &self,
        pipeline: &Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip: &Rectangle<u32>,
    ) {
        let key = (self.slot.epoch, self.slot.id, self.slot.generation);
        let mut entries = pipeline.entries.lock().unwrap();
        let Some(entry) = entries.get_mut(&key) else {
            return;
        };
        let (Some(fit), Some(frame)) = (entry.fit, entry.frame.clone()) else {
            return;
        };
        let expired = Slot::hold_expired(
            self.slot.held_since_ms.load(Ordering::Relaxed),
            crate::ui::state::now(),
        );
        if !self
            .slot
            .may_present(&frame, fit, entry.presented || expired)
        {
            return;
        }
        self.slot.held_since_ms.store(0, Ordering::Relaxed);
        let x = fit.x.max(clip.x);
        let y = fit.y.max(clip.y);
        let right = (fit.x + fit.width).min(clip.x + clip.width);
        let bottom = (fit.y + fit.height).min(clip.y + clip.height);
        if right <= x || bottom <= y {
            return;
        }
        entry.presented = true;
        entry.renderer.draw_prepared(
            frame.background,
            target,
            encoder,
            Some((fit.viewport(), [x, y, right - x, bottom - y])),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_cells_report_the_same_mouse_cell_in_whole_pixel_space() {
        let fit = Fit {
            x: 0,
            y: 0,
            width: 640,
            height: 400,
            cols: 81,
            rows: 21,
            scale: 1.0,
            font_px: 13.0,
            cell_width: 7.8,
            cell_height: 18.0,
            padding: 4.0,
        };
        let (geometry, (x, y)) = mouse_space(fit, (4.0 + 80.5 * 7.8, 4.0 + 20.5 * 18.0));
        assert_eq!(geometry.cell_width, 8);
        assert_eq!(geometry.cell_height, 18);
        assert_eq!(((x - 4.0) / 8.0).floor(), 80.0);
        assert_eq!(((y - 4.0) / 18.0).floor(), 20.0);
        assert!(x < geometry.width as f32 - 4.0);
    }

    #[test]
    fn clearing_pointer_transient_state_resets_stuck_modifiers_and_link_press() {
        let mut pointer = Pointer {
            modifiers: keyboard::Modifiers::LOGO,
            pending_link: Some(LinkPress {
                href: "https://example.test".into(),
                origin: iced::Point::new(10.0, 12.0),
            }),
            drag: Some((1, 2)),
            scrollbar_drag: Some(3.0),
            held: Some(MouseButton::Left),
            hovering: true,
            last_motion: vec![1, 2, 3],
            ..Default::default()
        };
        assert!(pointer.clear_transient());
        assert!(pointer.modifiers.is_empty());
        assert!(pointer.pending_link.is_none());
        assert!(pointer.drag.is_none());
        assert!(pointer.scrollbar_drag.is_none());
        assert!(pointer.held.is_none());
        assert!(!pointer.hovering);
        assert!(pointer.last_motion.is_empty());
        assert!(!pointer.clear_transient());
    }
}
