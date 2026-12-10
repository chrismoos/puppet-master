//! Files dropped on a session, as the dashboard's `SessionDropZone` takes
//! them: the daemon stores each one on the host running the session and
//! types its path into the shown terminal, so nothing here writes to the
//! terminal itself.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use super::dashed::dashed;
use super::design::{self, Design};
use super::shell::txt;
use crate::{App, Message};
use iced::widget::{container, row, space};
use iced::{Border, Element, Fill, FillPortion, Task};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

/// Matches the daemon's own limit, so an oversized file is refused before
/// its bytes cross the network.
pub const SESSION_DROP_FILE_MAX: u64 = 10 * 1024 * 1024;
const BYTES_PER_MB: u64 = 1024 * 1024;
/// How long a refusal stays on screen. Long enough to read a filename.
const FAILED_NOTICE_MS: i64 = 8_000;
const NOTHING_STORED: &str = "nothing in that drop could be stored";
static IDLE: State = State::Idle;

const CARD_PADDING: [f32; 2] = [10.0, 16.0];
const CARD_BORDER: f32 = 1.0;
const OUTLINE_WIDTH: f32 = 2.0;
/// `outline-offset: -8px` puts the 2px outline's outer edge 6px in.
const OUTLINE_INSET: f32 = 6.0;
const CARD_SIDE_PORTION: u16 = 1;
/// The card's `max-width: 80%` against a side portion on each edge.
const CARD_PORTION: u16 = 8;

