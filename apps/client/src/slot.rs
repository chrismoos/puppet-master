use crate::geometry::Fit;
use futures::channel::mpsc;
use pm_native_terminal::{
    stream::{Event as TerminalEvent, HistoryCursor, Stream},
    vt::{Frame, Vt},
};
use pm_protocol::domain::ServerMsg;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex,
};
pub const HISTORY_PREFETCH_SCREENS: u64 = 3;

#[derive(Debug, Clone)]
pub enum Event {
    Connected,
    SetupRequired,
    #[cfg(target_arch = "wasm32")]
    RestoredAccount(String),
    /// The session a password login opened, for the app to keep.
    #[cfg(not(target_arch = "wasm32"))]
    Session(String),
    /// The stored session no longer signs in, so the login form is needed.
    #[cfg(not(target_arch = "wasm32"))]
    SessionExpired,
    Api {
        id: u64,
        result: Result<Arc<serde_json::Value>, crate::http_error::Failure>,
    },
    Status(String),
    Control(Arc<ServerMsg>),
    Measured(u64, Fit),
    Dirty,
    Backfill(u64),
    #[cfg(target_arch = "wasm32")]
    ScrollPosition(u64, u64, u64),
    #[cfg(target_arch = "wasm32")]
    TerminalText {
        owner: String,
        text: String,
    },
    PreviewReady(u64),
    Terminal {
        terminal: u64,
        generation: u64,
        connection: u64,
        event: TerminalEvent,
    },
}

#[derive(Clone)]
pub enum Input {
    Key(pm_native_terminal::input::KeyPress, bool),
    Paste(String),
    Text(String),
}

/// The dashboard keeps the scrollbar up this long after the last scroll.
pub const SCROLLBAR_IDLE_MS: i64 = 750;
/// Its opacity transition once it hides.
pub const SCROLLBAR_FADE_MS: i64 = 160;

/// The dashboard's cursor blink interval.
pub const CURSOR_BLINK_MS: i64 = 500;

/// Advances the blink at a render: a render restarts the interval, and an
/// interval that passed without one toggles the cursor.
pub fn blink(
    on: bool,
    deadline: i64,
    now: i64,
    enabled: bool,
    content_changed: bool,
) -> (bool, i64) {
    if !enabled {
        return (true, now + CURSOR_BLINK_MS);
    }
    if !content_changed && now >= deadline {
        (!on, now + CURSOR_BLINK_MS)
    } else if content_changed {
        (on, now + CURSOR_BLINK_MS)
    } else {
        (on, deadline)
    }
}

pub fn scrollbar_opacity(revealed: i64, now: i64) -> f32 {
    if revealed == 0 {
        return 0.0;
    }
    let idle = now - revealed - SCROLLBAR_IDLE_MS;
    if idle <= 0 {
        1.0
    } else if idle >= SCROLLBAR_FADE_MS {
        0.0
    } else {
        1.0 - idle as f32 / SCROLLBAR_FADE_MS as f32
    }
}

/// The link under the pointer and where, for the dashboard's hover hint.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkHint {
    pub href: String,
    /// Pointer position relative to the terminal's top-left, logical pixels.
    pub at: iced::Point,
    pub tracking: bool,
}

