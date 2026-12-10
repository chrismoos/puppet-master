const REPORT_INTERVAL_MS: i64 = 30_000;

#[derive(Default)]
pub struct Reporter {
    reported_at: Option<i64>,
}

impl Reporter {
    pub fn should_report(&mut self, visible: bool, now: i64) -> bool {
        if !visible
            || self.reported_at.is_some_and(|previous| {
                now >= previous && now.saturating_sub(previous) < REPORT_INTERVAL_MS
            })
        {
            return false;
        }
        self.reported_at = Some(now);
        true
    }
}

pub fn visible() -> bool {
    #[cfg(target_arch = "wasm32")]
    return web_sys::window()
        .and_then(|window| window.document())
        .is_some_and(|document| !document.hidden());
    #[cfg(not(target_arch = "wasm32"))]
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interaction_not_presence_reports_activity_at_most_once_per_interval() {
        let mut reporter = Reporter::default();
        assert!(!reporter.should_report(false, 1_000));
        assert!(reporter.should_report(true, 1_000));
        assert!(!reporter.should_report(true, 30_999));
        assert!(!reporter.should_report(false, 31_000));
        assert!(reporter.should_report(true, 31_000));
    }
}