#[derive(Debug, Clone)]
pub enum Event {
    Hovered,
    Left,
    Dropped(PathBuf),
    /// Asks where the pointer is while a file is over the window.
    Poll,
    /// Where the pointer is, if the platform can say.
    Pointer(Option<iced::Point>),
    Start,
    Finished(Result<Stored, String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub session: u64,
    pub terminal: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub path: String,
    /// False when the file was stored but its path did not reach the
    /// terminal, which `detail` then explains.
    pub typed: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Idle,
    Over,
    Uploading {
        name: String,
        done: usize,
        total: usize,
    },
    Failed {
        reason: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Directory,
    Empty,
    Oversized,
    File,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
    pub target: Target,
    pub path: PathBuf,
    pub name: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub directories: usize,
    pub empty: Vec<String>,
    pub oversized: Vec<String>,
}

#[derive(Debug, Default)]
struct Batch {
    done: usize,
    total: usize,
    skipped: Skipped,
}

/// One drop's files in flight, stored one after another because each path
/// is typed where the cursor is and two at once could interleave.
#[derive(Debug)]
pub struct Drops {
    state: State,
    failed_at: i64,
    queue: VecDeque<Upload>,
    batch: Option<Batch>,
    uploading: Option<Target>,
    starting: bool,
    shown_for: Option<u64>,
    hovering: bool,
    over_area: bool,
}

impl Default for Drops {
    fn default() -> Self {
        Self {
            state: State::Idle,
            failed_at: 0,
            queue: VecDeque::new(),
            batch: None,
            uploading: None,
            starting: false,
            shown_for: None,
            hovering: false,
            over_area: false,
        }
    }
}

impl Drops {
    pub fn state(&self) -> &State {
        &self.state
    }

    /// Whether a file is over the window, which keeps the pointer polled.
    pub fn hovering(&self) -> bool {
        self.hovering
    }

    /// The overlay state for `session`, which leaves a notice from another
    /// session's drop where it was made.
    pub fn state_for(&self, session: u64) -> &State {
        match &self.state {
            State::Uploading { .. } | State::Failed { .. }
                if self.shown_for.is_some_and(|shown| shown != session) =>
            {
                &IDLE
            }
            state => state,
        }
    }

    pub fn hovered(&mut self, target: Option<Target>) {
        let Some(target) = target else {
            return;
        };
        if !matches!(self.state, State::Uploading { .. }) {
            self.state = State::Over;
            self.shown_for = Some(target.session);
        }
    }

    pub fn left(&mut self) {
        if self.state == State::Over {
            self.state = State::Idle;
        }
    }

    /// Records one dropped file and reports whether the queue needs a
    /// start. The start is deferred so every file of one drop is counted
    /// before the first is stored.
    pub fn dropped(&mut self, target: Option<Target>, path: PathBuf, kind: Kind) -> bool {
        let Some(target) = target else {
            self.left();
            return false;
        };
        let name = file_name(&path);
        let batch = self.batch.get_or_insert_with(Batch::default);
        match kind {
            Kind::Directory => batch.skipped.directories += 1,
            Kind::Empty => batch.skipped.empty.push(name),
            Kind::Oversized => batch.skipped.oversized.push(name),
            Kind::File => {
                batch.total += 1;
                self.queue.push_back(Upload { target, path, name });
            }
        }
        self.shown_for = Some(target.session);
        if self.uploading.is_some() {
            if let State::Uploading { total, .. } = &mut self.state {
                *total = batch.total;
            }
            return false;
        }
        if self.state == State::Over {
            self.state = State::Idle;
        }
        !std::mem::replace(&mut self.starting, true)
    }

    pub fn start(&mut self, now: i64) -> Option<Upload> {
        self.starting = false;
        if self.uploading.is_some() || (self.batch.is_none() && self.queue.is_empty()) {
            return None;
        }
        self.next(now)
    }

    pub fn finished(&mut self, outcome: Result<Stored, String>, now: i64) -> Option<Upload> {
        self.uploading = None;
        match outcome {
            Ok(stored) if stored.typed => {
                if let Some(batch) = &mut self.batch {
                    batch.done += 1;
                }
                self.next(now)
            }
            Ok(stored) => {
                self.fail(
                    format!("stored at {}, but {}", stored.path, stored.detail),
                    now,
                );
                None
            }
            Err(reason) => {
                self.fail(reason, now);
                None
            }
        }
    }

    pub fn tick(&mut self, now: i64) {
        if matches!(self.state, State::Failed { .. }) && now - self.failed_at >= FAILED_NOTICE_MS {
            self.state = State::Idle;
        }
    }

    fn next(&mut self, now: i64) -> Option<Upload> {
        let batch = self.batch.get_or_insert_with(Batch::default);
        if let Some(upload) = self.queue.pop_front() {
            self.state = State::Uploading {
                name: upload.name.clone(),
                done: batch.done,
                total: batch.total,
            };
            self.shown_for = Some(upload.target.session);
            self.uploading = Some(upload.target);
            return Some(upload);
        }
        let batch = self.batch.take().unwrap_or_default();
        let skipped = skipped_reason(&batch.skipped);
        if batch.total == 0 {
            self.fail(
                if skipped.is_empty() {
                    NOTHING_STORED.to_owned()
                } else {
                    skipped
                },
                now,
            );
        } else if !skipped.is_empty() {
            self.fail(skipped, now);
        } else {
            self.state = State::Idle;
        }
        None
    }

    fn fail(&mut self, reason: String, now: i64) {
        self.queue.clear();
        self.batch = None;
        self.state = State::Failed { reason };
        self.failed_at = now;
    }
}

/// The session a drop goes to and the terminal its path is typed into:
/// the one on screen, as the dashboard's session view picks it.
pub fn target(session: Option<u64>, accepting: bool, shown: Option<u64>) -> Option<Target> {
    session.filter(|_| accepting).map(|session| Target {
        session,
        terminal: shown,
    })
}

/// What a dropped path offers. A directory is refused because a drop
/// carries its entries rather than an archive, and an empty file has
/// nothing to store.
pub fn classify(is_dir: bool, len: u64) -> Kind {
    if is_dir {
        Kind::Directory
    } else if len == 0 {
        Kind::Empty
    } else if len > SESSION_DROP_FILE_MAX {
        Kind::Oversized
    } else {
        Kind::File
    }
}

pub fn status_text(state: &State) -> String {
    match state {
        State::Idle => String::new(),
        State::Over => "Drop here to insert file path for agent".into(),
        State::Uploading { name, done, total } if *total > 1 => {
            format!("Storing {name} ({} of {total})…", done + 1)
        }
        State::Uploading { name, .. } => format!("Storing {name}…"),
        State::Failed { reason } => reason.clone(),
    }
}

/// The one-line reason for what a drop refused to take, or empty when it
/// took everything.
pub fn skipped_reason(skipped: &Skipped) -> String {
    let mut parts = Vec::new();
    match skipped.directories {
        0 => {}
        1 => parts.push("a folder was skipped".to_owned()),
        count => parts.push(format!("{count} folders were skipped")),
    }
    if !skipped.empty.is_empty() {
        let verb = if skipped.empty.len() == 1 {
            "is"
        } else {
            "are"
        };
        parts.push(format!("{} {verb} empty", skipped.empty.join(", ")));
    }
    if !skipped.oversized.is_empty() {
        parts.push(format!(
            "{} is over the {} MB limit",
            skipped.oversized.join(", "),
            SESSION_DROP_FILE_MAX / BYTES_PER_MB
        ));
    }
    parts.join(", ")
}

pub fn request_path(target: Target, filename: &str) -> String {
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query.append_pair("filename", filename);
    if let Some(terminal) = target.terminal {
        query.append_pair("terminal", &terminal.to_string());
    }
    format!("api/sessions/{}/drops?{}", target.session, query.finish())
}

/// The daemon's reply to a drop, worded as the dashboard words it.
pub fn stored(status: u16, body: &serde_json::Value) -> Result<Stored, String> {
    let field = |key: &str| body.get(key).and_then(serde_json::Value::as_str);
    if !(200..300).contains(&status) {
        return Err(field("error")
            .filter(|error| !error.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("the file could not be stored ({status})")));
    }
    Ok(Stored {
        path: field("path").unwrap_or_default().to_owned(),
        typed: body
            .get("typed")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        detail: field("detail").unwrap_or_default().to_owned(),
    })
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

#[cfg(not(target_arch = "wasm32"))]
fn inspect(path: &Path) -> Kind {
    std::fs::metadata(path).map_or(Kind::File, |meta| classify(meta.is_dir(), meta.len()))
}

#[cfg(target_arch = "wasm32")]
fn inspect(_: &Path) -> Kind {
    Kind::File
}

#[cfg(not(target_arch = "wasm32"))]
fn read(path: PathBuf, name: String) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = std::fs::File::open(&path).map_err(|e| format!("{name} could not be read: {e}"))?;
    let mut bytes = Vec::new();
    file.take(SESSION_DROP_FILE_MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{name} could not be read: {e}"))?;
    if bytes.len() as u64 > SESSION_DROP_FILE_MAX {
        return Err(skipped_reason(&Skipped {
            oversized: vec![name],
            ..Skipped::default()
        }));
    }
    Ok(bytes)
}

impl App {
    fn drop_target(&self) -> Option<Target> {
        let accepting = !self.login
            && self.ui.route == super::state::Route::Sessions
            && self.ui.overlay.is_none()
            && !self.missing_session()
            && self.ended_agent().is_none()
            && self
                .session
                .is_some_and(|session| self.workspaces.contains_key(&session));
        let shown = self
            .session
            .and_then(|session| self.layout_root(session))
            .map(|terminal| terminal.id);
        target(self.session, accepting, shown)
    }

    pub fn file_drop(&mut self, event: Event) -> Task<Message> {
        let now = super::state::now();
        let upload = match event {
            Event::Hovered => {
                let first = !std::mem::replace(&mut self.ui.file_drop.hovering, true);
                if first {
                    self.ui.file_drop.over_area = false;
                    return Task::done(Message::FileDrop(Event::Poll));
                }
                None
            }
            Event::Poll => return self.poll_drag_pointer(),
            Event::Pointer(pointer) => {
                if !self.ui.file_drop.hovering {
                    return Task::none();
                }
                #[cfg(not(target_arch = "wasm32"))]
                let over = super::drag_pointer::inside(pointer, super::drag_pointer::area());
                #[cfg(target_arch = "wasm32")]
                let over = pointer.is_none();
                self.ui.file_drop.over_area = over;
                if over {
                    self.ui.file_drop.hovered(self.drop_target());
                } else {
                    self.ui.file_drop.left();
                }
                None
            }
            Event::Left => {
                self.ui.file_drop.hovering = false;
                self.ui.file_drop.over_area = false;
                self.ui.file_drop.left();
                None
            }
            Event::Dropped(path) => {
                self.ui.file_drop.hovering = false;
                let target = self.drop_target().filter(|_| self.ui.file_drop.over_area);
                let kind = if target.is_some() {
                    inspect(&path)
                } else {
                    Kind::File
                };
                if self.ui.file_drop.dropped(target, path, kind) {
                    return Task::done(Message::FileDrop(Event::Start));
                }
                None
            }
            Event::Start => self.ui.file_drop.start(now),
            Event::Finished(outcome) => self.ui.file_drop.finished(outcome, now),
        };
        upload.map_or_else(Task::none, |upload| self.store_drop(upload))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn poll_drag_pointer(&self) -> Task<Message> {
        let Some(window) = self.window else {
            return Task::done(Message::FileDrop(Event::Pointer(None)));
        };
        iced::window::run(window, super::drag_pointer::query).then(move |position| {
            iced::window::scale_factor(window).map(move |scale| {
                Message::FileDrop(Event::Pointer(
                    position.map(|position| position.logical(scale)),
                ))
            })
        })
    }

    #[cfg(target_arch = "wasm32")]
    fn poll_drag_pointer(&self) -> Task<Message> {
        Task::done(Message::FileDrop(Event::Pointer(None)))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn store_drop(&self, upload: Upload) -> Task<Message> {
        let Upload { target, path, name } = upload;
        let request = self
            .backend
            .post_bytes(request_path(target, &name), move || read(path, name));
        Task::perform(request, |reply| {
            Message::FileDrop(Event::Finished(
                reply.and_then(|(status, body)| stored(status, &body)),
            ))
        })
    }

    #[cfg(target_arch = "wasm32")]
    fn store_drop(&self, upload: Upload) -> Task<Message> {
        let _ = upload;
        Task::done(Message::FileDrop(Event::Finished(Err(
            "dropped files are stored by the desktop app".into(),
        ))))
    }
}

/// `.term-drop-overlay` over the session's terminals, with its
/// `.term-drop-card` reporting what the drop is doing.
pub fn overlay<'a>(d: Design, state: &State) -> Option<Element<'a, Message>> {
    if *state == State::Idle {
        return None;
    }
    let edge = if matches!(state, State::Failed { .. }) {
        d.color("danger-line")
    } else {
        d.color("line")
    };
    let card = container(
        txt(d, status_text(state), d.px("base-font-size"))
            .color(d.color("bright"))
            .align_x(iced::Center),
    )
    .padding(design::inside_border(CARD_PADDING, CARD_BORDER))
    .style(move |_| container::Style {
        background: Some(d.color("panel").into()),
        border: Border {
            color: edge,
            width: CARD_BORDER,
            radius: d.px("radius-box").into(),
        },
        ..Default::default()
    });
    let centered = container(
        row![
            space::horizontal().width(FillPortion(CARD_SIDE_PORTION)),
            container(card).center_x(FillPortion(CARD_PORTION)),
            space::horizontal().width(FillPortion(CARD_SIDE_PORTION)),
        ]
        .align_y(iced::Center),
    )
    .center(Fill);
    if *state != State::Over {
        return Some(centered.into());
    }
    Some(
        container(dashed(centered, d.color("blue"), OUTLINE_WIDTH))
            .padding(OUTLINE_INSET)
            .width(Fill)
            .height(Fill)
            .style(move |_| container::Style {
                background: Some(d.color("scrim").into()),
                ..Default::default()
            })
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SESSION: u64 = 7;
    const TERMINAL: u64 = 42;
    const NOW: i64 = 1_000;

    fn target_here() -> Option<Target> {
        Some(Target {
            session: SESSION,
            terminal: Some(TERMINAL),
        })
    }

    fn typed(path: &str) -> Result<Stored, String> {
        Ok(Stored {
            path: path.into(),
            typed: true,
            detail: String::new(),
        })
    }

    #[test]
    fn a_drop_goes_to_the_shown_terminal_only_while_the_session_view_accepts_it() {
        assert_eq!(target(Some(SESSION), true, Some(TERMINAL)), target_here());
        assert_eq!(
            target(Some(SESSION), true, None),
            Some(Target {
                session: SESSION,
                terminal: None
            })
        );
        assert_eq!(target(Some(SESSION), false, Some(TERMINAL)), None);
        assert_eq!(target(None, true, Some(TERMINAL)), None);
    }

    #[test]
    fn classify_refuses_directories_empty_and_oversized_files_and_takes_any_type() {
        assert_eq!(classify(true, 4096), Kind::Directory);
        assert_eq!(classify(false, 0), Kind::Empty);
        assert_eq!(classify(false, SESSION_DROP_FILE_MAX + 1), Kind::Oversized);
        assert_eq!(classify(false, SESSION_DROP_FILE_MAX), Kind::File);
        assert_eq!(classify(false, 1), Kind::File);
    }

    #[test]
    fn status_text_matches_the_dashboard_copy() {
        assert_eq!(status_text(&State::Idle), "");
        assert_eq!(
            status_text(&State::Over),
            "Drop here to insert file path for agent"
        );
        assert_eq!(
            status_text(&State::Uploading {
                name: "shot.png".into(),
                done: 0,
                total: 1
            }),
            "Storing shot.png…"
        );
        assert_eq!(
            status_text(&State::Uploading {
                name: "b.png".into(),
                done: 1,
                total: 3
            }),
            "Storing b.png (2 of 3)…"
        );
        assert_eq!(
            status_text(&State::Failed {
                reason: "refused".into()
            }),
            "refused"
        );
    }

    #[test]
    fn skipped_reason_names_folders_empty_and_oversized_files() {
        assert_eq!(skipped_reason(&Skipped::default()), "");
        assert_eq!(
            skipped_reason(&Skipped {
                directories: 1,
                ..Skipped::default()
            }),
            "a folder was skipped"
        );
        assert_eq!(
            skipped_reason(&Skipped {
                directories: 2,
                empty: vec!["a.txt".into()],
                oversized: vec!["big.mov".into(), "huge.iso".into()],
            }),
            "2 folders were skipped, a.txt is empty, big.mov, huge.iso is over the 10 MB limit"
        );
    }

    #[test]
    fn request_path_encodes_the_filename_and_names_the_terminal_when_known() {
        assert_eq!(
            request_path(target_here().unwrap(), "my shot&1.png"),
            "api/sessions/7/drops?filename=my+shot%261.png&terminal=42"
        );
        assert_eq!(
            request_path(
                Target {
                    session: SESSION,
                    terminal: None
                },
                "a.png"
            ),
            "api/sessions/7/drops?filename=a.png"
        );
    }

    #[test]
    fn stored_reads_the_reply_and_words_refusals_like_the_dashboard() {
        let reply =
            serde_json::json!({"path":"/host/drops/session-7/a.png","typed":true,"detail":""});
        assert_eq!(stored(201, &reply), typed("/host/drops/session-7/a.png"));
        assert_eq!(
            stored(413, &serde_json::json!({"error":"too big"})),
            Err("too big".into())
        );
        assert_eq!(
            stored(502, &serde_json::Value::Null),
            Err("the file could not be stored (502)".into())
        );
        assert_eq!(
            stored(201, &serde_json::json!({})).map(|stored| stored.typed),
            Ok(false)
        );
    }

    #[test]
    fn hovering_shows_the_overlay_only_with_a_target_and_leaving_clears_it() {
        let mut drops = Drops::default();
        drops.hovered(None);
        assert_eq!(drops.state(), &State::Idle);
        drops.hovered(target_here());
        assert_eq!(drops.state(), &State::Over);
        drops.left();
        assert_eq!(drops.state(), &State::Idle);
    }

    #[test]
    fn a_drop_without_a_target_is_ignored() {
        let mut drops = Drops::default();
        drops.hovered(target_here());
        assert!(!drops.dropped(None, "a.png".into(), Kind::File));
        assert_eq!(drops.state(), &State::Idle);
        assert_eq!(drops.start(NOW), None);
    }

    #[test]
    fn files_of_one_drop_are_stored_in_order_one_at_a_time() {
        let mut drops = Drops::default();
        assert!(drops.dropped(target_here(), "/tmp/a.png".into(), Kind::File));
        assert!(!drops.dropped(target_here(), "/tmp/b.png".into(), Kind::File));
        let first = drops.start(NOW).unwrap();
        assert_eq!(first.name, "a.png");
        assert_eq!(first.target, target_here().unwrap());
        assert_eq!(
            drops.state(),
            &State::Uploading {
                name: "a.png".into(),
                done: 0,
                total: 2
            }
        );
        assert_eq!(drops.start(NOW), None);
        let second = drops.finished(typed("/x/a.png"), NOW).unwrap();
        assert_eq!(second.name, "b.png");
        assert_eq!(
            drops.state(),
            &State::Uploading {
                name: "b.png".into(),
                done: 1,
                total: 2
            }
        );
        assert_eq!(drops.finished(typed("/x/b.png"), NOW), None);
        assert_eq!(drops.state(), &State::Idle);
    }

    #[test]
    fn a_file_dropped_mid_upload_joins_the_queue_and_the_count() {
        let mut drops = Drops::default();
        drops.dropped(target_here(), "a.png".into(), Kind::File);
        drops.start(NOW).unwrap();
        assert!(!drops.dropped(target_here(), "b.png".into(), Kind::File));
        assert_eq!(
            drops.state(),
            &State::Uploading {
                name: "a.png".into(),
                done: 0,
                total: 2
            }
        );
        drops.hovered(target_here());
        assert!(matches!(drops.state(), State::Uploading { .. }));
    }

    #[test]
    fn skipped_files_are_reported_once_the_rest_are_stored() {
        let mut drops = Drops::default();
        drops.dropped(target_here(), "folder".into(), Kind::Directory);
        drops.dropped(target_here(), "a.png".into(), Kind::File);
        drops.dropped(target_here(), "big.mov".into(), Kind::Oversized);
        assert_eq!(drops.start(NOW).unwrap().name, "a.png");
        assert_eq!(drops.finished(typed("/x/a.png"), NOW), None);
        assert_eq!(
            drops.state(),
            &State::Failed {
                reason: "a folder was skipped, big.mov is over the 10 MB limit".into()
            }
        );
    }

    #[test]
    fn a_drop_with_nothing_storable_fails_with_the_reason() {
        let mut drops = Drops::default();
        assert!(drops.dropped(target_here(), "folder".into(), Kind::Directory));
        assert_eq!(drops.start(NOW), None);
        assert_eq!(
            drops.state(),
            &State::Failed {
                reason: "a folder was skipped".into()
            }
        );
    }

    #[test]
    fn a_refusal_or_an_untyped_path_stops_the_rest_of_the_drop() {
        let mut drops = Drops::default();
        drops.dropped(target_here(), "a.png".into(), Kind::File);
        drops.dropped(target_here(), "b.png".into(), Kind::File);
        drops.start(NOW).unwrap();
        assert_eq!(drops.finished(Err("too big".into()), NOW), None);
        assert_eq!(
            drops.state(),
            &State::Failed {
                reason: "too big".into()
            }
        );
        assert_eq!(drops.start(NOW), None);

        let mut drops = Drops::default();
        drops.dropped(target_here(), "a.png".into(), Kind::File);
        drops.start(NOW).unwrap();
        let untyped = Ok(Stored {
            path: "/x/a.png".into(),
            typed: false,
            detail: "the terminal is not running".into(),
        });
        assert_eq!(drops.finished(untyped, NOW), None);
        assert_eq!(
            drops.state(),
            &State::Failed {
                reason: "stored at /x/a.png, but the terminal is not running".into()
            }
        );
    }

    #[test]
    fn a_refusal_clears_after_the_notice_and_a_new_hover_replaces_it() {
        let mut drops = Drops::default();
        drops.dropped(target_here(), "a.png".into(), Kind::File);
        drops.start(NOW).unwrap();
        drops.finished(Err("refused".into()), NOW);
        drops.tick(NOW + FAILED_NOTICE_MS - 1);
        assert!(matches!(drops.state(), State::Failed { .. }));
        drops.tick(NOW + FAILED_NOTICE_MS);
        assert_eq!(drops.state(), &State::Idle);

        drops.dropped(target_here(), "a.png".into(), Kind::File);
        drops.start(NOW).unwrap();
        drops.finished(Err("refused".into()), NOW);
        drops.hovered(target_here());
        assert_eq!(drops.state(), &State::Over);
    }

    #[test]
    fn progress_and_refusals_stay_with_the_session_that_was_dropped_on() {
        let mut drops = Drops::default();
        drops.dropped(target_here(), "a.png".into(), Kind::File);
        drops.start(NOW).unwrap();
        assert!(matches!(drops.state_for(SESSION), State::Uploading { .. }));
        assert_eq!(drops.state_for(SESSION + 1), &State::Idle);
    }
}