pub struct Slot {
    pub id: u64,
    pub generation: u64,
    pub viewer: u64,
    pub epoch: u64,
    pub fit: Mutex<Option<Fit>>,
    pub stream: Mutex<Option<Arc<Stream>>>,
    pub foreground_command: Mutex<String>,
    pub revision: AtomicU64,
    pub active: AtomicBool,
    pub activation: AtomicU64,
    /// The activation the pane's fit was last measured in, so a fit left from
    /// before the terminal was shown again is not compared with its frames.
    pub fit_activation: AtomicU64,
    pub following: AtomicBool,
    pub owned: AtomicBool,
    /// When the renderer began holding back a frame sized for another grid,
    /// in milliseconds, or zero while it is not holding one.
    pub held_since_ms: std::sync::atomic::AtomicI64,
    /// When the remote and pane grids last changed while differing, in
    /// milliseconds, or zero while they match.
    pub size_pending_since_ms: std::sync::atomic::AtomicI64,
    /// The pane and remote grids `size_pending_since_ms` was taken for.
    pub size_pending_grids: std::sync::atomic::AtomicU64,
    /// Whether a frame for the pane's grid has arrived since the terminal was
    /// shown, before which a frame for another size is never shown at all.
    pub size_matched: AtomicBool,
    pub reclaim: AtomicBool,
    /// The user dismissed the prompt to take back a size another viewer set,
    /// until the terminal is shown again.
    pub size_prompt_dismissed: AtomicBool,
    /// Outlives each socket, so a claim after reconnecting is newer than the
    /// ones the controller acknowledged before.
    pub claims: Arc<AtomicU64>,
    pub connecting: AtomicBool,
    pub connection: AtomicU64,
    pub preview_loading: AtomicBool,
    pub frame_live: AtomicBool,
    pub scrollback_distance: AtomicU64,
    pub restore_scroll: AtomicBool,
    pub history_failed: Mutex<Option<HistoryCursor>>,
    pub restore_backfill: Mutex<Option<HistoryCursor>>,
    pub events: mpsc::UnboundedSender<(u64, Event)>,
    pub frame: Mutex<Option<Arc<Frame>>>,
    pub selection: Mutex<Option<pm_native_terminal::renderer::Tint>>,
    pub input_locked: AtomicBool,
    /// Keys go to this terminal, so its cursor draws solid rather than hollow.
    pub focused: AtomicBool,
    /// When the user last scrolled, in ms, which reveals the transient scrollbar.
    pub scrollbar_revealed_ms: std::sync::atomic::AtomicI64,
    pub link_hint: Mutex<Option<LinkHint>>,
    /// The blinking cursor's phase and when it next toggles, in ms.
    pub cursor_on: AtomicBool,
    pub cursor_toggle_ms: std::sync::atomic::AtomicI64,
    pub worker_unavailable: AtomicBool,
    pub input: tokio::sync::mpsc::UnboundedSender<Input>,
    #[cfg(not(target_arch = "wasm32"))]
    pub ready: Arc<tokio::sync::Notify>,
}

impl std::fmt::Debug for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Terminal")
            .field("id", &self.id)
            .field("generation", &self.generation)
            .finish()
    }
}

/// The longest a terminal holds back a frame sized for another grid while
/// waiting for one that fits. Past it the newest frame draws anyway, since a
/// grid that never matches, such as one another viewer sized, would leave the
/// pane blank.
pub const PRESENT_WAIT_MS: i64 = 400;

/// How long the grids may differ with neither changing before a terminal
/// that has matched is veiled, so a resize the remote is following never
/// shows the veil.
pub const SIZE_CURTAIN_DELAY_MS: i64 = 3_000;
/// How long the veil stays up waiting for the remote grid, so a size the
/// remote never takes cannot hide the terminal for good.
pub const SIZE_CURTAIN_GIVE_UP_MS: i64 = 10_000;

/// Whether a pane whose remote grid has differed since `since` shows the veil
/// at `now`. A terminal that has yet to show a frame for its grid is veiled at
/// once, since the frame it has is from before it was shown.
pub fn size_curtain(since: i64, now: i64, matched: bool) -> bool {
    let waited = now - since;
    since != 0 && waited < SIZE_CURTAIN_GIVE_UP_MS && (!matched || waited >= SIZE_CURTAIN_DELAY_MS)
}

impl Slot {
    pub fn record_fit(&self, fit: Fit) -> bool {
        if !self.active.load(Ordering::Relaxed) {
            return false;
        }
        let mut stored = self.fit.lock().unwrap();
        let changed = stored
            .as_ref()
            .is_none_or(|previous| !previous.same_grid(&fit));
        *stored = Some(fit);
        self.fit_activation
            .store(self.activation.load(Ordering::Relaxed), Ordering::Relaxed);
        let reclaim = self.reclaim.swap(false, Ordering::Relaxed);
        changed || reclaim
    }
    pub fn activate(&self) {
        let stream = self.stream.lock().unwrap();
        let mut frame = self.frame.lock().unwrap();
        if !self.frame_live.load(Ordering::Relaxed) {
            *frame = None;
        }
        self.active.store(true, Ordering::Relaxed);
        self.size_matched.store(false, Ordering::Relaxed);
        self.activation.fetch_add(1, Ordering::Relaxed);
        self.preview_loading.store(false, Ordering::Relaxed);
        self.following.store(false, Ordering::Relaxed);
        self.size_prompt_dismissed.store(false, Ordering::Relaxed);
        if stream.is_none() || !self.owned.load(Ordering::Relaxed) {
            self.reclaim.store(true, Ordering::Relaxed);
        }
    }
    pub fn focus(&self) {
        if !self.active.load(Ordering::Relaxed) {
            return;
        }
        if !self.owned.load(Ordering::Relaxed) || self.stream.lock().unwrap().is_none() {
            self.reclaim.store(true, Ordering::Relaxed);
        }
    }

