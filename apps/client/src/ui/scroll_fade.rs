use super::{design::ScrollbarWeight, state::Action};
use crate::Message;
use iced::widget::{scrollable, Scrollable};
use iced::{Task, Theme};
use std::collections::HashMap;

/// How long a scroll area's thumb stays visible after its content last moved.
pub const HIDE_AFTER_MS: u64 = 1000;

/// Scroll areas keyed by a stable name, remembering where each one sits and when it last moved.
#[derive(Debug, Default)]
pub struct Activity {
    offsets: HashMap<&'static str, (f32, f32)>,
    moved: HashMap<&'static str, i64>,
}

impl Activity {
    /// Records a reported offset and returns true when the thumb just became visible.
    pub fn record(&mut self, area: &'static str, offset: (f32, f32), now: i64) -> bool {
        let previous = self.offsets.insert(area, offset);
        if previous.is_none_or(|previous| previous == offset) {
            return false;
        }
        self.moved.insert(area, now).is_none()
    }

    pub fn shown(&self, area: &str) -> bool {
        self.moved.contains_key(area)
    }

    /// Hides the area's thumb once it has been still long enough, or returns how many more milliseconds to wait.
    pub fn settle(&mut self, area: &'static str, now: i64) -> Option<u64> {
        let moved = *self.moved.get(area)?;
        let remaining = moved + HIDE_AFTER_MS as i64 - now;
        if remaining > 0 {
            return Some(remaining as u64);
        }
        self.moved.remove(area);
        None
    }

    /// Hides every thumb that outlived its delay, in case a settle timer was lost.
    pub fn sweep(&mut self, now: i64) {
        self.moved
            .retain(|_, moved| now - *moved < HIDE_AFTER_MS as i64);
    }
}

pub fn settle_after(area: &'static str, wait_ms: u64) -> Task<Message> {
    Task::perform(wait(wait_ms), move |()| {
        Message::Ui(Action::ScrollSettle(area))
    })
}

async fn wait(ms: u64) {
    #[cfg(not(target_arch = "wasm32"))]
    tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
    #[cfg(target_arch = "wasm32")]
    gloo_timers::future::TimeoutFuture::new(ms as u32).await;
}

pub fn style(
    activity: &Activity,
    area: &'static str,
) -> impl Fn(&Theme, scrollable::Status) -> scrollable::Style + Copy + 'static {
    weighted_style(activity, area, ScrollbarWeight::Quiet)
}

pub fn weighted_style(
    activity: &Activity,
    area: &'static str,
    weight: ScrollbarWeight,
) -> impl Fn(&Theme, scrollable::Status) -> scrollable::Style + Copy + 'static {
    let shown = activity.shown(area);
    move |theme, status| super::design::weighted_overlay_scrollbar(theme, status, shown, weight)
}

/// Gives a scrollable an overlay thumb that shows while `area` scrolls and hides after a still second.
pub fn fade<'a>(
    activity: &Activity,
    area: &'static str,
    scroll: Scrollable<'a, Message>,
) -> Scrollable<'a, Message> {
    scroll
        .on_scroll(move |viewport| {
            let offset = viewport.absolute_offset();
            Message::Ui(Action::Scrolled(area, (offset.x, offset.y)))
        })
        .style(style(activity, area))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: &str = "test.area";
    const START: i64 = 10_000;

    #[test]
    fn first_report_only_learns_the_offset() {
        let mut activity = Activity::default();
        assert!(!activity.record(AREA, (0.0, 0.0), START));
        assert!(!activity.shown(AREA));
        assert!(!activity.record(AREA, (0.0, 0.0), START + 10));
        assert!(!activity.shown(AREA));
    }

    #[test]
    fn moving_shows_the_thumb_and_schedules_once() {
        let mut activity = Activity::default();
        activity.record(AREA, (0.0, 0.0), START);
        assert!(activity.record(AREA, (0.0, 40.0), START + 10));
        assert!(activity.shown(AREA));
        assert!(!activity.record(AREA, (0.0, 80.0), START + 20));
        assert!(activity.shown(AREA));
    }

    #[test]
    fn thumb_hides_a_second_after_the_last_movement() {
        let mut activity = Activity::default();
        activity.record(AREA, (0.0, 0.0), START);
        activity.record(AREA, (0.0, 40.0), START);
        activity.record(AREA, (0.0, 80.0), START + 400);
        assert_eq!(
            activity.settle(AREA, START + HIDE_AFTER_MS as i64),
            Some(400)
        );
        assert!(activity.shown(AREA));
        assert_eq!(
            activity.settle(AREA, START + 400 + HIDE_AFTER_MS as i64),
            None
        );
        assert!(!activity.shown(AREA));
        assert!(activity.record(AREA, (0.0, 0.0), START + 5_000));
    }

    #[test]
    fn settling_an_idle_area_does_nothing() {
        let mut activity = Activity::default();
        assert_eq!(activity.settle(AREA, START), None);
    }

    #[test]
    fn sweep_hides_only_expired_areas() {
        const OTHER: &str = "test.other";
        let mut activity = Activity::default();
        for area in [AREA, OTHER] {
            activity.record(area, (0.0, 0.0), START);
        }
        activity.record(AREA, (0.0, 10.0), START);
        activity.record(OTHER, (0.0, 10.0), START + 600);
        activity.sweep(START + HIDE_AFTER_MS as i64);
        assert!(!activity.shown(AREA));
        assert!(activity.shown(OTHER));
    }
}
