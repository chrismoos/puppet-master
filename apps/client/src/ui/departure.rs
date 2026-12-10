use super::state::Request;
use crate::{App, Message};
use iced::Task;

const UNSAVED_STATUS_PREFIX: &str = "Review drafts remain unsaved:";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    Close,
    Logout,
    Disconnect,
}
impl App {
    pub fn request_departure(&mut self, destination: Destination) {
        if self.ui.departure.is_some()
            || (destination == Destination::Logout
                && self
                    .ui
                    .requests
                    .values()
                    .any(|request| matches!(request, Request::Logout)))
        {
            return;
        }
        self.ui.departure = Some(destination);
        if self.status.starts_with(UNSAVED_STATUS_PREFIX) {
            self.status.clear();
        }
        self.retry_review_drafts();
    }
    pub fn poll_departure(&mut self) -> Task<Message> {
        let Some(destination) = self.ui.departure else {
            if self.status.starts_with(UNSAVED_STATUS_PREFIX)
                && !self.review_drafts_unsaved()
                && !self.review_comments_pending()
                && !self.review_actions_pending()
            {
                self.status.clear();
            }
            return Task::none();
        };
        self.flush_review_drafts_now();
        let failure = self.review_draft_failure().map(str::to_owned).or_else(|| {
            (!self.online
                && (self.review_drafts_unsaved()
                    || self.review_comments_pending()
                    || self.review_actions_pending()))
            .then(|| "The controller is disconnected.".into())
        });
        if let Some(error) = failure {
            self.ui.departure = None;
            self.status=format!("{UNSAVED_STATUS_PREFIX} {error} Reconnect or retry saving before closing or signing out.");
            return Task::none();
        }
        if self
            .ui
            .requests
            .values()
            .any(|request| matches!(request, Request::Logout))
        {
            return Task::none();
        }
        if self.review_drafts_unsaved()
            || self.review_comments_pending()
            || self.review_actions_pending()
        {
            return Task::none();
        }
        self.ui.departure = None;
        match destination {
            Destination::Close => {
                if self.capture_terminal_scroll() {
                    self.save_session_memory();
                }
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(window) = self.window {
                    return super::window_size::persist(window, self.ui.viewport).then(|()| {
                        super::local_preferences::flush();
                        iced::exit()
                    });
                }
                super::local_preferences::flush();
                iced::exit()
            }
            Destination::Logout => {
                self.api(Request::Logout, "POST", "api/logout", None);
                Task::none()
            }
            Destination::Disconnect => {
                self.clear_controller_state();
                Task::none()
            }
        }
    }
    pub fn clear_controller_state(&mut self) {
        let close = self
            .ui
            .departure
            .filter(|destination| *destination == Destination::Close);
        let system_dark = self.ui.system_dark;
        let viewport = self.ui.viewport;
        self.backend.disconnect();
        #[cfg(target_arch = "wasm32")]
        super::web_notifications::clear();
        self.login = true;
        self.online = false;
        self.pending = false;
        self.password.clear();
        self.status.clear();
        self.slots.clear();
        self.workspaces.clear();
        self.ui = super::state::Ui::default();
        self.ui.system_dark = system_dark;
        self.ui.viewport = viewport;
        self.ui.departure = close;
        self.data = super::data::Data::default();
        self.buckets.clear();
        self.projects.clear();
        self.sessions.clear();
        self.terminals.clear();
        self.recent.clear();
        self.warm = crate::warm::Cache::default();
        self.layout_edits.clear();
        self.states.clear();
        self.bucket = None;
        self.session = None;
        self.rows = std::sync::Arc::new(Vec::new());
        self.show_ended = false;
        self.apply_preferences();
    }
}