    pub fn input_blocked(&self) -> bool {
        self.input_locked.load(Ordering::Relaxed) || self.worker_unavailable.load(Ordering::Relaxed)
    }

    pub fn enqueue_input(&self, input: Input) {
        if !self.input_blocked() {
            let _ = self.input.send(input);
        }
    }

    pub fn send(&self, data: Vec<u8>, submitted: bool) {
        if self.input_blocked() {
            return;
        }
        if let Some(stream) = self.stream.lock().unwrap().as_ref() {
            stream.input(data, submitted);
        }
    }
    pub fn with_vt<T>(&self, f: impl FnOnce(&mut Vt) -> T) -> Option<T> {
        let stream = self.stream.lock().unwrap().clone();
        if let Some(stream) = stream {
            let screen = stream.screen();
            let mut vt = screen.try_lock().ok()?;
            return vt.as_mut().map(f);
        }
        None
    }
    pub fn detach(&self, clear_frame: bool) {
        let mut stream = self.stream.lock().unwrap();
        self.connection.fetch_add(1, Ordering::Relaxed);
        *self.restore_backfill.lock().unwrap() = None;
        self.foreground_command.lock().unwrap().clear();
        if stream.take().is_some() {
            self.restore_scroll.store(true, Ordering::Relaxed);
        }
        self.connecting.store(false, Ordering::Relaxed);
        self.owned.store(false, Ordering::Relaxed);
        self.following.store(false, Ordering::Relaxed);
        if clear_frame {
            *self.frame.lock().unwrap() = None;
            self.frame_live.store(false, Ordering::Relaxed);
        }
    }
    /// Whether a frame held back since `held_since` has waited long enough.
    pub fn hold_expired(held_since: i64, now: i64) -> bool {
        held_since != 0 && now - held_since >= PRESENT_WAIT_MS
    }
    /// Whether the newest frame is for a different grid than the pane fits,
    /// while this viewer sizes the terminal rather than following another.
    pub fn size_pending(&self) -> bool {
        if self.fit_activation.load(Ordering::Relaxed) != self.activation.load(Ordering::Relaxed) {
            return false;
        }
        let Some(fit) = *self.fit.lock().unwrap() else {
            return false;
        };
        let following =
            self.frame_live.load(Ordering::Relaxed) && self.following.load(Ordering::Relaxed);
        !following
            && self
                .frame
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|frame| frame.cols != fit.cols || frame.rows != fit.rows)
    }
    /// Whether to offer taking the size back: another viewer sized the live
    /// terminal to a grid other than the one this pane fits.
    pub fn size_prompt(&self) -> bool {
        if self.fit_activation.load(Ordering::Relaxed) != self.activation.load(Ordering::Relaxed) {
            return false;
        }
        let Some(fit) = *self.fit.lock().unwrap() else {
            return false;
        };
        self.frame_live.load(Ordering::Relaxed)
            && self.following.load(Ordering::Relaxed)
            && !self.size_prompt_dismissed.load(Ordering::Relaxed)
            && self
                .frame
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|frame| frame.cols != fit.cols || frame.rows != fit.rows)
    }
    /// Records whether the remote grid differs at `now`, restarting the wait
    /// whenever either grid changes.
    pub fn track_size_pending(&self, now: i64) -> i64 {
        let since = &self.size_pending_since_ms;
        let grids = self.grids();
        if !self.size_pending() {
            since.store(0, Ordering::Relaxed);
            if self.fit.lock().unwrap().is_some() && self.frame.lock().unwrap().is_some() {
                self.size_matched.store(true, Ordering::Relaxed);
            }
            return 0;
        }
        let moved = self.size_pending_grids.swap(grids, Ordering::Relaxed) != grids;
        match since.load(Ordering::Relaxed) {
            started if started != 0 && !moved => started,
            _ => {
                since.store(now, Ordering::Relaxed);
                now
            }
        }
    }
    /// The pane and remote grids packed into one value, to tell when either moves.
    fn grids(&self) -> u64 {
        let fit = self
            .fit
            .lock()
            .unwrap()
            .map_or((0, 0), |fit| (fit.cols as u64, fit.rows as u64));
        let frame = self
            .frame
            .lock()
            .unwrap()
            .as_ref()
            .map_or((0, 0), |frame| (frame.cols as u64, frame.rows as u64));
        fit.0 << 48 | fit.1 << 32 | frame.0 << 16 | frame.1
    }
    pub fn may_present(&self, frame: &Frame, fit: Fit, continuous: bool) -> bool {
        (frame.cols == fit.cols && frame.rows == fit.rows)
            || continuous
            || (self.frame_live.load(Ordering::Relaxed) && self.following.load(Ordering::Relaxed))
    }
    pub fn finish_preview(&self, activation: u64, frame: Option<Frame>) -> bool {
        let mut stored = self.frame.lock().unwrap();
        if self.activation.load(Ordering::Relaxed) != activation {
            return false;
        }
        self.preview_loading.store(false, Ordering::Relaxed);
        let Some(frame) = frame else { return false };
        if stored.is_some() || !self.active.load(Ordering::Relaxed) {
            return false;
        }
        *stored = Some(Arc::new(frame));
        self.frame_live.store(false, Ordering::Relaxed);
        self.revision.fetch_add(1, Ordering::Relaxed);
        true
    }
    pub fn scroll_history(&self, history: crate::keys::History) -> bool {
        self.reveal_scrollbar();
        self.scroll_viewport(history.toward_older(), |bar| history.offset(bar))
    }

    pub fn reveal_scrollbar(&self) {
        self.scrollbar_revealed_ms
            .store(crate::ui::state::now(), Ordering::Relaxed);
    }

    /// The scrollbar's opacity at `now`: shown for the idle period after the
    /// last scroll, then faded out, as the dashboard's transient scrollbar.
    pub fn scrollbar_opacity(&self, now: i64) -> f32 {
        scrollbar_opacity(self.scrollbar_revealed_ms.load(Ordering::Relaxed), now)
    }

    pub fn scroll_viewport(
        &self,
        toward_older: bool,
        target: impl FnOnce(pm_native_terminal::pointer::Scrollbar) -> u64,
    ) -> bool {
        let scrolled = self
            .with_vt(|vt| {
                if vt.is_alternate_screen() {
                    return None;
                }
                let before = vt.scrollbar()?;
                let delta = i128::from(target(before)) - i128::from(before.offset);
                vt.scroll(delta.clamp(isize::MIN as i128, isize::MAX as i128) as isize)
                    .ok()?;
                Some((before, vt.scrollbar()?))
            })
            .flatten();
        let Some((before, after)) = scrolled else {
            return false;
        };
        self.restore_scroll.store(false, Ordering::Relaxed);
        let distance = distance_from_bottom(after);
        self.scrollback_distance.store(distance, Ordering::Relaxed);
        self.revision.fetch_add(1, Ordering::Relaxed);
        if toward_older
            && after.offset <= before.offset
            && after.offset <= after.len.saturating_mul(HISTORY_PREFETCH_SCREENS)
        {
            let _ = self
                .events
                .unbounded_send((self.epoch, Event::Backfill(self.id)));
        }
        #[cfg(target_arch = "wasm32")]
        if before.offset != after.offset {
            let _ = self.events.unbounded_send((
                self.epoch,
                Event::ScrollPosition(self.id, self.generation, distance),
            ));
        }
        true
    }

    pub fn snapshot(&self) -> Option<Arc<Frame>> {
        let cursor = if self.restore_scroll.load(Ordering::Relaxed) {
            self.stream
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|stream| stream.history())
        } else {
            None
        };
        let frame = self
            .with_vt(|vt| {
                let mut frame = vt.update().ok()?.clone();
                if vt.is_alternate_screen() {
                    return Some(frame);
                }
                if self.restore_scroll.load(Ordering::Relaxed) {
                    let distance = self.scrollback_distance.load(Ordering::Relaxed);
                    if let Some(cursor) = cursor.filter(|cursor| {
                        let failed = self.history_failed.lock().unwrap();
                        needs_restore_backfill(distance, vt.scrollbar(), cursor, failed.as_ref())
                    }) {
                        let mut requested = self.restore_backfill.lock().unwrap();
                        if requested.as_ref() != Some(&cursor) {
                            *requested = Some(cursor);
                            let _ = self
                                .events
                                .unbounded_send((self.epoch, Event::Backfill(self.id)));
                        }
                        return Some(frame);
                    }
                    self.restore_scroll.store(false, Ordering::Relaxed);
                    if restore_scroll_distance(vt, distance) {
                        if let Ok(restored) = vt.update() {
                            frame = restored.clone();
                        }
                    }
                }
                if let Some(bar) = vt.scrollbar() {
                    self.scrollback_distance
                        .store(distance_from_bottom(bar), Ordering::Relaxed);
                }
                Some(frame)
            })
            .flatten();
        if let Some(frame) = frame {
            let frame = Arc::new(frame);
            *self.frame.lock().unwrap() = Some(frame.clone());
            self.frame_live.store(true, Ordering::Relaxed);
            Some(frame)
        } else {
            self.frame.lock().unwrap().clone()
        }
    }
}

fn needs_restore_backfill(
    distance: u64,
    bar: Option<pm_native_terminal::pointer::Scrollbar>,
    cursor: &HistoryCursor,
    failed: Option<&HistoryCursor>,
) -> bool {
    cursor.has_more
        && failed != Some(cursor)
        && bar.is_some_and(|bar| distance > bar.total.saturating_sub(bar.len))
}

fn distance_from_bottom(bar: pm_native_terminal::pointer::Scrollbar) -> u64 {
    bar.total.saturating_sub(bar.len).saturating_sub(bar.offset)
}

fn restore_scroll_distance(vt: &mut Vt, distance: u64) -> bool {
    let Some(bar) = vt.scrollbar() else {
        return false;
    };
    let desired = bar.total.saturating_sub(bar.len).saturating_sub(distance);
    if desired == bar.offset {
        return false;
    }
    let delta = i128::from(desired) - i128::from(bar.offset);
    let delta = delta.clamp(isize::MIN as i128, isize::MAX as i128) as isize;
    vt.scroll(delta).is_ok()
}

pub fn reject_command(
    events: &mpsc::UnboundedSender<(u64, Event)>,
    epoch: u64,
    seq: u64,
    reason: &str,
) {
    let _ = events.unbounded_send((
        epoch,
        Event::Control(Arc::new(ServerMsg::CommandResult {
            seq,
            result: Err(reason.into()),
            data: Default::default(),
        })),
    ));
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #[test]
    fn the_size_curtain_waits_then_gives_up() {
        use super::{size_curtain, SIZE_CURTAIN_DELAY_MS, SIZE_CURTAIN_GIVE_UP_MS};
        const START: i64 = 10_000;
        assert!(!size_curtain(0, START + SIZE_CURTAIN_DELAY_MS, true));
        assert!(!size_curtain(
            START,
            START + SIZE_CURTAIN_DELAY_MS - 1,
            true
        ));
        assert!(size_curtain(START, START + SIZE_CURTAIN_DELAY_MS, true));
        assert!(size_curtain(
            START,
            START + SIZE_CURTAIN_GIVE_UP_MS - 1,
            true
        ));
        assert!(!size_curtain(START, START + SIZE_CURTAIN_GIVE_UP_MS, true));
    }

    #[test]
    fn a_fit_from_before_the_terminal_was_shown_again_is_not_compared() {
        let (app, _) = crate::App::boot();
        let slot = app.backend.slot(6, 1);
        let measured = |cols: u16| {
            let mut fit = Fit::measured(
                iced::Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: 796.0,
                    height: 642.0,
                },
                1.0,
                8.0,
                18.0,
                crate::geometry::FONT_POINTS,
            )
            .unwrap();
            fit.cols = cols;
            fit
        };
        slot.activate();
        slot.record_fit(measured(100));
        slot.activate();
        *slot.frame.lock().unwrap() = Some(std::sync::Arc::new(Frame {
            cols: 150,
            rows: measured(150).rows,
            ..Frame::default()
        }));
        assert!(
            !slot.size_pending(),
            "the old fit is stale until measured again"
        );
        slot.record_fit(measured(150));
        assert!(!slot.size_pending());
        slot.record_fit(measured(120));
        assert!(slot.size_pending(), "a fresh mismatch still counts");
    }

    #[test]
    fn the_size_prompt_shows_only_while_following_another_viewers_grid() {
        let (app, _) = crate::App::boot();
        let slot = app.backend.slot(6, 1);
        let mut fit = Fit::measured(
            iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 796.0,
                height: 642.0,
            },
            1.0,
            8.0,
            18.0,
            crate::geometry::FONT_POINTS,
        )
        .unwrap();
        fit.cols = 150;
        fit.rows = 40;
        *slot.fit.lock().unwrap() = Some(fit);
        let frame = |cols| {
            Some(std::sync::Arc::new(Frame {
                cols,
                rows: 40,
                ..Frame::default()
            }))
        };
        *slot.frame.lock().unwrap() = frame(105);
        slot.frame_live.store(true, Ordering::Relaxed);
        assert!(!slot.size_prompt(), "this viewer owns the size");
        slot.following.store(true, Ordering::Relaxed);
        assert!(slot.size_prompt());
        slot.size_prompt_dismissed.store(true, Ordering::Relaxed);
        assert!(!slot.size_prompt(), "dismissed");
        slot.size_prompt_dismissed.store(false, Ordering::Relaxed);
        *slot.frame.lock().unwrap() = frame(150);
        assert!(!slot.size_prompt(), "the grids already match");
    }

    #[test]
    fn the_wait_restarts_while_either_grid_keeps_moving() {
        let (app, _) = crate::App::boot();
        let slot = app.backend.slot(6, 1);
        let grid = |cols: u16, rows: u16| {
            let mut fit = Fit::measured(
                iced::Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: 796.0,
                    height: 642.0,
                },
                1.0,
                8.0,
                18.0,
                crate::geometry::FONT_POINTS,
            )
            .unwrap();
            fit.cols = cols;
            fit.rows = rows;
            fit
        };
        let frame = |cols, rows| {
            Some(std::sync::Arc::new(Frame {
                cols,
                rows,
                ..Frame::default()
            }))
        };
        *slot.fit.lock().unwrap() = Some(grid(100, 40));
        *slot.frame.lock().unwrap() = frame(100, 40);
        assert_eq!(slot.track_size_pending(1_000), 0);
        *slot.fit.lock().unwrap() = Some(grid(110, 40));
        assert_eq!(slot.track_size_pending(2_000), 2_000);
        assert_eq!(slot.track_size_pending(2_500), 2_000, "nothing moved");
        *slot.frame.lock().unwrap() = frame(105, 40);
        assert_eq!(slot.track_size_pending(3_000), 3_000, "the remote moved");
        *slot.fit.lock().unwrap() = Some(grid(120, 40));
        assert_eq!(slot.track_size_pending(4_000), 4_000, "the pane moved");
        *slot.frame.lock().unwrap() = frame(120, 40);
        assert_eq!(slot.track_size_pending(4_200), 0);
    }

    #[test]
    fn a_terminal_yet_to_show_its_grid_is_veiled_at_once() {
        use super::{size_curtain, SIZE_CURTAIN_GIVE_UP_MS};
        const START: i64 = 10_000;
        assert!(size_curtain(START, START, false));
        assert!(!size_curtain(START, START + SIZE_CURTAIN_GIVE_UP_MS, false));
    }

    use super::*;
    fn preview(slot: &Slot, frame: Frame) -> bool {
        slot.finish_preview(slot.activation.load(Ordering::Relaxed), Some(frame))
    }
    #[test]
    fn scrolling_before_attach_does_not_discard_the_saved_position() {
        let (app, _) = crate::App::boot();
        let slot = app.backend.slot(6, 1);
        slot.scrollback_distance.store(25, Ordering::Relaxed);
        slot.restore_scroll.store(true, Ordering::Relaxed);
        assert!(!slot.scroll_viewport(true, |_| 0));
        assert!(slot.restore_scroll.load(Ordering::Relaxed));
        assert_eq!(slot.scrollback_distance.load(Ordering::Relaxed), 25);
    }

    #[test]
    fn restoring_history_requests_pages_only_while_more_rows_can_help() {
        let bar = pm_native_terminal::pointer::Scrollbar {
            total: 150,
            offset: 125,
            len: 25,
        };
        let mut cursor = HistoryCursor {
            snapshot_id: "current".into(),
            cursor: 1,
            steps: 1,
            has_more: true,
        };
        assert!(needs_restore_backfill(126, Some(bar), &cursor, None));
        assert!(!needs_restore_backfill(125, Some(bar), &cursor, None));
        assert!(!needs_restore_backfill(
            126,
            Some(bar),
            &cursor,
            Some(&cursor)
        ));
        cursor.has_more = false;
        assert!(!needs_restore_backfill(126, Some(bar), &cursor, None));
    }

    #[test]
    fn a_reattached_view_restores_its_distance_from_the_live_tail() {
        let mut vt = Vt::new(20, 3).unwrap();
        for row in 0..12 {
            vt.write(format!("row {row}\r\n").as_bytes());
        }
        let initial = vt.scrollbar().unwrap();
        assert_eq!(distance_from_bottom(initial), 0);
        assert!(restore_scroll_distance(&mut vt, 4));
        assert_eq!(distance_from_bottom(vt.scrollbar().unwrap()), 4);
        assert!(restore_scroll_distance(&mut vt, u64::MAX));
        assert_eq!(vt.scrollbar().unwrap().offset, 0);
        assert!(restore_scroll_distance(&mut vt, 0));
        assert_eq!(distance_from_bottom(vt.scrollbar().unwrap()), 0);
    }

    #[test]
    fn worker_recovery_preserves_explicit_read_only_mode() {
        let (app, _) = crate::App::boot();
        let slot = app.backend.slot(6, 1);
        assert!(!slot.input_blocked());
        slot.worker_unavailable.store(true, Ordering::Relaxed);
        assert!(slot.input_blocked());
        slot.input_locked.store(true, Ordering::Relaxed);
        slot.worker_unavailable.store(false, Ordering::Relaxed);
        assert!(slot.input_blocked());
        slot.input_locked.store(false, Ordering::Relaxed);
        assert!(!slot.input_blocked());
    }

    #[test]
    fn focusing_a_visible_terminal_keeps_its_preview_and_inflight_decode() {
        let (app, _) = crate::App::boot();
        let slot = app.backend.slot(6, 1);
        slot.activate();
        let activation = slot.activation.load(Ordering::Relaxed);
        slot.preview_loading.store(true, Ordering::Relaxed);
        slot.focus();
        assert!(slot.preview_loading.load(Ordering::Relaxed));
        assert!(slot.finish_preview(activation, Some(Frame::default())));
        slot.reclaim.store(false, Ordering::Relaxed);
        slot.focus();
        assert!(slot.frame.lock().unwrap().is_some());
        assert!(slot.reclaim.load(Ordering::Relaxed));
        assert_eq!(slot.activation.load(Ordering::Relaxed), activation);
    }

    #[test]
    fn detached_activation_requests_an_unchanged_grid_even_with_stale_ownership() {
        let (app, _) = crate::App::boot();
        let slot = app.backend.slot(6, 1);
        let fit = Fit::measured(
            iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 796.0,
                height: 642.0,
            },
            1.0,
            8.0,
            18.0,
            crate::geometry::FONT_POINTS,
        )
        .unwrap();
        assert!(slot.record_fit(fit));
        assert!(!slot.record_fit(fit));
        slot.owned.store(true, Ordering::Relaxed);
        slot.activate();
        assert!(slot.record_fit(fit));
        slot.connecting.store(true, Ordering::Relaxed);
        assert!(preview(&slot, Frame::default()));
        let connection = slot.connection.load(Ordering::Relaxed);
        slot.detach(true);
        assert!(slot.frame.lock().unwrap().is_none());
        assert!(!slot.connecting.load(Ordering::Relaxed));
        assert!(!slot.owned.load(Ordering::Relaxed));
        assert_eq!(slot.connection.load(Ordering::Relaxed), connection + 1);
    }
    #[test]
    fn a_held_back_frame_draws_once_it_has_waited_long_enough() {
        assert!(!Slot::hold_expired(0, 10_000), "nothing held");
        assert!(!Slot::hold_expired(
            10_000,
            10_000 + super::PRESENT_WAIT_MS - 1
        ));
        assert!(Slot::hold_expired(10_000, 10_000 + super::PRESENT_WAIT_MS));
    }
    #[test]
    fn presentation_hides_new_wrong_grids_but_retains_continuous_frames_and_confirmed_followers() {
        let (app, _) = crate::App::boot();
        let slot = app.backend.slot(6, 1);
        let fit = Fit::measured(
            iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 796.0,
                height: 642.0,
            },
            1.0,
            8.0,
            18.0,
            crate::geometry::FONT_POINTS,
        )
        .unwrap();
        let old = Frame {
            cols: 121,
            rows: 40,
            ..Frame::default()
        };
        assert!(!slot.may_present(&old, fit, false));
        assert!(slot.may_present(&old, fit, true));
        slot.frame_live.store(true, Ordering::Relaxed);
        assert!(!slot.may_present(&old, fit, false));
        slot.following.store(true, Ordering::Relaxed);
        assert!(slot.may_present(&old, fit, false));
        let activation = slot.activation.load(Ordering::Relaxed);
        slot.activate();
        assert_eq!(slot.activation.load(Ordering::Relaxed), activation + 1);
        assert!(!slot.may_present(&old, fit, false));
        let matching = Frame {
            cols: fit.cols,
            rows: fit.rows,
            ..Frame::default()
        };
        assert!(slot.may_present(&matching, fit, false));
    }
    #[test]
    fn delayed_previews_do_not_replace_a_live_frame_or_populate_a_hidden_slot() {
        let (app, _) = crate::App::boot();
        let slot = app.backend.slot(6, 1);
        slot.active.store(false, Ordering::Relaxed);
        assert!(!preview(
            &slot,
            Frame {
                cols: 80,
                rows: 24,
                ..Frame::default()
            }
        ));
        assert!(slot.frame.lock().unwrap().is_none());
        let old_activation = slot.activation.load(Ordering::Relaxed);
        slot.activate();
        slot.preview_loading.store(true, Ordering::Relaxed);
        assert!(!slot.finish_preview(old_activation, Some(Frame::default())));
        assert!(slot.preview_loading.load(Ordering::Relaxed));
        assert!(preview(
            &slot,
            Frame {
                cols: 121,
                rows: 40,
                ..Frame::default()
            }
        ));
        assert!(!preview(
            &slot,
            Frame {
                cols: 80,
                rows: 24,
                ..Frame::default()
            }
        ));
        let frame = slot.frame.lock().unwrap();
        assert_eq!(
            (frame.as_ref().unwrap().cols, frame.as_ref().unwrap().rows),
            (121, 40)
        );
    }
    #[test]
    fn hidden_fits_do_not_replace_the_active_grid_or_consume_a_pending_claim() {
        let (app, _) = crate::App::boot();
        let slot = app.backend.slot(6, 1);
        let fit = |width, height| {
            Fit::measured(
                iced::Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width,
                    height,
                },
                1.0,
                8.0,
                18.0,
                crate::geometry::FONT_POINTS,
            )
            .unwrap()
        };
        let initial = fit(976.0, 742.0);
        let resized = fit(796.0, 642.0);
        assert!(slot.record_fit(initial));
        assert!(!slot.record_fit(initial));
        slot.owned.store(true, Ordering::Relaxed);
        slot.active.store(false, Ordering::Relaxed);
        assert!(!slot.record_fit(resized));
        assert_eq!(*slot.fit.lock().unwrap(), Some(initial));
        slot.activate();
        assert!(slot.record_fit(resized));
        assert!(!slot.record_fit(resized));
        slot.active.store(false, Ordering::Relaxed);
        slot.reclaim.store(true, Ordering::Relaxed);
        assert!(!slot.record_fit(resized));
        assert!(slot.reclaim.load(Ordering::Relaxed));
        slot.activate();
        assert!(slot.record_fit(resized));
        assert!(!slot.record_fit(resized));
    }
}
