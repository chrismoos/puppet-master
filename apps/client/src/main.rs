#[cfg(not(target_arch = "wasm32"))]
mod backend;
#[cfg(target_arch = "wasm32")]
#[path = "web_backend.rs"]
mod backend;
mod geometry;
mod gpu;
mod history;
mod http_error;
mod keys;
#[cfg(any(target_os = "macos", test))]
mod page_layering;
#[cfg(target_arch = "wasm32")]
mod page_pane;
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[path = "native_page_pane.rs"]
mod page_pane;
mod pane_layout;
mod pane_tree;
use pane_layout::View as PaneView;
mod browser_pane;
mod client_update;
mod slot;
mod terminal_widget;
mod ui;
mod warm;

use backend::{Backend, Event, Slot};
use futures::StreamExt;
use iced::widget::{column, container};
use iced::{keyboard, Element, Fill, Subscription, Task, Theme};
use pm_native_terminal::stream::Event as TerminalEvent;
use pm_protocol::domain::{
    Bucket, Event as ControlEvent, Project, ServerMsg, Session, Terminal, TerminalKind,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{atomic::Ordering, Arc};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;
use ui::controls::button;

const MAX_HOT_TERMINALS: usize = 8;
/// The first wait before reopening a terminal stream that closed.
const RECONNECT_MIN_MS: u64 = 250;
/// The longest wait between reopening attempts.
const RECONNECT_MAX_MS: u64 = 4_000;
const RECONNECT_BACKOFF: u64 = 2;
/// The controller refused the session, which signing in again resolves.
const CLOSE_UNAUTHENTICATED: u16 = 4401;
/// The worker's terminal engine differs, which only updating it resolves.
const CLOSE_INCOMPATIBLE: u16 = 4412;
/// The client's terminal engine is older than the controller's.
const CLOSE_OUTDATED: u16 = 4413;

/// Whether a stream closed with `code` should be reopened on its own.
fn reconnects(code: Option<u16>) -> bool {
    !matches!(
        code,
        Some(CLOSE_UNAUTHENTICATED | CLOSE_INCOMPATIBLE | CLOSE_OUTDATED)
    )
}

async fn wait_ms(ms: u64) {
    #[cfg(not(target_arch = "wasm32"))]
    tokio::time::sleep(Duration::from_millis(ms)).await;
    #[cfg(target_arch = "wasm32")]
    gloo_timers::future::TimeoutFuture::new(ms as u32).await;
}
#[derive(Default, Clone)]
struct Options {
    controller: String,
    username: String,
    password_env: Option<String>,
    session: Option<u64>,
    web_session_view: Option<WebSessionView>,
    web_review: Option<(u64, ui::reviews::Target)>,
    web_approval: Option<ui::approvals::WebRoute>,
    #[cfg(not(target_arch = "wasm32"))]
    capture: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    exit_after: Option<u64>,
    diagnostics: bool,
}
#[cfg(not(target_arch = "wasm32"))]
fn options() -> Options {
    let mut o = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--controller" => o.controller = args.next().unwrap_or_default(),
            "--username" => o.username = args.next().unwrap_or_default(),
            "--password-env" => o.password_env = args.next(),
            "--session" => o.session = args.next().and_then(|v| v.parse().ok()),
            "--capture" => o.capture = args.next(),
            "--exit-after" => o.exit_after = args.next().and_then(|v| v.parse().ok()),
            "--diagnostics" => o.diagnostics = true,
            "--help" => {
                println!("pm-client [--controller ORIGIN] [--username NAME] [--password-env VARIABLE] [--session ID] [--diagnostics] [--capture PNG] [--exit-after SECONDS]");
                std::process::exit(0)
            }
            _ => {}
        }
    }
    o
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum WebSessionTab {
    Agent,
    Shell(u64),
    Review(u64),
}

#[derive(Clone)]
struct WebSessionView {
    session: u64,
    tab: Option<WebSessionTab>,
    focus: bool,
    review_target: ui::reviews::Target,
}

#[cfg(any(test, target_arch = "wasm32"))]
fn web_session_view(fragment: &str) -> Option<WebSessionView> {
    let (path, query) = fragment.split_once('?').unwrap_or((fragment, ""));
    let session = initial_web_session(path, None)?;
    let mut view = WebSessionView {
        session,
        tab: None,
        focus: false,
        review_target: Default::default(),
    };
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "tab" if view.tab.is_none() => {
                view.tab = match value.as_ref() {
                    "agent" => Some(WebSessionTab::Agent),
                    value => value
                        .strip_prefix("review:")
                        .and_then(|id| id.parse().ok())
                        .map(WebSessionTab::Review)
                        .or_else(|| value.parse().ok().map(WebSessionTab::Shell)),
                };
            }
            "focus" => view.focus = value == "1",
            _ => {}
        }
    }
    Some(view)
}

#[cfg(any(test, target_arch = "wasm32"))]
fn initial_web_session(fragment: &str, query_session: Option<&str>) -> Option<u64> {
    let route = fragment.strip_prefix("#/session/");
    route
        .map(|id| id.split_once('?').map_or(id, |(id, _)| id))
        .filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|id| id.parse().ok())
        .or_else(|| query_session.and_then(|id| id.parse().ok()))
}

fn standalone_web_review(fragment: &str) -> Option<(u64, ui::reviews::Target)> {
    let route = fragment.strip_prefix("#/review/")?;
    let (id, query) = route.split_once('?').unwrap_or((route, ""));
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let mut target = ui::reviews::Target::default();
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "view" if target.view.is_none() && !value.is_empty() => {
                target.view = Some(value.into_owned())
            }
            "file" if target.file.is_none() && !value.is_empty() => {
                target.file = Some(value.into_owned())
            }
            "thread" if target.thread.is_none() => {
                target.thread = value.parse::<u64>().ok().filter(|id| *id != 0)
            }
            _ => {}
        }
    }
    Some((id.parse().ok()?, target))
}

#[cfg(test)]
#[test]
fn browser_startup_recognizes_dashboard_session_links() {
    assert_eq!(initial_web_session("#/session/37", Some("5")), Some(37));
    assert_eq!(
        initial_web_session("#/session/37?tab=agent", None),
        Some(37)
    );
    assert_eq!(initial_web_session("#/workspace/37", Some("5")), Some(5));
    assert_eq!(initial_web_session("#/session/37/other", None), None);
    let view = web_session_view("#/session/37?tab=review%3A9&focus=1").unwrap();
    assert_eq!(view.session, 37);
    assert_eq!(view.tab, Some(WebSessionTab::Review(9)));
    assert!(view.focus);
    assert_eq!(
        web_session_view("#/session/37?tab=8").unwrap().tab,
        Some(WebSessionTab::Shell(8))
    );
}

#[cfg(any(target_arch = "wasm32", test))]
fn controller_base_url(href: &str) -> Option<String> {
    const NEXT_MOUNT_SUFFIX: &str = "/next/";
    let mut base = url::Url::parse(href).ok()?.join(".").ok()?;
    if base.path().ends_with(NEXT_MOUNT_SUFFIX) {
        let trimmed = &base.path()[..base.path().len() - NEXT_MOUNT_SUFFIX.len() + 1];
        let trimmed = trimmed.to_owned();
        base.set_path(&trimmed);
    }
    Some(base.to_string())
}

#[cfg(test)]
#[test]
fn controller_base_url_strips_next_mount_and_keeps_forward_prefix() {
    assert_eq!(
        controller_base_url("https://pm.example/").as_deref(),
        Some("https://pm.example/")
    );
    assert_eq!(
        controller_base_url("https://pm.example/next/").as_deref(),
        Some("https://pm.example/")
    );
    assert_eq!(
        controller_base_url("https://pm.example/forwards/17/next/").as_deref(),
        Some("https://pm.example/forwards/17/")
    );
    assert_eq!(
        controller_base_url("https://pm.example/forwards/17/").as_deref(),
        Some("https://pm.example/forwards/17/")
    );
}

#[cfg(target_arch = "wasm32")]
fn options() -> Options {
    let location = web_sys::window().unwrap().location();
    let params =
        web_sys::UrlSearchParams::new_with_str(&location.search().unwrap_or_default()).unwrap();
    let fragment = location.hash().unwrap_or_default();
    Options {
        controller: params.get("controller").unwrap_or_else(|| {
            controller_base_url(&location.href().unwrap_or_default()).unwrap_or_default()
        }),
        session: initial_web_session(&fragment, params.get("session").as_deref()),
        web_session_view: web_session_view(&fragment),
        web_review: standalone_web_review(&fragment),
        web_approval: ui::approvals::web_route(&fragment),
        ..Options::default()
    }
}

/// Polls the pointer while a file is dragged over the window, since the drag
/// itself reports no position.
fn drag_pointer_poll(app: &App) -> Option<Subscription<Message>> {
    const DRAG_POLL: std::time::Duration = std::time::Duration::from_millis(33);
    app.ui.file_drop.hovering().then(|| {
        iced::time::every(DRAG_POLL).map(|_| Message::FileDrop(ui::file_drop::Event::Poll))
    })
}

/// Clicks on system notifications, which open what they name.
fn notification_clicks() -> Option<Subscription<Message>> {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    return Some(Subscription::run(ui::os_notifications::clicks).map(Message::NotificationClicked));
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    None
}

fn client_update_poll(app: &App) -> Option<Subscription<Message>> {
    #[cfg(not(target_arch = "wasm32"))]
    if app.ui.client_update.auto_check && client_update::updates_enabled() {
        return Some(
            iced::time::every(Duration::from_secs(
                client_update::CLIENT_CHECK_INTERVAL_SECS,
            ))
            .map(|_| Message::Ui(ui::state::Action::CheckClientUpdate)),
        );
    }
    #[cfg(target_arch = "wasm32")]
    let _ = app;
    None
}

/// Keeps GTK turning while a Linux page pane is open, at about display rate.
fn page_pump(_app: &App) -> Option<Subscription<Message>> {
    #[cfg(target_os = "macos")]
    if page_pane::loading() {
        const LOAD_POLL: std::time::Duration = std::time::Duration::from_millis(16);
        return Some(iced::time::every(LOAD_POLL).map(|_| Message::PagePositioned));
    }
    #[cfg(target_os = "linux")]
    if page_pane::open() {
        const PUMP_INTERVAL: std::time::Duration = std::time::Duration::from_millis(16);
        return Some(iced::time::every(PUMP_INTERVAL).map(|_| Message::PumpPages));
    }
    None
}

/// Fragment changes after load, which the browser build follows like the
/// dashboard's router does.
fn web_route_changes() -> Option<Subscription<Message>> {
    #[cfg(target_arch = "wasm32")]
    return Some(Subscription::run(hash_changes));
    #[cfg(not(target_arch = "wasm32"))]
    None
}

#[cfg(target_arch = "wasm32")]
fn hash_changes() -> impl futures::Stream<Item = Message> {
    use wasm_bindgen::JsCast;
    let (sender, receiver) = futures::channel::mpsc::unbounded();
    if let Some(window) = web_sys::window() {
        let listener = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
            let fragment = web_sys::window()
                .and_then(|window| window.location().hash().ok())
                .unwrap_or_default();
            let _ = sender.unbounded_send(Message::HashChanged(fragment));
        });
        let _ = window
            .add_event_listener_with_callback("hashchange", listener.as_ref().unchecked_ref());
        listener.forget();
    }
    receiver
}

fn main() -> iced::Result {
    #[cfg(target_arch = "wasm32")]
    console_error_panic_hook::set_once();
    #[cfg(target_os = "macos")]
    ui::os_notifications::install();
    #[cfg(not(target_arch = "wasm32"))]
    let mode = ui::window_size::load_mode();
    let window = iced::window::Settings {
        #[cfg(not(target_arch = "wasm32"))]
        size: ui::window_size::load(),
        #[cfg(not(target_arch = "wasm32"))]
        fullscreen: mode.fullscreen,
        #[cfg(not(target_arch = "wasm32"))]
        maximized: mode.maximized && !mode.fullscreen,
        #[cfg(target_arch = "wasm32")]
        size: iced::Size::new(1280.0, 820.0),
        #[cfg(not(target_arch = "wasm32"))]
        position: ui::window_size::position(),
        exit_on_close_request: false,
        ..Default::default()
    };
    let result = iced::application(App::boot, App::update, App::view)
        .title("Puppet Master")
        .theme(|app: &App| app.theme.clone())
        .subscription(App::subscription)
        .window(window)
        .settings(iced::Settings {
            default_text_size: iced::Pixels(13.0),
            default_font: ui::design::MONO,
            ..Default::default()
        })
        .font(include_bytes!("../fonts/InterfaceMono-Regular.ttf").as_slice())
        .font(include_bytes!("../fonts/InterfaceMono-Medium.ttf").as_slice())
        .font(include_bytes!("../fonts/InterfaceMono-SemiBold.ttf").as_slice())
        .font(include_bytes!("../fonts/InterfaceMono-Bold.ttf").as_slice())
        .font(include_bytes!("../fonts/InterfaceMono-Italic.ttf").as_slice())
        .font(include_bytes!("../fonts/InterfaceSans-Regular.ttf").as_slice())
        .font(include_bytes!("../fonts/InterfaceSans-Medium.ttf").as_slice())
        .font(include_bytes!("../fonts/InterfaceSans-SemiBold.ttf").as_slice())
        .font(include_bytes!("../fonts/InterfaceSans-Bold.ttf").as_slice())
        .font(include_bytes!("../fonts/InterfaceSymbols-Regular.ttf").as_slice())
        .run();
    ui::local_preferences::flush();
    result
}

fn allocate_browser_frame(
    key: browser_pane::StreamKey,
    frame: iced::widget::image::Handle,
) -> Task<Message> {
    iced_runtime::image::allocate(frame)
        .map(move |allocation| Message::BrowserFrame(key.clone(), allocation.ok()))
}

#[derive(Clone)]
enum Message {
    Ui(ui::state::Action),
    ClientUpdate(client_update::Event),
    Address(String),
    Username(String),
    Password(String),
    Connect,
    CloseRequested,
    Disconnect,
    Backend(Vec<(u64, Event)>),
    Bucket(u64),
    Session(u64),
    Focus(pane_tree::Pane),
    FocusTerminal(u64),
    FocusControl(iced::advanced::widget::Id),
    ResizePanes {
        path: Vec<usize>,
        shares: Vec<f32>,
        done: bool,
    },
    MovePane {
        source: pane_tree::Pane,
        target: pane_tree::Pane,
        position: pane_tree::Position,
    },
    Hide(pane_tree::Pane),
    TogglePaneZoom(pane_tree::Pane),
    BrowserPane(browser_pane::StreamKey, browser_pane::Update),
    BrowserFrame(
        browser_pane::StreamKey,
        Option<iced_runtime::image::Allocation>,
    ),
    RetryBrowserPane(String),
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    PositionPage(String, iced::Rectangle),
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    PagePositioned,
    /// The window moved, which is remembered once it settles.
    WindowMoved,
    /// The launch sign-in took long enough that the login form shows.
    QuietSignInOver,
    /// The window reached the mode the launch restored, or gave up waiting.
    WindowSettled,
    /// The window had reached the restored mode at this frame revision, which
    /// settles the launch if no resize has come since.
    WindowStill(u64),
    /// The window's mode and zoom after a resize while a launch is restoring
    /// fullscreen or zoom.
    WindowModeSeen(iced::window::Mode, bool),
    /// Remembers the window's frame if nothing moved it since revision.
    RememberWindow(u64),
    ShowAll,
    Font(f32),
    Key(keyboard::Event),
    Paste(PasteTarget, Option<String>),
    Retry(u64),
    /// Reopens a terminal whose stream closed, if nothing reopened it since.
    Reconnect(u64, u64),
    /// Takes the size back from another viewer, or dismisses the offer.
    TakeTerminalSize(u64, bool),
    ToggleEnded,
    WindowFocused,
    WindowUnfocused,
    Activity,
    BeginSidebarResize,
    BeginPanelResize,
    PanelHandleHot(bool),
    RailPointer(f32),
    BeginReviewRailResize(f32),
    SidebarResizeGrip(f32),
    EndRailResize,
    Viewport(iced::Size),
    FileDrop(ui::file_drop::Event),
    ReviewScroll(u64, f32, f32),
    ReviewScrollProbe(u64, ui::review_scroll::Probe),
    ReviewThreadsVisible(u64, u64, std::collections::BTreeMap<u64, u64>),
    #[cfg(not(target_arch = "wasm32"))]
    Info(iced::system::Information),
    Window(iced::window::Id),
    #[cfg(not(target_arch = "wasm32"))]
    Capture,
    #[cfg(not(target_arch = "wasm32"))]
    Screenshot(iced::window::Screenshot),
    #[cfg(not(target_arch = "wasm32"))]
    Quit,
    /// Runs pending GTK work for Linux page panes.
    #[cfg(target_os = "linux")]
    PumpPages,
    /// A system notification was clicked, naming what to open.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    NotificationClicked(String),
    /// The page's URL fragment changed after load, by a link, an edit, or
    /// Back and Forward.
    #[cfg(target_arch = "wasm32")]
    HashChanged(String),
}
impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UI event")
    }
}

struct Workspace {
    panes: pane_tree::State<PaneView>,
    focused: pane_tree::Pane,
    hidden: HashSet<u64>,
}
impl Workspace {
    fn can_zoom(&self, pane: pane_tree::Pane) -> bool {
        self.panes.len() > 1
            && self
                .panes
                .get(pane)
                .is_some_and(|view| !matches!(view, PaneView::Collapsed(_)))
    }

    fn toggle_zoom(&mut self, pane: pane_tree::Pane) {
        if self.panes.maximized() == Some(pane) {
            self.panes.restore();
        } else if self.can_zoom(pane) {
            self.panes.maximize(pane);
            self.focused = pane;
        }
    }

    fn visible_terminals(&self) -> impl Iterator<Item = u64> + '_ {
        let zoom = self.panes.maximized();
        self.panes
            .iter()
            .filter(move |(pane, _)| zoom.is_none_or(|zoom| zoom == *pane))
            .filter_map(|(_, view)| view.terminal())
    }
}

fn remember_visible_terminals(
    recent: &mut Vec<u64>,
    visible: &HashSet<u64>,
    focused: Option<u64>,
    exists: impl Fn(u64) -> bool,
) {
    recent.retain(|id| exists(*id));
    let mut newly_visible: Vec<_> = visible
        .iter()
        .copied()
        .filter(|id| !recent.contains(id))
        .collect();
    newly_visible.sort_unstable();
    recent.extend(newly_visible);
    recent.sort_by_key(|id| (Some(*id) != focused, !visible.contains(id)));
    recent.truncate(MAX_HOT_TERMINALS);
}

#[cfg(test)]
mod workspace_tests {
    use super::*;

    #[test]
    fn hot_streams_preserve_focus_and_recency_across_split_switches() {
        let mut recent = vec![8, 4, 5, 6, 7, 10];
        remember_visible_terminals(&mut recent, &HashSet::from([4, 3, 2, 8]), Some(4), |id| {
            id != 10
        });
        assert_eq!(recent, [4, 8, 2, 3, 5, 6, 7]);
        remember_visible_terminals(&mut recent, &HashSet::from([9, 11]), Some(11), |_| true);
        assert_eq!(recent, [11, 9, 4, 8, 2, 3, 5, 6]);
        remember_visible_terminals(&mut recent, &HashSet::new(), None, |_| true);
        assert_eq!(recent, [11, 9, 4, 8, 2, 3, 5, 6]);
    }

    #[test]
    fn repeated_activation_of_a_large_split_keeps_a_stable_hot_set() {
        let mut recent = Vec::new();
        let visible = HashSet::from_iter(1..=10);
        remember_visible_terminals(&mut recent, &visible, Some(10), |_| true);
        let initial = recent.clone();
        remember_visible_terminals(&mut recent, &visible, Some(10), |_| true);
        assert_eq!(recent, initial);
        assert_eq!(recent.len(), MAX_HOT_TERMINALS);
        assert_eq!(recent.first(), Some(&10));
    }

    #[test]
    fn a_clipboard_response_cannot_target_another_or_restarted_terminal() {
        let (app, _) = App::boot();
        let slot = app.backend.slot(7, 1);
        let target = PasteTarget::capture(&slot);
        assert!(target.matches(&slot));
        assert!(!target.matches(&app.backend.slot(8, 1)));
        assert!(!target.matches(&app.backend.slot(7, 2)));
        slot.input_locked.store(true, Ordering::Relaxed);
        assert!(!target.matches(&slot));
        slot.input_locked.store(false, Ordering::Relaxed);
        slot.connection.fetch_add(1, Ordering::Relaxed);
        assert!(!target.matches(&slot));
    }

    #[test]
    fn viewport_change_dismisses_the_positioned_menu_only() {
        let (mut app, _) = App::boot();
        app.ui.overlay = Some(ui::state::Overlay::TerminalMenu(
            2,
            iced::Point::new(1.0, 1.0),
        ));
        let _ = app.update_inner(Message::Viewport(iced::Size::new(900.0, 600.0)));
        assert!(app.ui.overlay.is_none());

        app.ui.overlay = Some(ui::state::Overlay::ShareMenu(2, iced::Point::new(1.0, 1.0)));
        app.ui.terminal_focus_pending = false;
        let _ = app.update_inner(Message::WindowUnfocused);
        assert!(app.ui.overlay.is_none());
        assert!(app.ui.terminal_focus_pending);

        app.ui.overlay = Some(ui::state::Overlay::Shares);
        let _ = app.update_inner(Message::WindowUnfocused);
        assert!(matches!(app.ui.overlay, Some(ui::state::Overlay::Shares)));
    }

    #[test]
    fn collapsed_pane_headers_do_not_zoom() {
        let (mut panes, root) = pane_tree::State::new(PaneView::Terminal(1));
        let collapsed = panes
            .split(
                pane_tree::Position::Right,
                root,
                PaneView::Collapsed("fixture".into()),
            )
            .unwrap();
        let mut work = Workspace {
            panes,
            focused: root,
            hidden: HashSet::new(),
        };
        assert!(!work.can_zoom(collapsed));
        work.toggle_zoom(collapsed);
        assert_eq!(work.panes.maximized(), None);
        assert_eq!(work.focused, root);
    }

    #[test]
    fn zoom_focuses_one_terminal_and_restores_both() {
        let (mut panes, root) = pane_tree::State::new(PaneView::Terminal(1));
        let child = panes
            .split(pane_tree::Position::Right, root, PaneView::Terminal(2))
            .unwrap();
        let mut work = Workspace {
            panes,
            focused: root,
            hidden: HashSet::new(),
        };

        work.toggle_zoom(child);
        assert_eq!(work.focused, child);
        assert_eq!(work.visible_terminals().collect::<Vec<_>>(), [2]);

        work.toggle_zoom(child);
        assert_eq!(
            work.visible_terminals().collect::<HashSet<_>>(),
            HashSet::from([1, 2])
        );
    }
}

#[derive(Clone)]
struct SessionRow {
    id: u64,
    title: String,
    headline: String,
}
#[derive(Clone, Debug)]
struct PasteTarget {
    slot: std::sync::Weak<Slot>,
    activation: u64,
    connection: u64,
}

impl PasteTarget {
    fn capture(slot: &Arc<Slot>) -> Self {
        Self {
            slot: Arc::downgrade(slot),
            activation: slot.activation.load(Ordering::Relaxed),
            connection: slot.connection.load(Ordering::Relaxed),
        }
    }

    fn matches(&self, slot: &Arc<Slot>) -> bool {
        self.slot.ptr_eq(&Arc::downgrade(slot))
            && self.activation == slot.activation.load(Ordering::Relaxed)
            && self.connection == slot.connection.load(Ordering::Relaxed)
            && !slot.input_blocked()
    }
}

struct App {
    backend: Backend,
    data: ui::data::Data,
    ui: ui::state::Ui,
    options: Options,
    address: String,
    username: String,
    password: String,
    login: bool,
    /// Whether the sign-in started at launch is still unanswered, during
    /// which the window shows its background instead of a login form that
    /// would flash before the app.
    quiet_sign_in: bool,
    /// Whether the controller has sent its first snapshot since connecting.
    snapshot_seen: bool,
    /// Each terminal's next reconnect delay while its stream keeps closing.
    reconnect_delays: HashMap<u64, u64>,
    setup_required: bool,
    pending: bool,
    online: bool,
    status: String,
    buckets: BTreeMap<u64, Bucket>,
    projects: BTreeMap<u64, Project>,
    sessions: BTreeMap<u64, Session>,
    terminals: BTreeMap<u64, Terminal>,
    bucket: Option<u64>,
    session_memory: ui::session_memory::Memory,
    session_memory_scope: Option<String>,
    session_lookups: HashMap<u64, (u64, bool)>,
    active_session_lookup: Option<u64>,
    session: Option<u64>,
    workspaces: HashMap<u64, Workspace>,
    browser_panes: HashMap<String, (u64, browser_pane::Viewport)>,
    activity: ui::activity::Reporter,
    sidebar_resize_grip: f32,
    sidebar_resize_offset: Option<f32>,
    panel_resizing: bool,
    review_rail_drag: Option<ui::review_rail::Drag>,
    #[cfg(any(target_arch = "wasm32", target_os = "macos", target_os = "linux"))]
    page_reloads: HashMap<String, u64>,
    slots: HashMap<u64, Arc<Slot>>,
    recent: Vec<u64>,
    warm: warm::Cache,
    layout_edits: BTreeMap<u64, (i64, serde_json::Value)>,
    states: HashMap<u64, String>,
    font: f32,
    revision: u64,
    rows: Arc<Vec<SessionRow>>,
    show_ended: bool,
    window: Option<iced::window::Id>,
    /// Counts window moves and resizes, so only the last of a burst is saved.
    window_frame_revision: u64,
    /// The fullscreen or zoomed mode a launch is restoring and the plain
    /// window's size it opens at first. Terminals hold their size until the
    /// window reaches the mode, so a remote terminal is not resized twice.
    #[cfg(not(target_arch = "wasm32"))]
    settling: Option<(ui::window_size::Mode, iced::Size)>,
    theme: Theme,
}
impl App {
    fn boot() -> (Self, Task<Message>) {
        let options = options();
        let (backend, receiver) = Backend::new();
        let password = if !options.controller.is_empty() && !options.username.is_empty() {
            options
                .password_env
                .as_ref()
                .and_then(|name| std::env::var(name).ok())
                .unwrap_or_default()
        } else {
            String::new()
        };
        let auto = !password.is_empty();
        #[cfg(not(target_arch = "wasm32"))]
        let (address, username) =
            ui::controller_profile::Profile::load().prefill(&options.controller, &options.username);
        #[cfg(target_arch = "wasm32")]
        let (address, username) = (options.controller.clone(), options.username.clone());
        let mut app = Self {
            backend,
            data: ui::data::Data::default(),
            ui: ui::state::Ui::default(),
            address,
            username,
            password,
            options,
            login: true,
            quiet_sign_in: false,
            snapshot_seen: false,
            reconnect_delays: HashMap::new(),
            setup_required: false,
            pending: false,
            online: false,
            status: String::new(),
            buckets: BTreeMap::new(),
            projects: BTreeMap::new(),
            sessions: BTreeMap::new(),
            terminals: BTreeMap::new(),
            bucket: None,
            session_memory: ui::session_memory::Memory::default(),
            session_memory_scope: None,
            session_lookups: HashMap::new(),
            active_session_lookup: None,
            session: None,
            workspaces: HashMap::new(),
            browser_panes: HashMap::new(),
            activity: ui::activity::Reporter::default(),
            sidebar_resize_grip: ui::sidebar_width::HANDLE_WIDTH / 2.0,
            sidebar_resize_offset: None,
            panel_resizing: false,
            review_rail_drag: None,
            #[cfg(any(target_arch = "wasm32", target_os = "macos", target_os = "linux"))]
            page_reloads: HashMap::new(),
            slots: HashMap::new(),
            recent: Vec::new(),
            warm: warm::Cache::default(),
            layout_edits: BTreeMap::new(),
            states: HashMap::new(),
            font: geometry::FONT_POINTS,
            revision: 0,
            rows: Arc::new(Vec::new()),
            show_ended: ui::session_search::load_show_ended(),
            window: None,
            window_frame_revision: 0,
            #[cfg(not(target_arch = "wasm32"))]
            settling: None,
            theme: ui::design::Design::default().theme(),
        };
        #[cfg(not(target_arch = "wasm32"))]
        let resume = !auto && ui::session_store::load(&app.address, &app.username).is_some();
        #[cfg(target_arch = "wasm32")]
        let resume = false;
        if auto || resume {
            app.connect();
            #[cfg(not(target_arch = "wasm32"))]
            {
                app.quiet_sign_in = true;
            }
        }
        if let Some(dark) = ui::appearance_cache::load_system_dark() {
            app.ui.system_dark = dark;
        }
        app.data.preferences = ui::appearance_cache::load();
        app.apply_preferences();
        #[cfg(target_arch = "wasm32")]
        if !auto {
            app.connect_attempt(true);
            app.quiet_sign_in = true;
        }
        #[allow(unused_mut)]
        let mut tasks = vec![
            Task::run(receiver.ready_chunks(64), Message::Backend),
            iced::system::theme().map(|mode| {
                Message::Ui(ui::state::Action::SystemTheme(
                    mode == iced::theme::Mode::Dark,
                ))
            }),
        ];
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mode = ui::window_size::load_mode();
            if mode.fullscreen || mode.maximized {
                const SETTLE_LIMIT: Duration = Duration::from_secs(2);
                app.settling = Some((mode, ui::window_size::load()));
                tasks.push(Task::perform(
                    async { tokio::time::sleep(SETTLE_LIMIT).await },
                    |_| Message::WindowSettled,
                ));
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if app.quiet_sign_in {
            const QUIET_SIGN_IN: Duration = Duration::from_secs(1);
            tasks.push(Task::perform(
                async { tokio::time::sleep(QUIET_SIGN_IN).await },
                |_| Message::QuietSignInOver,
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if app.options.capture.is_some() {
            tasks.push(Task::perform(
                async { tokio::time::sleep(Duration::from_secs(4)).await },
                |_| Message::Capture,
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(seconds) = app.options.exit_after {
            tasks.push(Task::perform(
                async move { tokio::time::sleep(Duration::from_secs(seconds)).await },
                |_| Message::Quit,
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !cfg!(test) && app.ui.client_update.auto_check && client_update::updates_enabled() {
            tasks.push(app.check_client_update());
        }
        (app, Task::batch(tasks))
    }
    fn connect(&mut self) {
        self.connect_attempt(false);
    }

    fn connect_attempt(
        &mut self,
        #[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))] restore: bool,
    ) {
        if self.pending {
            return;
        }
        self.pending = true;
        self.quiet_sign_in = false;
        self.snapshot_seen = false;
        self.status = "Connecting…".into();
        self.ui.control_focus = false;
        self.ui.fields.clear();
        self.ui.approval_decisions.clear();
        self.ui.expanded.clear();
        self.ui.pages.clear();
        self.ui.requests.clear();
        self.reset_session_search();
        self.session_lookups.clear();
        self.active_session_lookup = None;
        self.ui.alerts.clear();
        self.ui.pending_approval_ids = None;
        self.ui.alerts_hovered = false;
        self.ui.security_notices.clear();
        #[cfg(target_arch = "wasm32")]
        ui::web_notifications::clear();
        self.ui.pane_output.clear();
        self.ui.commands.clear();
        self.ui.pending_shell = None;
        self.ui.pending_resume = None;
        self.ui.pending_session_selection = None;
        self.ui.pending_pane_focus.clear();
        self.ui.spawn = ui::spawn::Draft::default();
        self.ui.instructions = ui::instructions::Draft::default();
        self.ui.catalog = ui::catalog::Catalog::default();
        self.ui.directories = ui::directories::Directories::default();
        self.data = ui::data::Data::default();
        self.workspaces.clear();
        self.browser_panes.clear();
        self.activity = ui::activity::Reporter::default();
        #[cfg(any(target_arch = "wasm32", target_os = "macos", target_os = "linux"))]
        self.page_reloads.clear();
        self.slots.clear();
        self.warm = warm::Cache::default();
        self.layout_edits.clear();
        self.sessions.clear();
        self.terminals.clear();
        self.states.clear();
        self.recent.clear();
        self.bucket = None;
        self.load_session_memory();
        self.session = None;
        #[cfg(not(target_arch = "wasm32"))]
        let session = (self.password.is_empty() && !self.setup_required)
            .then(|| ui::session_store::load(&self.address, &self.username))
            .flatten();
        self.backend.connect(
            self.address.clone(),
            self.username.clone(),
            std::mem::take(&mut self.password),
            self.setup_required,
            #[cfg(not(target_arch = "wasm32"))]
            session,
            #[cfg(target_arch = "wasm32")]
            restore,
        );
    }

    fn load_session_memory(&mut self) {
        self.session_memory_scope = ui::session_memory::scope(&self.address, &self.username);
        self.session_memory = self
            .session_memory_scope
            .as_deref()
            .map(ui::session_memory::load)
            .unwrap_or_default();
        self.restore_sidebar_scope();
    }
    fn restore_sidebar_scope(&mut self) {
        self.ui.needs_scope = self.session_memory.needs_scope;
        self.bucket = self
            .session_memory
            .scope_bucket
            .filter(|_| !self.ui.needs_scope);
        self.ui.all = self.bucket.is_none();
    }

    fn pane_page_url(&self, session: u64, pane: &str) -> Option<String> {
        let (_, path) = pane_layout::page(&self.data.layouts.get(&session)?.json, pane)?;
        self.resolve_pane_page(&path?)
    }

    fn resolve_pane_page(&self, path: &str) -> Option<String> {
        #[cfg(any(target_arch = "wasm32", target_os = "macos", target_os = "linux"))]
        let refreshed = self
            .page_reloads
            .get(path)
            .map(|revision| pane_layout::page_reload_path(path, *revision));
        #[cfg(any(target_arch = "wasm32", target_os = "macos", target_os = "linux"))]
        let path = refreshed.as_deref().unwrap_or(path);
        self.controller_page_url(path)
    }

    /// Whether a launch is still waiting for the window to reach the
    /// fullscreen or zoomed mode it restores.
    pub fn window_settling(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        return self.settling.is_some();
        #[cfg(target_arch = "wasm32")]
        false
    }

    /// Ends a launch's wait for its restored window mode, letting every
    /// terminal report the size it now fits.
    fn window_settled(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.settling.take().is_some() {
            for slot in self.slots.values() {
                slot.reclaim.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Saves the window's frame once moves and resizes stop for a moment, so
    /// it is restored however the app quits.
    fn remember_window_later(&mut self) -> Task<Message> {
        self.window_frame_revision = self.window_frame_revision.wrapping_add(1);
        #[cfg(not(target_arch = "wasm32"))]
        {
            const SETTLE: Duration = Duration::from_millis(400);
            let revision = self.window_frame_revision;
            Task::perform(async { tokio::time::sleep(SETTLE).await }, move |_| {
                Message::RememberWindow(revision)
            })
        }
        #[cfg(target_arch = "wasm32")]
        Task::none()
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    /// Whether page panes stay shown. On macOS pages sit under the app's
    /// drawing, so they always do. Elsewhere a menu or popover leaves them
    /// shown with its area cut out, and anything else drawn over them, such
    /// as a dialog's dimmed backdrop, swaps them for a snapshot.
    fn native_pages_visible(&self) -> bool {
        if cfg!(target_os = "macos") {
            return true;
        }
        (self.ui.overlay.is_none() || self.overlay_is_menu())
            && !self.ui.route.is_sheet()
            && !(self.ui.search_open && (!self.ui.show_all_search_results || self.ui.collapsed))
    }

    /// A sheet, menu, or search field covers the session, so a page under the
    /// drawing must not take the click.
    #[cfg(any(test, target_os = "macos"))]
    fn page_clicks_go_to_the_app(&self) -> bool {
        self.ui.overlay.is_some() || self.ui.search_open || self.ui.route.is_sheet()
    }

    fn overlay_is_menu(&self) -> bool {
        use ui::state::Overlay;
        match &self.ui.overlay {
            Some(
                Overlay::PaneMenu { .. }
                | Overlay::TerminalMenu(..)
                | Overlay::SessionMenu(_)
                | Overlay::BucketMenu(_)
                | Overlay::Account
                | Overlay::Shares
                | Overlay::ShareMenu(..),
            ) => true,
            Some(Overlay::Spawn(_)) => !self.ui.spawn.dialog,
            _ => false,
        }
    }

    fn browser_stream_url(&self, session: u64, pane: &str) -> Option<String> {
        browser_pane::stream_url(&self.pane_page_url(session, pane)?)
    }

    /// The wait before reopening `terminal`'s stream, doubling on each close
    /// up to a cap with some jitter, as the dashboard's terminal socket does.
    fn next_reconnect_delay(&mut self, terminal: u64) -> u64 {
        let delay = self
            .reconnect_delays
            .get(&terminal)
            .copied()
            .unwrap_or(RECONNECT_MIN_MS);
        self.reconnect_delays
            .insert(terminal, (delay * RECONNECT_BACKOFF).min(RECONNECT_MAX_MS));
        let spread = (ui::state::now().unsigned_abs() % 41) as u64;
        delay * (80 + spread) / 100
    }
    fn end_rail_resize(&mut self) {
        if self.sidebar_resize_offset.take().is_some() {
            ui::sidebar_width::save(self.ui.sidebar_width);
        }
        if self.review_rail_drag.take().is_some() {
            ui::review_rail::save(self.ui.review_viewer.rail_width);
        }
        if std::mem::take(&mut self.panel_resizing) {
            ui::session_panel::save(self.ui.session_panel_width);
        }
    }

    fn shown_session(&self) -> Option<u64> {
        #[cfg(target_arch = "wasm32")]
        if ui::web_notifications::backgrounded() {
            return None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !self.ui.window_focused {
            return None;
        }
        self.session
            .filter(|_| self.ui.route == ui::state::Route::Sessions)
    }

    fn dismiss_terminal_menu(&mut self) {
        if matches!(
            self.ui.overlay,
            Some(
                ui::state::Overlay::TerminalMenu(..)
                    | ui::state::Overlay::PaneMenu { .. }
                    | ui::state::Overlay::ShareMenu(..)
            )
        ) {
            self.ui.overlay = None;
            self.ui.terminal_focus_pending = true;
        }
    }

    /// Whether the session view is on screen, alone or under a sheet.
    fn sessions_shown(&self) -> bool {
        self.ui.route == ui::state::Route::Sessions || self.ui.route.is_sheet()
    }

    fn missing_session(&self) -> bool {
        self.session
            .is_some_and(|id| !self.sessions.contains_key(&id))
    }

    fn ended_agent(&self) -> Option<&Session> {
        let session = self.sessions.get(&self.session?)?;
        (ui::session_status::ended(session.state)
            && !self
                .layout_root(session.id)
                .is_some_and(|root| root.kind == TerminalKind::Shell))
        .then_some(session)
    }

    fn session_pane_views(&self) -> impl Iterator<Item = (u64, &PaneView, bool)> + '_ {
        let session = self.session.filter(|_| {
            !self.login
                && self.sessions_shown()
                && self.ended_agent().is_none()
                && !self.missing_session()
        });
        session.into_iter().flat_map(move |session| {
            self.workspaces
                .get(&session)
                .into_iter()
                .flat_map(move |work| {
                    let zoom = work.panes.maximized();
                    work.panes.iter().map(move |(pane, view)| {
                        (session, view, zoom.is_none_or(|zoom| zoom == pane))
                    })
                })
        })
    }

    fn visible_browser_streams(&self) -> impl Iterator<Item = String> + '_ {
        self.session_pane_views()
            .filter_map(|(session, view, visible)| match view {
                PaneView::Browser(id) if visible => self.browser_stream_url(session, id),
                _ => None,
            })
    }

    fn subscription(&self) -> Subscription<Message> {
        let browser_streams = self.visible_browser_streams().map(|url| {
            let retry = self.browser_panes.get(&url).map_or(0, |(retry, _)| *retry);
            Subscription::run_with(browser_pane::StreamKey { url, retry }, browser_pane::stream)
        });
        let resize_events = if self.sidebar_resize_offset.is_some()
            || self.review_rail_drag.is_some()
            || self.panel_resizing
        {
            iced::event::listen_with(|event, _, _| match event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Message::RailPointer(position.x))
                }
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => Some(Message::EndRailResize),
                _ => None,
            })
        } else {
            Subscription::none()
        };
        Subscription::batch(
            [
                iced::event::listen_with(|event, status, _| match (event, status) {
                    (iced::Event::Keyboard(event), iced::event::Status::Ignored) => {
                        Some(Message::Key(event))
                    }
                    (iced::Event::Window(iced::window::Event::Resized(size)), _) => {
                        Some(Message::Viewport(size))
                    }
                    (iced::Event::Window(iced::window::Event::Moved(_)), _) => {
                        Some(Message::WindowMoved)
                    }
                    (iced::Event::Window(iced::window::Event::Focused), _) => {
                        Some(Message::WindowFocused)
                    }
                    (iced::Event::Window(iced::window::Event::Rescaled(scale)), _) => {
                        ui::snap::set_scale(scale);
                        None
                    }
                    (iced::Event::Window(iced::window::Event::Unfocused), _) => {
                        Some(Message::WindowUnfocused)
                    }
                    (iced::Event::Window(iced::window::Event::FileHovered(_)), _) => {
                        Some(Message::FileDrop(ui::file_drop::Event::Hovered))
                    }
                    (iced::Event::Window(iced::window::Event::FilesHoveredLeft), _) => {
                        Some(Message::FileDrop(ui::file_drop::Event::Left))
                    }
                    (iced::Event::Window(iced::window::Event::FileDropped(path)), _) => {
                        Some(Message::FileDrop(ui::file_drop::Event::Dropped(path)))
                    }
                    _ => None,
                }),
                iced::event::listen_with(|event, _, _| match event {
                    iced::Event::Keyboard(keyboard::Event::KeyPressed { .. })
                    | iced::Event::Mouse(
                        iced::mouse::Event::ButtonPressed(_)
                        | iced::mouse::Event::WheelScrolled { .. },
                    )
                    | iced::Event::Touch(iced::touch::Event::FingerPressed { .. }) => {
                        Some(Message::Activity)
                    }
                    _ => None,
                }),
                resize_events,
                iced::window::open_events().map(Message::Window),
                iced::window::close_requests().map(|_| Message::CloseRequested),
                iced::system::theme_changes().map(|mode| {
                    Message::Ui(ui::state::Action::SystemTheme(
                        mode == iced::theme::Mode::Dark,
                    ))
                }),
                iced::time::every(std::time::Duration::from_secs(1))
                    .map(|_| Message::Ui(ui::state::Action::Tick)),
            ]
            .into_iter()
            .chain(browser_streams)
            .chain(web_route_changes())
            .chain(page_pump(self))
            .chain(drag_pointer_poll(self))
            .chain(notification_clicks())
            .chain(client_update_poll(self)),
        )
    }
    #[cfg(target_arch = "wasm32")]
    fn follow_web_route(&mut self, fragment: &str) {
        if let Some((review, target)) = standalone_web_review(fragment) {
            match self.data.reviews.get(&review) {
                Some(entry) => {
                    let session = entry.session_id;
                    self.options.web_session_view = Some(WebSessionView {
                        session,
                        tab: Some(WebSessionTab::Review(review)),
                        focus: true,
                        review_target: target,
                    });
                    self.select(session);
                }
                None => self.status = "This review is unavailable.".into(),
            }
        } else if let Some(approval) = ui::approvals::web_route(fragment) {
            self.open_web_approvals(approval);
        } else if let Some(view) = web_session_view(fragment) {
            let session = view.session;
            if self.session == Some(session) && view.tab.is_none() && !view.focus {
                return;
            }
            self.options.web_session_view = Some(view);
            self.select(session);
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let overlay = self.ui.overlay.as_ref().map(std::mem::discriminant);
        let route = self.ui.route.clone();
        #[cfg(target_arch = "wasm32")]
        let approval_route = self.approvals_location();
        let observe_review = matches!(
            message,
            Message::ReviewScroll(..) | Message::Ui(ui::state::Action::Tick)
        );
        let task = self.update_inner(message);
        #[cfg(target_arch = "wasm32")]
        match ui::web_notifications::selected_target() {
            Some(ui::web_notifications::Target::Session(id)) if self.sessions.contains_key(&id) => {
                self.select(id);
            }
            Some(ui::web_notifications::Target::Approval(id))
                if self
                    .ui
                    .pending_approval_ids
                    .as_ref()
                    .is_some_and(|ids| ids.contains(&id)) =>
            {
                self.dismiss_approval_alert(&id);
                self.open_approval(id);
            }
            _ => {}
        }
        #[cfg(target_arch = "wasm32")]
        self.sync_browser_approval_location(approval_route);
        let shown = self.shown_session();
        self.ui.alerts.retain(|card| {
            card.session().is_none_or(|alert| {
                ui::alerts::keep_alert(
                    alert,
                    shown,
                    self.sessions
                        .get(&alert.session_id)
                        .map(|session| session.state),
                )
            })
        });
        if self.ui.alerts.is_empty() || self.ui.overlay.is_some() {
            self.ui.alerts_hovered = false;
        }
        ui::alerts::expire(
            &mut self.ui.alerts,
            ui::state::now(),
            self.ui.alerts_hovered,
        );
        if self.ui.alerts.is_empty() {
            self.ui.alerts_hovered = false;
        }
        if !self.browser_panes.is_empty() {
            let visible: HashSet<_> = self.visible_browser_streams().collect();
            self.browser_panes.retain(|url, _| visible.contains(url));
        }
        if self.ui.route != route {
            self.cancel_review_advance();
            self.flush_review_drafts_now();
            self.flush_review_scroll();
        }
        let task = Task::batch([
            task,
            self.restore_review_scroll(),
            self.poll_review_stack(),
            self.poll_review_thread_jump(),
            {
                self.refresh_review_search();
                self.poll_review_search_jump()
            },
            if observe_review {
                self.observe_review_threads()
            } else {
                Task::none()
            },
            self.poll_departure(),
        ]);
        if self.ui.catalog.icon_loading
            && !matches!(&self.ui.route, ui::state::Route::Settings(section) if section == "projects")
        {
            self.ui.catalog.icon_version += 1;
            self.ui.catalog.icon_loading = false;
        }
        let observation =
            if self.online && !self.login && self.ui.route == ui::state::Route::Sessions {
                self.session
                    .and_then(|id| self.sessions.get(&id))
                    .map(|s| (s.id, s.needs_input_unseen, s.idle_unseen))
            } else {
                None
            };
        if let Some(session_id) = self.ui.seen.request(observation) {
            self.backend
                .command(pm_protocol::domain::ClientMsg::MarkSessionSeen { session_id });
        }
        let next_overlay = self.ui.overlay.as_ref().map(std::mem::discriminant);
        if next_overlay.is_some() && next_overlay != overlay {
            let focus = ui::controls::first_modal_focus();
            let focus = if matches!(self.ui.overlay, Some(ui::state::Overlay::Account)) {
                ui::controls::release_focus().chain(focus)
            } else {
                focus
            };
            return Task::batch([task, focus]);
        }
        if self.ui.terminal_focus_pending && next_overlay.is_none() {
            self.ui.terminal_focus_pending = false;
            self.ui.control_focus = false;
            return Task::batch([task, ui::controls::release_focus()]);
        }
        task
    }
    fn update_inner(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::FocusControl(id) => {
                let modal = self.ui.overlay.is_some() && !self.approval_inline();
                if !modal {
                    self.ui.control_focus = true;
                }
                return ui::controls::focus(id, modal);
            }
            Message::Ui(action) => return self.ui_update(action),
            Message::ClientUpdate(event) => self.ui.client_update.apply_event(event),
            Message::FileDrop(event) => return self.file_drop(event),
            Message::Address(value) if !self.pending => {
                self.address = value;
                self.setup_required = false;
            }
            Message::Address(_) => {}
            Message::Username(value) if !self.pending => self.username = value,
            Message::Username(_) => {}
            Message::Password(value) => self.password = value,
            Message::Connect => self.connect(),
            Message::CloseRequested => {
                self.flush_review_scroll();
                self.request_departure(ui::departure::Destination::Close);
            }
            Message::ReviewScroll(review, top, height) => {
                self.ui.review.stack.viewport = (top, height);
                self.record_review_scroll(review, top);
                return self.note_scroll(ui::review_stack::SCROLL_ID, (0.0, top));
            }
            Message::ReviewScrollProbe(review, probe) => self.review_scroll_probed(review, probe),
            Message::ReviewThreadsVisible(review, generation, visible) => {
                self.mark_visible_review_threads(review, generation, visible);
            }
            Message::Disconnect => self.request_departure(ui::departure::Destination::Disconnect),
            Message::Backend(events) => {
                let mut changed = false;
                let mut tasks = Vec::new();
                #[cfg(target_arch = "wasm32")]
                let mut scroll_changed = false;
                for (epoch, event) in events {
                    if epoch != self.backend.epoch.load(Ordering::Relaxed) {
                        continue;
                    }
                    match event {
                        Event::Api { id, result } => {
                            tasks.push(self.review_image_api(id, &result));
                            if matches!(
                                self.ui.requests.get(&id),
                                Some(ui::state::Request::ArgumentsDownload(_))
                            ) {
                                tasks.push(self.arguments_download_result(id, result));
                            } else {
                                self.api_result(id, result);
                            }
                        }
                        #[cfg(target_arch = "wasm32")]
                        Event::RestoredAccount(username) => {
                            self.username = username;
                            self.load_session_memory();
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        Event::Session(token) => {
                            ui::session_store::save(&self.address, &self.username, &token);
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        Event::SessionExpired => {
                            ui::session_store::clear(&self.address, &self.username);
                            self.pending = false;
                            self.status.clear();
                        }
                        Event::SetupRequired => {
                            self.setup_required = true;
                            self.pending = false;
                            self.status.clear();
                        }
                        Event::Connected => {
                            #[cfg(not(target_arch = "wasm32"))]
                            if self.login {
                                ui::controller_profile::Profile::save(
                                    &self.address,
                                    &self.username,
                                );
                            }
                            self.setup_required = false;
                            self.online = true;
                            self.pending = false;
                            self.login = false;
                            self.status.clear();
                            self.password.clear();
                            self.load_approvals();
                            self.load_connections();
                            self.api(ui::state::Request::Build, "GET", "api/version", None);
                        }
                        Event::Status(status) => {
                            self.online = false;
                            self.pending = false;
                            self.status = status;
                            self.ui.pending_resume = None;
                            self.ui.session_search.pending = None;
                            if let Some(seq) = self.active_session_lookup.take() {
                                if let Some((id, true)) = self.session_lookups.remove(&seq) {
                                    if self.session != Some(id) {
                                        self.options.session = Some(id);
                                    }
                                }
                            }
                            self.session_lookups.clear();
                        }
                        Event::PreviewReady(id) => {
                            if self.options.diagnostics {
                                println!(
                                    "{}",
                                    serde_json::json!({"event":"warm-preview","terminal":id,"cols":self.slots.get(&id).and_then(|slot| slot.frame.lock().unwrap().as_ref().map(|frame| frame.cols)),"rows":self.slots.get(&id).and_then(|slot| slot.frame.lock().unwrap().as_ref().map(|frame| frame.rows))})
                                );
                            }
                        }
                        #[cfg(target_arch = "wasm32")]
                        Event::TerminalText { owner, text } => {
                            if let Some(slot) = self
                                .ime_slot()
                                .filter(|slot| terminal_widget::browser_ime_owner(slot) == owner)
                            {
                                slot.enqueue_input(backend::Input::Text(text));
                            }
                        }
                        Event::Backfill(id) => self.load_terminal_history(id),
                        #[cfg(target_arch = "wasm32")]
                        Event::ScrollPosition(id, generation, distance) => {
                            if self
                                .slots
                                .get(&id)
                                .is_some_and(|slot| slot.generation == generation)
                            {
                                scroll_changed |= self
                                    .session_memory
                                    .remember_scroll(id, generation, distance);
                            }
                        }
                        Event::Dirty => {
                            self.backend.dirty.store(false, Ordering::Relaxed);
                        }
                        Event::Measured(id, fit) => {
                            if let Some(slot) = self.slots.get(&id).cloned() {
                                if slot.active.load(Ordering::Relaxed) {
                                    if self.options.diagnostics {
                                        println!(
                                            "{}",
                                            serde_json::json!({"event":"fit","terminal":id,"cols":fit.cols,"rows":fit.rows,"width":fit.width,"height":fit.height,"scale":fit.scale,"cell_width":fit.cell_width,"cell_height":fit.cell_height})
                                        );
                                    }
                                    #[cfg(not(target_arch = "wasm32"))]
                                    let settling = self.settling.is_some();
                                    #[cfg(target_arch = "wasm32")]
                                    let settling = false;
                                    if settling {
                                        slot.reclaim.store(true, Ordering::Relaxed);
                                    } else {
                                        self.backend.measure(slot, fit);
                                    }
                                } else {
                                    slot.reclaim.store(true, Ordering::Relaxed);
                                }
                            }
                        }
                        Event::Terminal {
                            terminal: id,
                            generation,
                            connection,
                            event,
                        } => {
                            if self.slots.get(&id).is_none_or(|slot| {
                                slot.generation != generation
                                    || slot.connection.load(Ordering::Relaxed) != connection
                            }) {
                                continue;
                            }
                            match event {
                                TerminalEvent::Replay {
                                    generation,
                                    data,
                                    history,
                                } => {
                                    let bytes = data.len();
                                    let cursor = history.cursor;
                                    let stored = self.warm.remember(
                                        id,
                                        generation,
                                        warm::Preview { data, history },
                                    );
                                    if self.options.diagnostics {
                                        println!(
                                            "{}",
                                            serde_json::json!({"event":"warm-live-replay","terminal":id,"generation":generation,"bytes":bytes,"cursor":cursor,"stored":stored})
                                        );
                                    }
                                }
                                TerminalEvent::Clipboard(value) => {
                                    tasks.push(iced::clipboard::write::<Message>(value))
                                }
                                TerminalEvent::Command(command) => {
                                    if let Some(slot) = self.slots.get(&id) {
                                        *slot.foreground_command.lock().unwrap() =
                                            command.trim().to_owned();
                                    }
                                }
                                TerminalEvent::Online => {
                                    self.reconnect_delays.remove(&id);
                                    self.states.insert(id, "Live".into());
                                    self.apply_terminal_theme();
                                }
                                TerminalEvent::PtySize { cols, rows } => {
                                    self.states.insert(id, format!("{cols}×{rows}"));
                                    if self.options.diagnostics {
                                        println!(
                                            "{}",
                                            serde_json::json!({"event":"pty","terminal":id,"cols":cols,"rows":rows})
                                        );
                                    }
                                }
                                TerminalEvent::Ownership { local, .. } => {
                                    if !local {
                                        self.states.insert(id, "Other viewer owns size".into());
                                    }
                                }
                                TerminalEvent::Closed { reason, code } => {
                                    let reopen = self.slots.get(&id).and_then(|slot| {
                                        slot.detach(false);
                                        (reconnects(code) && slot.active.load(Ordering::Relaxed))
                                            .then(|| slot.connection.load(Ordering::Relaxed))
                                    });
                                    if let Some(connection) = reopen {
                                        let delay = self.next_reconnect_delay(id);
                                        tasks.push(Task::perform(wait_ms(delay), move |()| {
                                            Message::Reconnect(id, connection)
                                        }));
                                    }
                                    self.states.insert(id, reason);
                                }
                                _ => {}
                            }
                        }
                        Event::Control(message) => {
                            self.control(&message);
                            changed = true;
                        }
                    }
                }
                #[cfg(target_arch = "wasm32")]
                if scroll_changed {
                    self.save_session_memory();
                }
                if changed {
                    self.refresh();
                }
                return Task::batch(tasks);
            }
            Message::Bucket(id) => {
                if self.ui.search_open || self.ui.show_all_search_results {
                    self.close_session_search();
                }
                self.ui.needs_scope = false;
                self.ui.all = false;
                self.active_session_lookup = None;
                self.bucket = Some(id);
                self.session = None;
                self.choose_session();
                if self.session.is_none() {
                    self.activate_visible();
                    self.refresh_rows();
                    if self.active_session_lookup.is_none() {
                        self.remember_session();
                    }
                }
            }
            Message::Session(id) => {
                if self.ui.search_open || self.ui.show_all_search_results {
                    self.open_search_result(id);
                } else {
                    self.select(id);
                }
                self.sync_session_panel();
            }
            Message::Focus(pane) => {
                self.ui.terminal_focus_pending = true;
                if let Some(work) = self.session.and_then(|s| self.workspaces.get_mut(&s)) {
                    work.focused = pane;
                    if let Some(id) = work.panes.get(pane).and_then(PaneView::terminal) {
                        if let Some(slot) = self.slots.get(&id) {
                            slot.focus();
                        }
                    }
                }
                self.activate_visible();
            }
            Message::FocusTerminal(id) => {
                self.ui.terminal_focus_pending = true;
                if let Some(work) = self.session.and_then(|s| self.workspaces.get_mut(&s)) {
                    if let Some((pane, _)) = work
                        .panes
                        .iter()
                        .find(|(_, value)| value.terminal() == Some(id))
                    {
                        work.focused = pane;
                        if let Some(slot) = self.slots.get(&id) {
                            slot.focus();
                        }
                    }
                }
                self.activate_visible();
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Message::PositionPage(url, bounds) => {
                if self.native_pages_visible() && self.session_pane_views().any(|(session, view, shown)| {
                    shown && matches!(view, PaneView::Page(id) if self.pane_page_url(session, id).as_deref() == Some(&url))
                }) {
                    if let Some(window) = self.window {
                        return page_pane::position(window, url, bounds);
                    }
                }
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Message::PagePositioned => {}
            Message::ResizePanes { path, shares, done } => {
                if let Some(session) = self.session.filter(|id| !self.saving_layout(*id)) {
                    if let Some(work) = self.workspaces.get_mut(&session) {
                        work.panes.resize(&path, &shares);
                        if done {
                            self.queue_layout_edit(session);
                        }
                    }
                }
            }
            Message::MovePane {
                source,
                target,
                position,
            } => {
                if let Some(session) = self.session.filter(|id| !self.saving_layout(*id)) {
                    if let Some(work) = self.workspaces.get_mut(&session) {
                        work.panes.move_pane(source, target, position);
                        self.queue_layout_edit(session);
                    }
                }
            }
            Message::BrowserPane(key, update) => {
                if self.visible_browser_streams().any(|url| url == key.url) {
                    let (retry, viewport) = self.browser_panes.entry(key.url.clone()).or_default();
                    if *retry == key.retry {
                        if let Some(frame) = viewport.apply(update) {
                            return allocate_browser_frame(key, frame);
                        }
                    }
                }
            }
            Message::BrowserFrame(key, allocation) => {
                if let Some((retry, viewport)) = self.browser_panes.get_mut(&key.url) {
                    if *retry == key.retry {
                        if let Some(frame) = viewport.allocated(allocation) {
                            return allocate_browser_frame(key, frame);
                        }
                    }
                }
            }
            Message::RetryBrowserPane(url) => {
                if let Some((retry, viewport)) = self.browser_panes.get_mut(&url) {
                    *retry += 1;
                    viewport.status.state = "connecting".into();
                }
            }
            Message::TogglePaneZoom(pane) => {
                self.dismiss_terminal_menu();
                if let Some(work) = self.session.and_then(|s| self.workspaces.get_mut(&s)) {
                    work.toggle_zoom(pane);
                    self.ui.terminal_focus_pending = true;
                    self.activate_visible();
                }
            }
            Message::Hide(pane) => {
                self.dismiss_terminal_menu();
                if let Some(session) = self.session {
                    let view = self
                        .workspaces
                        .get(&session)
                        .and_then(|work| work.panes.get(pane));
                    let terminal = view.and_then(PaneView::terminal);
                    let shared =
                        view.and_then(PaneView::pane_id)
                            .map(str::to_owned)
                            .or_else(|| {
                                terminal.and_then(|id| {
                                    pane_layout::pane_for_terminal(
                                        &self.data.layouts.get(&session)?.json,
                                        id,
                                    )
                                })
                            });
                    if let Some(id) = shared {
                        self.mutate_pane(session, id, "hide");
                    } else if terminal.is_some_and(|id| {
                        self.terminals
                            .get(&id)
                            .is_some_and(|terminal| terminal.kind != TerminalKind::Agent)
                    }) {
                        if let Some(work) = self.workspaces.get_mut(&session) {
                            if let Some((id, next)) = work.panes.close(pane) {
                                if let Some(id) = id.terminal() {
                                    work.hidden.insert(id);
                                }
                                work.focused = next;
                            }
                        }
                        self.activate_visible();
                    }
                }
            }
            Message::ShowAll => {
                if let Some(work) = self.session.and_then(|s| self.workspaces.get_mut(&s)) {
                    let mut hidden: Vec<_> = work.hidden.drain().collect();
                    hidden.sort_unstable();
                    for id in hidden
                        .into_iter()
                        .filter(|id| self.terminals.contains_key(id))
                    {
                        if let Some(pane) = work.panes.split(
                            pane_tree::Position::Right,
                            work.focused,
                            PaneView::Terminal(id),
                        ) {
                            work.focused = pane;
                        }
                    }
                }
                self.ui.overlay = None;
                self.reconcile();
            }
            Message::Font(delta) => {
                self.font = (self.font + delta).clamp(8.0, 26.0);
            }
            Message::ToggleEnded => {
                self.show_ended = !self.show_ended;
                ui::session_search::save_show_ended(self.show_ended);
                if self.ui.search.trim().is_empty() {
                    self.reset_session_search();
                    self.request_session_page(false);
                }
                self.refresh_rows();
            }
            Message::Reconnect(id, connection) => {
                if let Some(slot) = self.slots.get(&id) {
                    if slot.connection.load(Ordering::Relaxed) == connection
                        && slot.stream.lock().unwrap().is_none()
                    {
                        slot.reclaim.store(true, Ordering::Relaxed);
                    }
                }
            }
            Message::TakeTerminalSize(id, take) => {
                if let Some(slot) = self.slots.get(&id) {
                    if take {
                        slot.reclaim.store(true, Ordering::Relaxed);
                    } else {
                        slot.size_prompt_dismissed.store(true, Ordering::Relaxed);
                    }
                }
            }
            Message::Retry(id) => {
                if let Some(slot) = self.slots.get(&id) {
                    slot.detach(false);
                    slot.reclaim.store(true, Ordering::Relaxed);
                }
            }
            Message::Key(event) => {
                if let keyboard::Event::ModifiersChanged(modifiers) = &event {
                    self.ui.review_search.shift = modifiers.shift();
                }
                if self.ui.overlay.is_none() && matches!(self.ui.route, ui::state::Route::Review(_))
                {
                    if let Some(edit) = ui::review_search::shortcut(&event, self.ui.review_search.open) {
                        return self.review_search_edit(edit);
                    }
                }
                if self.ui.search_open
                    && self.ui.control_focus
                    && self.ui.overlay.is_none()
                    && self.ui.route == ui::state::Route::Sessions
                {
                    if let keyboard::Event::KeyPressed {
                        key: keyboard::Key::Named(key),
                        ..
                    } = &event
                    {
                        use keyboard::key::Named;
                        match key {
                            Named::ArrowUp | Named::ArrowDown => {
                                self.ui.search_index = ui::session_search::navigate(
                                    self.ui.search_index,
                                    self.search_choice_count(),
                                    *key == Named::ArrowUp,
                                );
                                return self
                                    .search_choice(self.ui.search_index)
                                    .map_or_else(Task::none, ui::session_search::reveal_choice);
                            }
                            Named::Escape => {
                                return self.ui_update(ui::state::Action::ToggleSearch)
                            }
                            _ => {}
                        }
                    }
                }
                if let keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Tab),
                    modifiers,
                    ..
                } = &event
                {
                    let modal = self.ui.overlay.is_some() && !self.approval_inline();
                    if !self.login && !modal && self.ui.route.is_sheet() {
                        return ui::controls::next_focus_in(
                            modifiers.shift(),
                            ui::controls::SHEET_SCOPE,
                        );
                    }
                    if self.login
                        || self.ui.overlay.is_some()
                        || self.ui.route != ui::state::Route::Sessions
                        || self.ui.control_focus
                    {
                        return ui::controls::next_focus(
                            modifiers.shift(),
                            self.ui.overlay.is_some(),
                        );
                    }
                }
                if let keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                } = &event
                {
                    if matches!(self.ui.overlay, Some(ui::state::Overlay::Account)) {
                        let close = self.ui_update(ui::state::Action::CloseOverlay);
                        return close.chain(self.update_inner(Message::FocusControl(
                            iced::widget::Id::new(ui::shell::ACCOUNT_BUTTON),
                        )));
                    }
                    if self.ui.route.is_sheet()
                        && (self.ui.overlay.is_none() || self.approval_inline())
                    {
                        return self.ui_update(ui::state::Action::Sessions);
                    }
                    if self.ui.overlay.is_some() {
                        return self.ui_update(ui::state::Action::CloseOverlay);
                    }
                    if self.ui.route == ui::state::Route::Sessions {
                        if let Some(pane) = self
                            .session
                            .and_then(|id| self.workspaces.get(&id))
                            .and_then(|work| work.panes.maximized())
                        {
                            return self.update_inner(Message::TogglePaneZoom(pane));
                        }
                    }
                    if self.ui.focus {
                        self.ui.focus = false;
                        self.ui.terminal_focus_pending = true;
                        return Task::none();
                    }
                    if self.ui.control_focus && self.ui.route == ui::state::Route::Sessions {
                        self.ui.terminal_focus_pending = true;
                        return Task::none();
                    }
                }
                if self.ui.overlay.is_none() && matches!(self.ui.route, ui::state::Route::Review(_))
                {
                    if let keyboard::Event::KeyPressed {
                        key: keyboard::Key::Character(key),
                        modifiers,
                        ..
                    } = &event
                    {
                        if key.eq_ignore_ascii_case("n")
                            && !(modifiers.control() || modifiers.logo() || modifiers.alt())
                        {
                            self.walk_review_threads(modifiers.shift());
                            return Task::none();
                        }
                    }
                }
                if !self.login && !self.ui.control_focus && self.approval_inline() {
                    if let keyboard::Event::KeyPressed {
                        key: keyboard::Key::Named(key @ (keyboard::key::Named::ArrowUp | keyboard::key::Named::ArrowDown)),
                        ..
                    } = &event
                    {
                        self.step_approval(*key == keyboard::key::Named::ArrowDown);
                        return Task::none();
                    }
                }
                if self.ui.overlay.is_some()
                    || (!self.login && self.ui.route != ui::state::Route::Sessions)
                {
                    return Task::none();
                }
                if self.ui.control_focus && !self.login {
                    return Task::none();
                }
                if self.login {
                    if let keyboard::Event::KeyPressed {
                        key: keyboard::Key::Named(keyboard::key::Named::Tab),
                        modifiers,
                        ..
                    } = &event
                    {
                        return if modifiers.shift() {
                            iced::widget::operation::focus_previous()
                        } else {
                            iced::widget::operation::focus_next()
                        };
                    }
                    return Task::none();
                }
                if let keyboard::Event::KeyPressed { key, modifiers, .. } = &event {
                    if matches!(key, keyboard::Key::Named(_)) && modifiers.shift() {
                        if let Some(history) =
                            keys::history_shortcut(key, *modifiers, keys::history_platform_is_mac())
                        {
                            if self
                                .focused_slot()
                                .is_some_and(|slot| slot.scroll_history(history))
                            {
                                return Task::none();
                            }
                        }
                    }
                    let command = modifiers.logo() || (modifiers.control() && modifiers.shift());
                    if let keyboard::Key::Character(value) = key {
                        let value = value.to_ascii_lowercase();
                        if command && value == "v" {
                            return self
                                .focused_slot()
                                .filter(|slot| !slot.input_blocked())
                                .map(|slot| {
                                    let target = PasteTarget::capture(&slot);
                                    iced::clipboard::read()
                                        .map(move |text| Message::Paste(target.clone(), text))
                                })
                                .unwrap_or_else(Task::none);
                        }
                        if command && value == "c" {
                            if let Some(slot) = self.focused_slot() {
                                if let Some(value) = slot.with_vt(|vt| vt.selected_text()) {
                                    if !value.is_empty() {
                                        return iced::clipboard::write::<Message>(value);
                                    }
                                }
                            }
                            return Task::none();
                        }
                        if (modifiers.logo() || modifiers.control())
                            && matches!(value.as_str(), "=" | "+" | "-")
                        {
                            self.font = (self.font + if value == "-" { -1.0 } else { 1.0 })
                                .clamp(8.0, 26.0);
                            return Task::none();
                        }
                    }
                }
                if let Some((press, submitted)) = keys::encode(&event) {
                    if let Some(slot) = self.focused_slot() {
                        slot.enqueue_input(backend::Input::Key(press, submitted));
                    }
                }
            }
            Message::Paste(target, value) => {
                if !self.login
                    && !self.ui.control_focus
                    && self.ui.overlay.is_none()
                    && self.ui.route == ui::state::Route::Sessions
                {
                    if let (Some(value), Some(slot)) = (value, self.focused_slot()) {
                        if target.matches(&slot) {
                            slot.enqueue_input(backend::Input::Paste(value));
                        }
                    }
                }
            }
            Message::Viewport(size) => {
                if self.ui.viewport != size {
                    self.dismiss_terminal_menu();
                }
                self.ui.viewport = size;
                let mut remember = self.remember_window_later();
                #[cfg(not(target_arch = "wasm32"))]
                if let (Some((_, launch)), Some(window)) = (self.settling, self.window) {
                    if size != launch {
                        let seen = iced::window::mode(window).then(move |mode| {
                            iced::window::is_maximized(window)
                                .map(move |maximized| Message::WindowModeSeen(mode, maximized))
                        });
                        remember = Task::batch([remember, seen]);
                    }
                }
                if ui::review_document_view::inline(self) && self.review_composer_line().is_some() {
                    return Task::batch([remember, ui::review_document_view::reveal_composer()]);
                }
                return remember;
            }
            Message::WindowMoved => return self.remember_window_later(),
            Message::QuietSignInOver => self.quiet_sign_in = false,
            Message::WindowSettled => {
                self.window_settled();
            }
            Message::WindowStill(revision) => {
                if revision == self.window_frame_revision {
                    self.window_settled();
                }
            }
            Message::WindowModeSeen(mode, maximized) => {
                #[cfg(not(target_arch = "wasm32"))]
                if let Some((expected, _)) = self.settling {
                    // Zoom means nothing in fullscreen, where macOS reports it off.
                    let reached = if expected.fullscreen {
                        mode == iced::window::Mode::Fullscreen
                    } else {
                        maximized
                    };
                    if reached {
                        const STILL: Duration = Duration::from_millis(300);
                        let revision = self.window_frame_revision;
                        return Task::perform(async { tokio::time::sleep(STILL).await }, move |_| {
                            Message::WindowStill(revision)
                        });
                    }
                }
                #[cfg(target_arch = "wasm32")]
                let _ = (mode, maximized);
            }
            Message::RememberWindow(revision) => {
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(window) = self.window.filter(|_| revision == self.window_frame_revision) {
                    return ui::window_size::persist(window, self.ui.viewport).discard();
                }
                #[cfg(target_arch = "wasm32")]
                let _ = revision;
            }
            Message::BeginSidebarResize => {
                self.sidebar_resize_offset =
                    Some(ui::sidebar_width::HANDLE_WIDTH - self.sidebar_resize_grip);
            }
            Message::BeginReviewRailResize(x) => {
                self.end_rail_resize();
                self.review_rail_drag = Some(ui::review_rail::Drag::new(
                    x,
                    self.ui.review_viewer.rail_width,
                ));
            }
            Message::SidebarResizeGrip(x) => self.sidebar_resize_grip = x,
            Message::BeginPanelResize => self.panel_resizing = true,
            Message::PanelHandleHot(hot) => self.ui.panel_handle_hot = hot,
            Message::RailPointer(x) => {
                if let Some(offset) = self.sidebar_resize_offset {
                    self.ui.sidebar_width = ui::sidebar_width::normalize(x + offset);
                }
                if self.panel_resizing {
                    self.ui.session_panel_width =
                        ui::session_panel::normalize(self.ui.viewport.width - x);
                }
                if let Some(drag) = &self.review_rail_drag {
                    self.ui.review_viewer.rail_width = drag.width_at(x);
                }
            }
            Message::EndRailResize => self.end_rail_resize(),
            Message::Activity => {
                if self.online
                    && !self.login
                    && self
                        .activity
                        .should_report(ui::activity::visible(), ui::state::now())
                {
                    self.api(
                        ui::state::Request::Activity,
                        "PUT",
                        "api/user/activity",
                        None,
                    );
                }
            }
            Message::WindowUnfocused => {
                self.ui.window_focused = false;
                self.ui.alerts_hovered = false;
                self.dismiss_terminal_menu();
                self.end_rail_resize();
            }
            Message::WindowFocused => {
                self.ui.window_focused = true;
                if let Some(slot) = self.focused_slot() {
                    slot.focus();
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Message::Info(info) => {
                if self.options.diagnostics {
                    println!(
                        "{}",
                        serde_json::json!({"event":"graphics","backend":info.graphics_backend,"adapter":info.graphics_adapter})
                    );
                }
            }
            Message::Window(id) => {
                self.window = Some(id);
                let size = iced::window::size(id).map(Message::Viewport);
                #[cfg(not(target_arch = "wasm32"))]
                return Task::batch([size, iced::system::information().map(Message::Info)]);
                #[cfg(target_arch = "wasm32")]
                return size;
            }
            #[cfg(not(target_arch = "wasm32"))]
            Message::Capture => {
                if let Some(window) = self.window {
                    return iced::window::screenshot(window).map(Message::Screenshot);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Message::Screenshot(screenshot) =>
            {
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(path) = &self.options.capture {
                    if let Err(error) = image::save_buffer(
                        path,
                        &screenshot.rgba,
                        screenshot.size.width,
                        screenshot.size.height,
                        image::ColorType::Rgba8,
                    ) {
                        eprintln!("Could not save screenshot: {error}");
                    }
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Message::Quit => self.request_departure(ui::departure::Destination::Close),
            #[cfg(target_os = "linux")]
            Message::PumpPages => page_pane::pump(),
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Message::NotificationClicked(destination) => {
                match ui::os_notifications::target(&destination) {
                    Some(ui::os_notifications::Target::Session(id)) => {
                        self.ui.route = ui::state::Route::Sessions;
                        self.ui.overlay = None;
                        self.select(id);
                    }
                    Some(ui::os_notifications::Target::Approval(_)) => {
                        let _ = self.ui_update(ui::state::Action::Approvals);
                    }
                    None => {}
                }
                if let Some(window) = self.window {
                    return iced::window::gain_focus(window);
                }
            }
            #[cfg(target_arch = "wasm32")]
            Message::HashChanged(fragment) => self.follow_web_route(&fragment),
        }
        Task::none()
    }
    fn close_session_search(&mut self) {
        self.ui.search_open = false;
        self.ui.show_all_search_results = false;
        self.ui.search.clear();
        self.ui.search_index = 0;
        self.reset_session_search();
        self.request_session_page(false);
        self.ui.terminal_focus_pending = true;
    }

    fn search_preview(&self) -> bool {
        self.ui.search_open && !self.ui.show_all_search_results
    }

    fn search_choices(&self) -> Vec<ui::session_search::Choice> {
        use ui::session_search::Choice;
        let query = self.ui.search.trim().to_lowercase();
        let mut buckets: Vec<_> = self
            .buckets
            .values()
            .filter(|bucket| query.is_empty() || bucket.name.to_lowercase().contains(&query))
            .collect();
        buckets.sort_by_key(|bucket| (bucket.position, bucket.id));
        let mut choices = Vec::new();
        if query.is_empty() {
            choices.extend([Choice::AllBuckets, Choice::NeedsYou]);
        }
        choices.extend(buckets.into_iter().map(|bucket| Choice::Bucket(bucket.id)));
        if !query.is_empty() {
            choices.extend(
                self.rows
                    .iter()
                    .take(ui::session_search::SWITCHER_SESSION_LIMIT)
                    .map(|row| Choice::Session(row.id)),
            );
            if !self.rows.is_empty() {
                choices.push(Choice::AllResults);
            }
        }
        choices
    }

    fn search_choice_count(&self) -> usize {
        if self.search_preview() {
            self.search_choices().len()
        } else {
            self.rows.len()
        }
    }

    fn search_choice(&self, index: usize) -> Option<ui::session_search::Choice> {
        if self.search_preview() {
            self.search_choices().get(index).copied()
        } else {
            self.rows
                .get(index)
                .map(|row| ui::session_search::Choice::Session(row.id))
        }
    }

    fn open_search_result(&mut self, id: u64) {
        if self.ui.needs_scope
            && self
                .sessions
                .get(&id)
                .is_some_and(|session| self.projects.contains_key(&session.project_id))
        {
            self.ui.needs_scope = false;
            self.ui.all = false;
        }
        self.select(id);
        self.close_session_search();
        self.refresh_rows();
    }

    fn reset_session_search(&mut self) {
        let old = std::mem::take(&mut self.ui.session_search);
        self.ui.session_search.superseded = old.superseded;
        self.ui.session_search.superseded.extend(old.pending);
        for id in old.added {
            if Some(id) != self.session {
                self.sessions.remove(&id);
            }
        }
    }

    fn request_session_page(&mut self, more: bool) {
        let search = &mut self.ui.session_search;
        if !self.online || search.pending.is_some() || (more && search.cursor.is_empty()) {
            return;
        }
        let cursor = if more {
            search.cursor.clone()
        } else {
            String::new()
        };
        if let Some(command) =
            ui::session_search::page_command(self.ui.search.trim(), self.show_ended, cursor)
        {
            search.error = None;
            search.pending = Some(self.backend.command(command));
        }
    }

    fn session_search_result(
        &mut self,
        seq: u64,
        result: &Result<Option<u64>, String>,
        data: &[u8],
    ) -> bool {
        let search = &mut self.ui.session_search;
        if search.pending != Some(seq) {
            return search.superseded.remove(&seq);
        }
        search.pending = None;
        match result
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|_| ui::session_search::decode(data))
        {
            Ok((sessions, cursor, total)) => {
                search.cursor = cursor;
                search.total = Some(total);
                for session in sessions {
                    search.record(session.id);
                    if let std::collections::btree_map::Entry::Vacant(entry) =
                        self.sessions.entry(session.id)
                    {
                        search.added.insert(session.id);
                        entry.insert(session);
                    }
                }
            }
            Err(error) => search.error = Some(error),
        }
        true
    }

    fn control(&mut self, message: &ServerMsg) {
        let old_layouts =
            matches!(message, ServerMsg::Snapshot(_)).then(|| self.data.layouts.clone());
        if matches!(
            message,
            ServerMsg::Snapshot(_) | ServerMsg::Event(ControlEvent::UserSettingChanged(_))
        ) {
            self.ui.preference_revision += 1;
        }
        if let ServerMsg::CommandResult { seq, result, data } = message {
            if self.session_lookup_result(*seq, result, data)
                || self.session_search_result(*seq, result, data)
            {
                return;
            }
            if self
                .ui
                .pending_shell
                .is_some_and(|pending| pending.seq == *seq)
                && !matches!(result, Ok(Some(_)))
            {
                self.ui.pending_shell = None;
            }
            self.catalog_command_result(*seq, result);
            self.instruction_result(*seq, result, data);
            self.spawn_result(*seq, result);
            if self.ui.pending_resume == Some(*seq) {
                self.ui.pending_resume = None;
                if let Ok(Some(id)) = result {
                    self.ui.pending_session_selection = Some(*id);
                }
            }
            self.form_result(*seq, result);
            self.review_comment_result(*seq, result);
            self.review_action_result(*seq, result);
            self.review_draft_result(*seq, result);
            self.review_viewer_result(*seq, result);
            self.review_seen_result(*seq, result.is_ok());
        }
        let active_review_removed = match self.ui.route {
            ui::state::Route::Review(id) => match message {
                ServerMsg::Snapshot(snapshot) => {
                    self.data.reviews.contains_key(&id)
                        && !snapshot.reviews.iter().any(|review| review.id == id)
                }
                ServerMsg::Event(ControlEvent::ReviewRemoved(removed)) => *removed == id,
                _ => false,
            },
            _ => false,
        };
        match message {
            ServerMsg::Snapshot(snapshot) => self.data.replace(snapshot),
            ServerMsg::Event(event) => {
                self.data.apply(event);
                self.sync_instructions();
            }
            ServerMsg::CommandResult {
                seq,
                result: Ok(Some(id)),
                ..
            } => self.created_terminal(*seq, *id),
            _ => {}
        }
        match message {
            ServerMsg::Snapshot(snapshot) => {
                self.snapshot_seen = true;
                self.ui.session_search = Default::default();
                self.buckets = snapshot.buckets.iter().map(|v| (v.id, v.clone())).collect();
                self.projects = snapshot
                    .projects
                    .iter()
                    .map(|v| (v.id, v.clone()))
                    .collect();
                self.sessions = snapshot
                    .sessions
                    .iter()
                    .map(|v| (v.id, v.clone()))
                    .collect();
                self.terminals = snapshot
                    .terminals
                    .iter()
                    .map(|v| (v.id, v.clone()))
                    .collect();
                self.request_session_page(false);
                if let Some((review, target)) = self.options.web_review.take() {
                    if let Some(entry) = self.data.reviews.get(&review) {
                        self.options.session = Some(entry.session_id);
                        self.options.web_session_view = Some(WebSessionView {
                            session: entry.session_id,
                            tab: Some(WebSessionTab::Review(review)),
                            focus: true,
                            review_target: target,
                        });
                    } else {
                        self.status = "This review is unavailable.".into();
                    }
                }
                if let Some(approval) = self.options.web_approval.take() {
                    self.options.session = None;
                    self.open_web_approvals(approval);
                } else if let Some(id) = self.options.session.take() {
                    if self.sessions.contains_key(&id) || !self.request_session_lookup(id, true) {
                        self.select(id);
                    }
                } else if let Some(id) = self.session.filter(|id| !self.sessions.contains_key(id)) {
                    self.request_session_lookup(id, true);
                }
            }
            ServerMsg::Event(event) => match event {
                ControlEvent::SecurityNotice(notice) => {
                    #[cfg(target_arch = "wasm32")]
                    ui::web_notifications::show(
                        &format!("security-{}-{}", notice.kind.as_str(), notice.subject),
                        ui::alerts::security_title(notice.kind),
                        &format!("{}: {}", notice.subject, notice.detail),
                        "",
                    );
                    #[cfg(any(target_os = "macos", target_os = "linux"))]
                    let posted = !self.ui.window_focused
                        && ui::os_notifications::show(
                            ui::alerts::security_title(notice.kind),
                            &format!("{}: {}", notice.subject, notice.detail),
                            String::new(),
                        );
                    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
                    let posted = false;
                    // A system notification stands in for the in-app one.
                    if !posted {
                        #[cfg(any(
                            target_arch = "wasm32",
                            target_os = "macos",
                            target_os = "linux"
                        ))]
                        ui::alert_sound::chime();
                        self.ui.security_notices.push(notice.clone());
                    }
                }
                ControlEvent::SessionAlert(alert) => {
                    #[cfg(any(target_arch = "wasm32", target_os = "macos", target_os = "linux"))]
                    let session = self.sessions.get(&alert.session_id);
                    #[cfg(target_arch = "wasm32")]
                    if ui::web_notifications::backgrounded() {
                        let (heading, body) = ui::alerts::message(alert, session);
                        ui::web_notifications::show(
                            &format!("{:?}-{}", alert.kind, alert.session_id),
                            &format!(
                                "{}: {heading}",
                                session
                                    .map(session_name)
                                    .unwrap_or_else(|| format!("session #{}", alert.session_id))
                            ),
                            body.unwrap_or_default(),
                            &alert.session_id.to_string(),
                        );
                    }
                    #[cfg(any(target_os = "macos", target_os = "linux"))]
                    let posted = !self.ui.window_focused && {
                        let (heading, body) = ui::alerts::message(alert, session);
                        ui::os_notifications::show(
                            &format!(
                                "{}: {heading}",
                                session
                                    .map(session_name)
                                    .unwrap_or_else(|| format!("session #{}", alert.session_id))
                            ),
                            body.unwrap_or_default(),
                            alert.session_id.to_string(),
                        )
                    };
                    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
                    let posted = false;
                    #[cfg(any(target_arch = "wasm32", target_os = "macos", target_os = "linux"))]
                    if !posted
                        && ui::alerts::keep_alert(
                            alert,
                            self.shown_session(),
                            session.map(|session| session.state),
                        )
                    {
                        ui::alert_sound::chime();
                    }
                    self.ui.alerts.retain(|card| {
                        card.session().is_none_or(|existing| {
                            existing.session_id != alert.session_id || existing.kind != alert.kind
                        })
                    });
                    // A system notification stands in for the in-app card.
                    if !posted {
                        self.ui
                            .alerts
                            .insert(0, ui::alerts::Card::new(alert.clone(), ui::state::now()));
                    }
                }
                ControlEvent::ReviewChanged(review)
                    if self.ui.route == ui::state::Route::Review(review.id) =>
                {
                    self.refresh_review_metadata();
                }
                ControlEvent::ConnectionsChanged => {
                    self.load_connections();
                    self.load_approvals();
                    if let Some(ui::state::Overlay::Approval(id)) = self.ui.overlay.clone() {
                        let path =
                            format!("api/connection-approvals/{}", ui::approvals::segment(&id));
                        self.api(
                            ui::state::Request::Page(format!("approval:{id}")),
                            "GET",
                            &path,
                            None,
                        );
                    }
                }
                ControlEvent::BucketChanged(value) => {
                    self.buckets.insert(value.id, value.clone());
                }
                ControlEvent::BucketRemoved(id) => {
                    self.buckets.remove(id);
                }
                ControlEvent::ProjectChanged(value) => {
                    self.projects.insert(value.id, value.clone());
                }
                ControlEvent::ProjectRemoved(id) => {
                    self.projects.remove(id);
                }
                ControlEvent::SessionChanged(value) => {
                    self.ui.session_search.added.remove(&value.id);
                    self.sessions.insert(value.id, value.clone());
                }
                ControlEvent::SessionRemoved(id) => {
                    self.sessions.remove(id);
                    self.workspaces.remove(id);
                    if self.session_memory.terminal_tabs.remove(id).is_some() {
                        self.save_session_memory();
                    }
                }
                ControlEvent::TerminalChanged(value) => {
                    let new = self.terminals.insert(value.id, value.clone()).is_none();
                    if new
                        && self
                            .data
                            .layouts
                            .get(&value.session_id)
                            .is_some_and(|layout| {
                                pane_layout::references_terminal(&layout.json, value.id)
                            })
                    {
                        self.refresh_saved_layout(value.session_id);
                    }
                }
                ControlEvent::TerminalRemoved(id) => {
                    self.terminals.remove(id);
                    self.slots.remove(id);
                    let affected: Vec<_> = self
                        .session_memory
                        .terminal_tabs
                        .iter()
                        .filter_map(|(session, terminal)| (terminal == id).then_some(*session))
                        .collect();
                    for session in affected {
                        self.workspaces.remove(&session);
                        self.ui.terminal_focus_pending |= self.session == Some(session)
                            && self.ui.route == ui::state::Route::Sessions;
                    }
                    let tabs = &mut self.session_memory.terminal_tabs;
                    let old_len = tabs.len();
                    tabs.retain(|_, terminal| terminal != id);
                    if tabs.len() != old_len {
                        self.save_session_memory();
                    }
                }
                _ => {}
            },
            ServerMsg::CommandResult {
                result: Err(error), ..
            } => {
                self.status = error.clone();
            }
            _ => {}
        }
        match message {
            ServerMsg::Event(ControlEvent::SessionLayoutChanged(layout)) => {
                self.refresh_saved_layout(layout.session_id);
            }
            ServerMsg::Snapshot(_) => {
                if let Some(old) = old_layouts {
                    let changed: Vec<_> = self
                        .workspaces
                        .keys()
                        .copied()
                        .filter(|id| old.get(id) != self.data.layouts.get(id))
                        .collect();
                    for id in changed {
                        self.refresh_saved_layout(id);
                    }
                }
            }
            _ => {}
        }
        if active_review_removed && matches!(self.ui.route, ui::state::Route::Review(_)) {
            self.leave_review();
        }
        self.ui.bucket_images.refresh(&self.buckets);
        self.finish_pending_shell();
        if let Some(id) = self
            .ui
            .pending_session_selection
            .filter(|id| self.sessions.contains_key(id))
        {
            self.ui.pending_session_selection = None;
            self.select(id);
        }
    }
    fn refresh(&mut self) {
        self.apply_preferences();
        if self
            .bucket
            .is_some_and(|id| !self.buckets.contains_key(&id))
        {
            self.ui.all = true;
        }
        if self.bucket.is_none_or(|id| !self.buckets.contains_key(&id)) {
            self.bucket = self
                .buckets
                .values()
                .find(|b| b.is_default)
                .or_else(|| self.buckets.values().next())
                .map(|b| b.id);
        }
        if self.session.is_none() && self.ui.route != ui::state::Route::Approvals {
            self.choose_session();
        }
        self.reconcile();
        self.refresh_rows();
        self.pump_warm_previews();
    }
    fn in_bucket(&self, session: &Session) -> bool {
        self.ui.all
            || self
                .projects
                .get(&session.project_id)
                .map(|p| Some(p.bucket_id) == self.bucket)
                .unwrap_or(false)
    }
    fn request_session_lookup(&mut self, id: u64, exact: bool) -> bool {
        if !self.online {
            return false;
        }
        let seq = self
            .backend
            .command(pm_protocol::domain::ClientMsg::GetSession { session_id: id });
        self.session_lookups.insert(seq, (id, exact));
        self.active_session_lookup = Some(seq);
        true
    }

    fn session_lookup_result(
        &mut self,
        seq: u64,
        result: &Result<Option<u64>, String>,
        data: &[u8],
    ) -> bool {
        let Some((id, exact)) = self.session_lookups.remove(&seq) else {
            return false;
        };
        if self.active_session_lookup != Some(seq) {
            return true;
        }
        self.active_session_lookup = None;
        if result.is_ok() {
            if let Ok((sessions, _, _)) = ui::session_search::decode(data) {
                if let Some(session) = sessions.into_iter().find(|session| session.id == id) {
                    self.sessions.entry(id).or_insert(session);
                }
            }
        }
        if exact && self.session == Some(id) {
            return true;
        }
        if exact
            || self
                .sessions
                .get(&id)
                .is_some_and(|session| self.in_bucket(session))
        {
            self.select(id);
        } else {
            if self.ui.all {
                self.session_memory.selected = None;
            } else if let Some(bucket) = self.bucket {
                self.session_memory.buckets.remove(&bucket);
            }
            self.choose_session();
        }
        true
    }

    fn choose_session(&mut self) {
        if self.active_session_lookup.is_some() {
            return;
        }
        let remembered = if self.ui.all {
            self.session_memory.selected
        } else {
            self.bucket
                .and_then(|bucket| self.session_memory.buckets.get(&bucket).copied())
        };
        if let Some(id) = remembered {
            if self
                .sessions
                .get(&id)
                .is_some_and(|session| self.in_bucket(session))
            {
                self.select(id);
                return;
            }
            if !self.sessions.contains_key(&id) && self.request_session_lookup(id, false) {
                return;
            }
        }
        let id = self
            .sessions
            .values()
            .filter(|session| self.in_bucket(session))
            .max_by_key(|session| {
                (
                    session.ended_at_unix_ms.is_none(),
                    session.last_activity_at_unix_ms,
                )
            })
            .map(|session| session.id);
        if let Some(id) = id {
            self.select(id);
        }
    }
    fn select(&mut self, id: u64) {
        self.active_session_lookup = None;
        self.ui.terminal_focus_pending = true;
        self.ui.route = ui::state::Route::Sessions;
        self.ui.overlay = None;
        self.session = Some(id);
        if let Some(session) = self.sessions.get(&id) {
            self.bucket = self.projects.get(&session.project_id).map(|p| p.bucket_id);
        }
        self.remember_session();
        if let Some(view) = self
            .options
            .web_session_view
            .take()
            .filter(|view| view.session == id)
        {
            self.ui.focus |= view.focus;
            match view.tab {
                Some(WebSessionTab::Agent) => {
                    if let Some(terminal) = self.terminals.values().find(|terminal| {
                        terminal.session_id == id && terminal.kind == TerminalKind::Agent
                    }) {
                        self.select_terminal(terminal.id);
                    } else {
                        let _ = self.ui_update(ui::state::Action::AgentTab);
                    }
                }
                Some(WebSessionTab::Shell(terminal))
                    if self.terminals.get(&terminal).is_some_and(|terminal| {
                        terminal.session_id == id && terminal.kind == TerminalKind::Shell
                    }) =>
                {
                    self.select_terminal(terminal)
                }
                Some(WebSessionTab::Review(review))
                    if self
                        .data
                        .reviews
                        .get(&review)
                        .is_some_and(|review| review.session_id == id) =>
                {
                    self.review_edit(ui::reviews::Edit::OpenAt(review, view.review_target));
                }
                _ => {}
            }
        }
        self.reconcile();
        self.refresh_rows();
        self.pump_warm_previews();
    }
    fn remember_session(&mut self) {
        let scope_bucket = self.bucket.filter(|_| !self.ui.all);
        let selected = self.session.filter(|id| self.sessions.contains_key(id));
        let mut changed = self.session_memory.scope_bucket != scope_bucket
            || self.session_memory.selected != selected
            || self.session_memory.needs_scope != self.ui.needs_scope;
        self.session_memory.scope_bucket = scope_bucket;
        self.session_memory.needs_scope = self.ui.needs_scope;
        self.session_memory.selected = selected;
        if let (Some(bucket), Some(id)) = (self.bucket, selected) {
            changed |= self.session_memory.buckets.insert(bucket, id) != Some(id);
        }
        if self.capture_terminal_scroll() || changed {
            self.save_session_memory();
        }
    }

    fn capture_terminal_scroll(&mut self) -> bool {
        let mut changed = false;
        for slot in self.recent.iter().rev().filter_map(|id| self.slots.get(id)) {
            if slot.frame_live.load(Ordering::Relaxed) {
                changed |= self.session_memory.remember_scroll(
                    slot.id,
                    slot.generation,
                    slot.scrollback_distance.load(Ordering::Relaxed),
                );
            }
        }
        changed
    }

    fn save_session_memory(&self) {
        if let Some(scope) = self.session_memory_scope.as_deref() {
            ui::session_memory::save(scope, &self.session_memory);
        }
    }

    fn fetch_ended_pane_output(&mut self, session: u64) {
        if !self.online || !self.sessions_shown() {
            return;
        }
        let keys: HashSet<_> = self
            .workspaces
            .get(&session)
            .into_iter()
            .flat_map(|work| work.panes.iter())
            .filter_map(|(_, view)| {
                let PaneView::Ended(id) = view else {
                    return None;
                };
                pane_layout::ended_output(&self.data.layouts.get(&session)?.json, session, id)
            })
            .collect();
        self.ui.pane_output.retain(|key, _| keys.contains(key));
        for key in keys {
            if self.ui.pane_output.contains_key(&key) || self.ui.requests.values().any(|request| matches!(request, ui::state::Request::PaneOutput(pending) if *pending == key)) { continue; }
            let segment = ui::approvals::segment(&key.pane);
            self.api(
                ui::state::Request::PaneOutput(key),
                "GET",
                &format!("api/sessions/{session}/panes/{segment}/output"),
                None,
            );
        }
    }
    fn controller_page_url(&self, path: &str) -> Option<String> {
        #[cfg(not(target_arch = "wasm32"))]
        let origin = backend::controller_origin(&self.address).ok()?;
        #[cfg(target_arch = "wasm32")]
        let origin = url::Url::parse(&self.address).ok()?;
        origin.join(path).ok().map(|url| url.to_string())
    }

    fn pane_mutation_pending(&self, session: u64, pane: &str) -> bool {
        self.ui.requests.values().any(|request| matches!(request, ui::state::Request::PaneMutation(id, current) if *id == session && current == pane))
    }
    fn mutate_pane(&mut self, session: u64, pane: String, action: &str) {
        if self.pane_mutation_pending(session, &pane) {
            return;
        }
        let segment = ui::approvals::segment(&pane);
        self.layout_edits.remove(&session);
        self.api(
            ui::state::Request::PaneMutation(session, pane),
            "POST",
            &format!("api/sessions/{session}/panes/{segment}/{action}"),
            None,
        );
    }
    fn saving_layout(&self, session: u64) -> bool {
        self.ui.requests.values().any(
            |request| matches!(request, ui::state::Request::SavePaneLayout(id) if *id == session),
        )
    }

    fn queue_layout_edit(&mut self, session: u64) {
        const SAVE_IDLE_MS: i64 = 350;
        let body = self.data.layouts.get(&session).and_then(|saved| {
            let work = self.workspaces.get(&session)?;
            let root = self.layout_root(session)?;
            pane_layout::edit(&saved.json, root.id, &work.panes, shell_tab(root))
        });
        if let Some(body) = body {
            self.layout_edits.insert(
                session,
                (ui::state::now().saturating_add(SAVE_IDLE_MS), body),
            );
        } else {
            self.layout_edits.remove(&session);
        }
    }

    fn flush_layout_edits(&mut self, now: i64) {
        if !self.online {
            return;
        }
        let ready: Vec<_> = self
            .layout_edits
            .iter()
            .filter_map(|(id, (deadline, _))| {
                (*deadline <= now && !self.saving_layout(*id)).then_some(*id)
            })
            .collect();
        for id in ready {
            if let Some((_, body)) = self.layout_edits.remove(&id) {
                self.api(
                    ui::state::Request::SavePaneLayout(id),
                    "POST",
                    &format!("api/sessions/{id}/layout"),
                    Some(body),
                );
            }
        }
    }

    fn refresh_saved_layout(&mut self, session: u64) {
        self.layout_edits.remove(&session);
        let Some(work) = self.workspaces.get(&session) else {
            return;
        };
        let Some(root) = self.layout_root(session) else {
            return;
        };
        let previous_focus = work.panes.get(work.focused).cloned();
        let previous_zoom = work.panes.maximized().and_then(|pane| work.panes.get(pane));
        let (mut panes, root_pane) = self.initial_panes(root);
        let zoom = panes
            .iter()
            .find_map(|(pane, view)| (Some(view) == previous_zoom).then_some(pane));
        if let Some(pane) = zoom {
            panes.maximize(pane);
        }
        let focused = panes
            .iter()
            .find_map(|(pane, id)| (Some(id) == previous_focus.as_ref()).then_some(pane))
            .unwrap_or(root_pane);
        let work = self.workspaces.get_mut(&session).unwrap();
        work.panes = panes;
        work.focused = zoom.unwrap_or(focused);
    }
    fn layout_root(&self, session: u64) -> Option<&Terminal> {
        let saved = self.data.layouts.get(&session);
        self.session_memory
            .terminal_tabs
            .get(&session)
            .and_then(|id| self.terminals.get(id))
            .filter(|terminal| {
                terminal.session_id == session
                    && !saved.is_some_and(|layout| {
                        pane_layout::references_terminal(&layout.json, terminal.id)
                    })
            })
            .or_else(|| {
                self.terminals.values().find(|terminal| {
                    terminal.session_id == session && terminal.kind == TerminalKind::Agent
                })
            })
    }

    fn initial_panes(&self, terminal: &Terminal) -> (pane_tree::State<PaneView>, pane_tree::Pane) {
        if let Some(saved) = self.data.layouts.get(&terminal.session_id) {
            if let Some(tree) = pane_layout::restore(&saved.json, terminal.id, shell_tab(terminal))
            {
                let panes = pane_tree::State::from_tree(tree);
                let focused = panes
                    .iter()
                    .find_map(|(pane, id)| (id.terminal() == Some(terminal.id)).then_some(pane));
                if let Some(focused) = focused {
                    return (panes, focused);
                }
            }
        }
        pane_tree::State::new(PaneView::Terminal(terminal.id))
    }
    fn reconcile(&mut self) {
        let Some(session) = self.session else { return };
        let mut terminals: Vec<_> = self
            .terminals
            .values()
            .filter(|t| t.session_id == session)
            .cloned()
            .collect();
        terminals.sort_by_key(|t| (!matches!(t.kind, TerminalKind::Agent), t.created_at_unix_ms));
        if !self.workspaces.contains_key(&session) {
            if let Some(first) = self.layout_root(session).or_else(|| terminals.first()) {
                let (panes, focused) = self.initial_panes(first);
                self.workspaces.insert(
                    session,
                    Workspace {
                        panes,
                        focused,
                        hidden: HashSet::new(),
                    },
                );
            }
        }
        let saved = self
            .data
            .layouts
            .get(&session)
            .map(|layout| layout.json.clone());
        if let Some(work) = self.workspaces.get_mut(&session) {
            let missing: Vec<_> = work
                .panes
                .iter()
                .filter(|(_, id)| {
                    id.terminal().is_some_and(|id| {
                        !terminals.iter().any(|t| t.id == id)
                            && !saved
                                .as_deref()
                                .is_some_and(|json| pane_layout::references_terminal(json, id))
                    })
                })
                .map(|(pane, _)| pane)
                .collect();
            for pane in missing {
                if let Some((_, sibling)) = work.panes.close(pane) {
                    work.focused = sibling;
                } else if let Some(first) = terminals.first() {
                    let (panes, focused) = pane_tree::State::new(PaneView::Terminal(first.id));
                    work.panes = panes;
                    work.focused = focused;
                }
            }
        }
        let locked = self
            .data
            .layouts
            .get(&session)
            .map(|layout| pane_layout::input_locked_terminals(&layout.json))
            .unwrap_or_default();
        for terminal in terminals {
            let make_slot = || {
                let slot = self.backend.slot(terminal.id, terminal.generation);
                if let Some(distance) = self
                    .session_memory
                    .scroll_distance(terminal.id, terminal.generation)
                {
                    slot.scrollback_distance.store(distance, Ordering::Relaxed);
                    slot.restore_scroll.store(true, Ordering::Relaxed);
                }
                slot
            };
            let slot = self.slots.entry(terminal.id).or_insert_with(make_slot);
            if slot.generation != terminal.generation {
                *slot = make_slot();
            }
            slot.input_locked
                .store(locked.contains(&terminal.id), Ordering::Relaxed);
        }
        if let Some(id) = self.ui.pending_pane_focus.get(&session).and_then(|pane| {
            pane_layout::terminal_for_pane(&self.data.layouts.get(&session)?.json, pane)
        }) {
            if let Some(work) = self.workspaces.get_mut(&session) {
                let pane = work
                    .panes
                    .iter()
                    .find_map(|(pane, terminal)| (terminal.terminal() == Some(id)).then_some(pane));
                if let Some(pane) = pane {
                    if work.panes.maximized().is_some_and(|zoom| zoom != pane) {
                        work.panes.restore();
                    }
                    work.focused = pane;
                    self.ui.pending_pane_focus.remove(&session);
                    self.ui.terminal_focus_pending = self.ui.route == ui::state::Route::Sessions;
                }
            }
        }
        for (id, slot) in &self.slots {
            let worker = self
                .terminals
                .get(id)
                .and_then(|terminal| self.sessions.get(&terminal.session_id))
                .and_then(|session| self.data.workers.get(&session.worker_id));
            slot.worker_unavailable.store(
                worker.is_none_or(|worker| !worker.online),
                Ordering::Relaxed,
            );
        }
        self.fetch_ended_pane_output(session);
        self.activate_visible();
        self.restore_visible_previews();
    }
    fn activate_visible(&mut self) {
        let visible: HashSet<u64> = self
            .session
            .and_then(|s| self.workspaces.get(&s))
            .map(|w| w.visible_terminals().collect())
            .unwrap_or_default();
        let visible =
            if self.sessions_shown() && self.ended_agent().is_none() && !self.missing_session() {
                visible
            } else {
                HashSet::new()
            };
        for (id, slot) in &self.slots {
            let was = slot.active.swap(visible.contains(id), Ordering::Relaxed);
            if !was && visible.contains(id) {
                slot.activate();
            }
        }
        let focused = self
            .focused_slot()
            .map(|slot| slot.id)
            .filter(|id| visible.contains(id));
        remember_visible_terminals(&mut self.recent, &visible, focused, |id| {
            self.slots.contains_key(&id)
        });
        for (id, slot) in &self.slots {
            if !slot.active.load(Ordering::Relaxed) && !self.recent.contains(id) {
                slot.detach(true);
            }
        }
    }
    fn focused_slot(&self) -> Option<Arc<Slot>> {
        if self.ended_agent().is_some() || self.missing_session() {
            return None;
        }
        let work = self.workspaces.get(&self.session?)?;
        let pane = work.panes.maximized().unwrap_or(work.focused);
        self.slots.get(&work.panes.get(pane)?.terminal()?).cloned()
    }
    fn sidebar_visible(&self, session: &Session) -> bool {
        self.show_ended
            || !ui::session_status::ended(session.state)
            || self.session == Some(session.id)
    }

    fn active_state_filter(&self) -> Option<pm_protocol::domain::SessionState> {
        self.ui.state.filter(|state| {
            self.sessions.values().any(|session| {
                self.sidebar_visible(session) && ui::state::rollup(session.state) == *state
            })
        })
    }

    fn refresh_rows(&mut self) {
        self.ui.session_status = ui::session_status::Index::build(&self.sessions, |id| {
            self.projects.get(&id).map(|p| p.bucket_id)
        });
        let active_filter = self.active_state_filter();
        let searching = !self.ui.search.trim().is_empty();
        let listed = |session: &Session| {
            if searching {
                self.ui.session_search.rank(session.id).is_some()
            } else {
                let selected_without_bucket =
                    self.bucket.is_none() && self.session == Some(session.id);
                (self.in_bucket(session) || selected_without_bucket)
                    && self.sidebar_visible(session)
            }
        };
        let matches = |session: &Session| {
            active_filter.is_none_or(|state| ui::state::rollup(session.state) == state)
                && (searching
                    || !self.ui.needs_scope
                    || self.ui.session_status.awaits_user.contains(&session.id))
        };
        let mut sessions: Vec<_> = self
            .sessions
            .values()
            .filter(|session| listed(session) && matches(session))
            .collect();
        if !searching {
            let parents: std::collections::HashSet<u64> = sessions
                .iter()
                .filter_map(|session| session.spawned_by_session_id)
                .collect();
            sessions.extend(self.sessions.values().filter(|session| {
                session.role == pm_protocol::domain::SessionRole::Supervisor
                    && parents.contains(&session.id)
                    && listed(session)
                    && !matches(session)
            }));
        }
        if self.ui.search.trim().is_empty() {
            sessions.sort_by(|a, b| ui::format::by_salience(a, b));
        } else {
            sessions.sort_by_key(|s| self.ui.session_search.rank(s.id));
        }
        self.rows = Arc::new(
            sessions
                .into_iter()
                .map(|s| SessionRow {
                    id: s.id,
                    title: session_name(s),
                    headline: ui::format::report_text(s.headline.trim()),
                })
                .collect(),
        );
        if searching {
            self.ui.search_index = self
                .ui
                .search_index
                .min(self.search_choice_count().saturating_sub(1));
        }
        self.revision += 1;
    }
    #[cfg(target_arch = "wasm32")]
    fn ime_slot(&self) -> Option<Arc<Slot>> {
        if self.login
            || self.ui.overlay.is_some()
            || self.ui.control_focus
            || self.ui.route != ui::state::Route::Sessions
        {
            return None;
        }
        self.focused_slot().filter(|slot| !slot.input_blocked())
    }

    fn view(&self) -> Element<'_, Message> {
        #[cfg(target_arch = "wasm32")]
        terminal_widget::set_browser_ime_target(
            &self
                .ime_slot()
                .as_deref()
                .map(terminal_widget::browser_ime_owner)
                .unwrap_or_default(),
        );
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if self.ui.alerts.is_empty() || self.ui.overlay.is_some() {
            page_pane::clear_cover(page_pane::ALERT_COVER);
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if !self.overlay_is_menu() {
            page_pane::clear_cover(page_pane::MENU_COVER);
        }
        #[cfg(target_os = "macos")]
        page_pane::block_input(self.page_clicks_go_to_the_app());
        #[cfg(target_os = "macos")]
        page_layering::set_backdrop(self.ui.design.color("bg"));
        #[cfg(any(target_arch = "wasm32", target_os = "macos", target_os = "linux"))]
        page_pane::sync_views(
            self.session_pane_views()
                .filter_map(|(session, view, visible)| match view {
                    PaneView::Page(id) => self.pane_page_url(session, id).map(|url| {
                        #[cfg(not(target_os = "macos"))]
                        let visible = visible && self.ui.overlay.is_none();
                        #[cfg(any(target_os = "macos", target_os = "linux"))]
                        let visible = visible && self.native_pages_visible();
                        (url, visible)
                    }),
                    PaneView::Collapsed(id) => {
                        self.pane_page_url(session, id).map(|url| (url, false))
                    }
                    _ => None,
                }),
        );
        if cfg!(target_arch = "wasm32") && self.restoring() {
            self.splash_view()
        } else if self.login && self.quiet_sign_in && self.pending {
            let d = self.ui.design;
            iced::widget::container(iced::widget::space::horizontal())
                .width(iced::Fill)
                .height(iced::Fill)
                .style(move |_| iced::widget::container::Style {
                    background: Some(d.color("bg").into()),
                    ..Default::default()
                })
                .into()
        } else if self.login {
            self.login_view()
        } else {
            ui::controls::with_shell_shortcuts(ui::shell::view(self))
        }
    }
    /// Whether a quiet sign-in is still checking the saved session or waiting
    /// for the first snapshot after it succeeded.
    fn restoring(&self) -> bool {
        self.quiet_sign_in && (self.login && self.pending || !self.login && !self.snapshot_seen)
    }
    fn brand(&self) -> iced::widget::Svg<'_> {
        let d = self.ui.design;
        iced::widget::svg(iced::widget::svg::Handle::from_memory(if d.dark {
            include_bytes!("../../../web/public/brand/puppet-master-lockup-color-dark.svg")
                .as_slice()
        } else {
            include_bytes!("../../../web/public/brand/puppet-master-lockup-color-light.svg")
                .as_slice()
        }))
        .width(264)
        .height(82)
    }
    /// The brand over the page background while the browser build checks for
    /// a signed-in session and loads its first snapshot, matching the page's
    /// loading screen so a reload never shows the login form or an empty
    /// workspace to someone already signed in.
    fn splash_view(&self) -> Element<'_, Message> {
        let d = self.ui.design;
        iced::widget::container(self.brand())
            .center(iced::Fill)
            .style(move |_| iced::widget::container::Style {
                background: Some(d.color("bg").into()),
                ..Default::default()
            })
            .into()
    }
    fn login_view(&self) -> Element<'_, Message> {
        let d = self.ui.design;
        let mut form = column![
            self.brand(),
            ui::shell::txt(
                d,
                if self.setup_required {
                    "create your daemon account"
                } else {
                    "log in to your daemon"
                },
                13.0
            )
            .color(d.color("muted"))
        ]
        .spacing(14);
        #[cfg(not(target_arch = "wasm32"))]
        {
            form = form.push(
                column![
                    ui::shell::txt(d, d.label("controller"), 11.0),
                    ui::controls::input("Controller address", &self.address)
                        .font(d.font())
                        .padding([7, 9])
                        .style(ui::design::input)
                        .on_input(Message::Address)
                ]
                .spacing(5),
            );
        }
        form = form.push(
            column![
                ui::shell::txt(d, d.label("username"), 11.0),
                ui::controls::input("", &self.username)
                    .id("login-username")
                    .font(d.font())
                    .padding([7, 9])
                    .style(ui::design::input)
                    .on_input(Message::Username)
            ]
            .spacing(5),
        );
        form = form.push(
            column![
                ui::shell::txt(d, d.label("password"), 11.0),
                ui::controls::input("", &self.password)
                    .secure(true)
                    .font(d.font())
                    .padding([7, 9])
                    .style(ui::design::input)
                    .on_input(Message::Password)
                    .on_submit(Message::Connect)
            ]
            .spacing(5),
        );
        if !self.status.is_empty() {
            form = form.push(ui::shell::txt(d, &self.status, 12.0).color(d.color("red")));
        }
        form = form.push(
            button(ui::shell::txt(
                d,
                d.label(if self.pending {
                    "connecting…"
                } else if self.setup_required {
                    "create account"
                } else {
                    "log in"
                }),
                11.0,
            ))
            .padding([5, 10])
            .width(Fill)
            .style(ui::design::control)
            .on_press_maybe((!self.pending).then_some(Message::Connect)),
        );
        container(
            container(form)
                .padding(28)
                .width(320)
                .style(move |_| d.card()),
        )
        .center(Fill)
        .style(ui::design::background)
        .into()
    }
}
fn shell_tab(terminal: &Terminal) -> Option<u64> {
    (terminal.kind == TerminalKind::Shell).then_some(terminal.id)
}
fn session_name(s: &Session) -> String {
    [&s.goal, &s.task_title, &s.headline]
        .into_iter()
        .find(|text| !text.is_empty())
        .map_or_else(
            || format!("session {}", s.id),
            |text| ui::format::report_text(text),
        )
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod terminal_lifecycle_tests {
    use super::*;
    #[test]
    fn closing_the_selected_shell_restores_the_agent_and_terminal_input() {
        use pm_protocol::domain::TerminalRunState;
        let mut app = App::boot().0;
        app.sessions.insert(
            1,
            ui::session_status::test_session(1, pm_protocol::domain::SessionState::Idle),
        );
        for (id, kind) in [(2, TerminalKind::Agent), (3, TerminalKind::Shell)] {
            app.terminals.insert(
                id,
                Terminal {
                    id,
                    session_id: 1,
                    kind,
                    title: String::new(),
                    cwd: String::new(),
                    created_at_unix_ms: 0,
                    generation: 1,
                    state: TerminalRunState::Running,
                    started_at_unix_ms: None,
                    ended_at_unix_ms: None,
                    exit_code: None,
                    scrollback_available: false,
                },
            );
        }
        app.select(1);
        app.select_terminal(3);
        app.ui.terminal_focus_pending = false;
        app.control(&ServerMsg::Event(ControlEvent::TerminalRemoved(3)));
        app.refresh();

        assert_eq!(app.focused_slot().map(|slot| slot.id), Some(2));
        assert!(app.ui.terminal_focus_pending);
        assert!(!app.session_memory.terminal_tabs.contains_key(&1));
    }

    #[test]
    fn review_removal_restores_terminal_focus_only_for_the_selected_review() {
        use pm_protocol::domain::Review;
        let mut app = App::boot().0;
        app.ui.route = ui::state::Route::Review(9);
        app.ui.focus = true;
        app.ui.terminal_focus_pending = false;
        app.data.reviews.insert(
            9,
            Review {
                id: 9,
                ..Default::default()
            },
        );

        app.control(&ServerMsg::Event(ControlEvent::ReviewRemoved(5)));
        assert_eq!(app.ui.route, ui::state::Route::Review(9));
        assert!(app.ui.focus);

        app.control(&ServerMsg::Event(ControlEvent::ReviewRemoved(9)));
        assert_eq!(app.ui.route, ui::state::Route::Sessions);
        assert!(!app.ui.focus);
        assert!(app.ui.terminal_focus_pending);
        assert!(!app.data.reviews.contains_key(&9));
    }

    #[test]
    fn a_reconnect_snapshot_closes_a_review_finished_while_disconnected() {
        use pm_protocol::domain::{Review, Snapshot};
        let mut app = App::boot().0;
        let review = Review {
            id: 9,
            ..Default::default()
        };
        app.data.reviews.insert(9, review.clone());
        app.ui.route = ui::state::Route::Review(9);

        app.control(&ServerMsg::Snapshot(Snapshot {
            reviews: vec![review],
            ..Default::default()
        }));
        assert_eq!(app.ui.route, ui::state::Route::Review(9));

        app.control(&ServerMsg::Snapshot(Snapshot::default()));
        assert_eq!(app.ui.route, ui::state::Route::Sessions);
        assert!(app.ui.terminal_focus_pending);
    }

    #[test]
    fn a_quiet_sign_in_restores_until_the_first_snapshot_or_a_refusal() {
        let (mut app, _) = App::boot();
        app.login = true;
        app.pending = true;
        app.quiet_sign_in = true;
        assert!(app.restoring(), "checking the saved session");
        app.login = false;
        app.pending = false;
        assert!(app.restoring(), "signed in, workspace not loaded yet");
        app.control(&ServerMsg::Snapshot(
            pm_protocol::domain::Snapshot::default(),
        ));
        assert!(!app.restoring());
        app.login = true;
        app.snapshot_seen = false;
        assert!(!app.restoring(), "signed out shows the login form");
        app.quiet_sign_in = false;
        app.login = false;
        assert!(!app.restoring(), "a typed sign-in never shows the splash");
    }
    fn press(app: &mut App, named: keyboard::key::Named) {
        let key = keyboard::Key::Named(named);
        let _ = app.update_inner(Message::Key(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        }));
    }

    fn approvals_fixture(app: &mut App) {
        app.login = false;
        app.ui.viewport = iced::Size::new(1400.0, 900.0);
        app.ui.pages.insert(
            "approvals".into(),
            serde_json::json!([
                {"id":"done","status":"denied","created_at":3},
                {"id":"older","status":"pending","created_at":1},
                {"id":"newer","status":"pending","created_at":2},
            ]),
        );
    }

    #[test]
    fn settings_and_approvals_open_over_the_session_view_and_escape_closes_them() {
        let (mut app, _) = App::boot();
        let _ = app.ui_update(ui::state::Action::Settings("appearance".into()));
        assert!(
            app.sessions_shown(),
            "terminals stay attached under the sheet"
        );
        press(&mut app, keyboard::key::Named::Escape);
        assert_eq!(app.ui.route, ui::state::Route::Sessions);

        approvals_fixture(&mut app);
        let _ = app.ui_update(ui::state::Action::Approvals);
        assert!(app.sessions_shown());
        assert!(app.approval_inline());
        press(&mut app, keyboard::key::Named::Escape);
        assert_eq!(app.ui.route, ui::state::Route::Sessions);
        assert!(app.ui.overlay.is_none());
    }

    #[test]
    fn a_settings_sheet_takes_clicks_that_would_otherwise_reach_a_page() {
        let (mut app, _) = App::boot();
        assert!(!app.page_clicks_go_to_the_app());
        let _ = app.ui_update(ui::state::Action::Settings("models".into()));
        assert!(app.page_clicks_go_to_the_app());
        let _ = app.ui_update(ui::state::Action::Sessions);
        assert!(!app.page_clicks_go_to_the_app());
        app.ui.overlay = Some(ui::state::Overlay::ShareMenu(
            5,
            iced::Point::new(12.0, 24.0),
        ));
        assert!(app.page_clicks_go_to_the_app());
    }

    #[test]
    fn the_approvals_sheet_selects_the_newest_waiting_call_and_arrows_move_through_the_list() {
        let (mut app, _) = App::boot();
        approvals_fixture(&mut app);
        let selected = |app: &App| match &app.ui.overlay {
            Some(ui::state::Overlay::Approval(id)) => id.clone(),
            other => panic!("expected a selected approval, got {other:?}"),
        };
        let _ = app.ui_update(ui::state::Action::Approvals);
        assert_eq!(selected(&app), "newer");
        press(&mut app, keyboard::key::Named::ArrowDown);
        assert_eq!(selected(&app), "older");
        press(&mut app, keyboard::key::Named::ArrowDown);
        assert_eq!(selected(&app), "done");
        press(&mut app, keyboard::key::Named::ArrowDown);
        assert_eq!(selected(&app), "done", "the last row stays selected");
        press(&mut app, keyboard::key::Named::ArrowUp);
        assert_eq!(selected(&app), "older");
    }

    #[test]
    fn opening_an_approval_from_elsewhere_shows_it_in_the_approvals_sheet() {
        let (mut app, _) = App::boot();
        approvals_fixture(&mut app);
        let _ = app.ui_update(ui::state::Action::Approval("older".into()));
        assert_eq!(app.ui.route, ui::state::Route::Approvals);
        assert!(matches!(
            &app.ui.overlay,
            Some(ui::state::Overlay::Approval(id)) if id == "older"
        ));
        assert!(app.approval_inline());
    }

    #[test]
    fn a_narrow_window_keeps_the_approval_as_its_own_dialog() {
        let (mut app, _) = App::boot();
        approvals_fixture(&mut app);
        app.ui.viewport = iced::Size::new(600.0, 900.0);
        let _ = app.ui_update(ui::state::Action::Approvals);
        assert!(
            app.ui.overlay.is_none(),
            "nothing is selected without a detail pane"
        );
        let _ = app.ui_update(ui::state::Action::Approval("older".into()));
        assert!(!app.approval_inline());
        press(&mut app, keyboard::key::Named::Escape);
        assert_eq!(
            app.ui.route,
            ui::state::Route::Approvals,
            "escape closes the dialog first"
        );
        assert!(app.ui.overlay.is_none());
    }

    #[test]
    fn an_approval_deep_link_takes_precedence_over_a_saved_session() {
        let mut app = App::boot().0;
        app.options.session = Some(4);
        app.options.web_approval = ui::approvals::web_route("#/approvals/example-approval");
        app.control(&ServerMsg::Snapshot(pm_protocol::domain::Snapshot {
            sessions: vec![ui::session_status::test_session(
                4,
                pm_protocol::domain::SessionState::Idle,
            )],
            ..Default::default()
        }));
        app.refresh();

        assert_eq!(app.ui.route, ui::state::Route::Approvals);
        assert!(
            matches!(app.ui.overlay, Some(ui::state::Overlay::Approval(ref id)) if id == "example-approval")
        );
        assert!(app.ui.latest.contains_key("approval:example-approval"));
        assert!(app.options.session.is_none());
    }

    #[test]
    fn standalone_review_uses_the_owning_session_from_the_snapshot() {
        let mut app = App::boot().0;
        app.options.web_review = standalone_web_review("#/review/9?file=example.rs&thread=12");
        assert_eq!(
            app.options.web_review,
            Some((
                9,
                ui::reviews::Target {
                    file: Some("example.rs".into()),
                    view: None,
                    thread: Some(12)
                }
            ))
        );
        assert_eq!(standalone_web_review("#/review/9/extra"), None);
        app.control(&ServerMsg::Snapshot(pm_protocol::domain::Snapshot {
            sessions: vec![ui::session_status::test_session(
                4,
                pm_protocol::domain::SessionState::Idle,
            )],
            reviews: vec![pm_protocol::domain::Review {
                id: 9,
                session_id: 4,
                ..Default::default()
            }],
            ..Default::default()
        }));
        assert_eq!(app.session, Some(4));
        assert_eq!(app.ui.route, ui::state::Route::Review(9));
        assert_eq!(app.ui.review.file, "example.rs");
        assert_eq!(app.ui.review.requested_thread, Some(12));
        app.review_detail_result(
            9,
            app.ui.review.generation,
            serde_json::json!({
                "files": ["example.rs", "thread.rs"],
                "viewer": {"last_thread_id": 8},
                "threads": [
                    {"id": 8, "path": "example.rs", "current_line": 2},
                    {"id": 12, "path": "thread.rs", "current_line": 5}
                ]
            }),
        );
        assert_eq!(app.ui.review.file, "thread.rs");
        assert_eq!(
            app.ui.review_viewer.thread_jump,
            Some((9, "thread.rs".into(), 12))
        );

        assert!(app.ui.focus);
    }

    #[test]
    fn a_shell_deep_link_activates_only_the_target_terminal() {
        use pm_protocol::domain::TerminalRunState;
        let mut app = App::boot().0;
        app.sessions.insert(
            1,
            ui::session_status::test_session(1, pm_protocol::domain::SessionState::Idle),
        );
        for (id, kind) in [(2, TerminalKind::Agent), (3, TerminalKind::Shell)] {
            app.terminals.insert(
                id,
                Terminal {
                    id,
                    session_id: 1,
                    kind,
                    title: String::new(),
                    cwd: String::new(),
                    created_at_unix_ms: 0,
                    generation: 1,
                    state: TerminalRunState::Running,
                    started_at_unix_ms: None,
                    ended_at_unix_ms: None,
                    exit_code: None,
                    scrollback_available: false,
                },
            );
        }
        for id in [2, 3] {
            let slot = app.backend.slot(id, 1);
            slot.active.store(false, Ordering::Relaxed);
            app.slots.insert(id, slot);
        }
        app.options.web_session_view = web_session_view("#/session/1?tab=3");
        app.select(1);

        assert_eq!(app.focused_slot().map(|slot| slot.id), Some(3));
        assert_eq!(app.slots[&2].activation.load(Ordering::Relaxed), 0);
        assert_eq!(app.slots[&3].activation.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn reconnect_snapshot_looks_up_the_selected_session_without_changing_route() {
        let (mut app, _) = App::boot();
        app.online = true;
        app.session = Some(42);
        app.ui.route = ui::state::Route::Settings("about".into());
        app.control(&ServerMsg::Snapshot(Default::default()));

        let seq = app.active_session_lookup.unwrap();
        assert_eq!(app.session_lookups.get(&seq), Some(&(42, true)));
        assert_eq!(app.session, Some(42));
        assert!(app.session_lookup_result(seq, &Ok(None), &[]));
        assert_eq!(app.session, Some(42));
        assert_eq!(app.ui.route, ui::state::Route::Settings("about".into()));
        assert!(app.missing_session());
    }

    #[test]
    fn shell_command_events_update_only_the_current_connection() {
        let mut app = App::boot().0;
        let slot = app.backend.slot(6, 2);
        slot.connection.store(3, Ordering::Relaxed);
        app.slots.insert(6, slot.clone());
        let epoch = app.backend.epoch.load(Ordering::Relaxed);
        for (connection, title, expected) in [
            (3, " cargo build ", "cargo build"),
            (2, "obsolete", "cargo build"),
            (3, "", ""),
            (3, "vim", "vim"),
        ] {
            let _ = app.update_inner(Message::Backend(vec![(
                epoch,
                Event::Terminal {
                    terminal: 6,
                    generation: 2,
                    connection,
                    event: TerminalEvent::Command(title.into()),
                },
            )]));
            assert_eq!(slot.foreground_command.lock().unwrap().as_str(), expected);
        }
        let _ = app.update_inner(Message::Backend(vec![(
            epoch,
            Event::Terminal {
                terminal: 6,
                generation: 2,
                connection: 3,
                event: TerminalEvent::Closed {
                    reason: "disconnected".into(),
                    code: None,
                },
            },
        )]));
        assert!(slot.foreground_command.lock().unwrap().is_empty());
    }

    #[test]
    fn new_streams_start_in_the_terminal_theme_the_app_shows() {
        let (app, _) = App::boot();
        let expected = ui::terminal_theme::native(app.shown_terminal_theme());
        let stored = app.backend.theme.lock().unwrap().clone();
        let stored = stored.expect("the theme is recorded once preferences apply");
        assert_eq!(stored.background, expected.background);
        assert_eq!(stored.foreground, expected.foreground);
        assert_eq!(stored.palette.len(), expected.palette.len());
    }

    #[test]
    fn a_closed_stream_reopens_unless_the_close_is_final() {
        assert!(reconnects(None));
        assert!(reconnects(Some(1006)));
        assert!(reconnects(Some(4404)));
        assert!(!reconnects(Some(CLOSE_UNAUTHENTICATED)));
        assert!(!reconnects(Some(CLOSE_INCOMPATIBLE)));
        assert!(!reconnects(Some(CLOSE_OUTDATED)));
    }

    #[test]
    fn reconnect_waits_double_up_to_a_cap_with_jitter() {
        let mut app = App::boot().0;
        let jittered =
            |delay: u64, base: u64| delay >= base * 80 / 100 && delay <= base * 120 / 100;
        for base in [250, 500, 1_000, 2_000, 4_000, 4_000] {
            let delay = app.next_reconnect_delay(6);
            assert!(jittered(delay, base), "{delay} near {base}");
        }
        app.reconnect_delays.remove(&6);
        assert!(jittered(app.next_reconnect_delay(6), RECONNECT_MIN_MS));
    }

    #[test]
    fn a_stream_that_closed_is_reopened_only_if_nothing_reopened_it() {
        let mut app = App::boot().0;
        let slot = app.backend.slot(6, 2);
        slot.active.store(true, Ordering::Relaxed);
        app.slots.insert(6, slot.clone());
        let epoch = app.backend.epoch.load(Ordering::Relaxed);
        let _ = app.update_inner(Message::Backend(vec![(
            epoch,
            Event::Terminal {
                terminal: 6,
                generation: 2,
                connection: slot.connection.load(Ordering::Relaxed),
                event: TerminalEvent::Closed {
                    reason: "connection closed (1006)".into(),
                    code: Some(1006),
                },
            },
        )]));
        assert!(
            app.reconnect_delays.contains_key(&6),
            "a reopen was scheduled"
        );
        let connection = slot.connection.load(Ordering::Relaxed);
        slot.reclaim.store(false, Ordering::Relaxed);
        let _ = app.update_inner(Message::Reconnect(6, connection.wrapping_sub(1)));
        assert!(
            !slot.reclaim.load(Ordering::Relaxed),
            "a newer connection is left alone"
        );
        let _ = app.update_inner(Message::Reconnect(6, connection));
        assert!(slot.reclaim.load(Ordering::Relaxed));
        let _ = app.update_inner(Message::Backend(vec![(
            epoch,
            Event::Terminal {
                terminal: 6,
                generation: 2,
                connection,
                event: TerminalEvent::Online,
            },
        )]));
        assert!(
            !app.reconnect_delays.contains_key(&6),
            "going live resets the wait"
        );
    }

    #[test]
    fn the_size_prompt_takes_the_size_back_or_stays_dismissed_until_shown_again() {
        let mut app = App::boot().0;
        let slot = app.backend.slot(6, 2);
        app.slots.insert(6, slot.clone());
        slot.reclaim.store(false, Ordering::Relaxed);
        let _ = app.update_inner(Message::TakeTerminalSize(6, true));
        assert!(slot.reclaim.load(Ordering::Relaxed));
        let _ = app.update_inner(Message::TakeTerminalSize(6, false));
        assert!(slot.size_prompt_dismissed.load(Ordering::Relaxed));
        slot.activate();
        assert!(!slot.size_prompt_dismissed.load(Ordering::Relaxed));
    }

    #[test]
    fn late_close_events_do_not_invalidate_a_newer_terminal_connection() {
        let (mut app, _) = App::boot();
        let slot = app.backend.slot(6, 2);
        slot.connection.store(3, Ordering::Relaxed);
        slot.connecting.store(true, Ordering::Relaxed);
        app.slots.insert(6, slot.clone());
        let epoch = app.backend.epoch.load(Ordering::Relaxed);
        for (generation, connection) in [(2, 2), (1, 3)] {
            let _ = app.update_inner(Message::Backend(vec![(
                epoch,
                Event::Terminal {
                    terminal: 6,
                    generation,
                    connection,
                    event: TerminalEvent::Closed {
                        reason: "obsolete".into(),
                        code: None,
                    },
                },
            )]));
            assert!(slot.connecting.load(Ordering::Relaxed));
            assert_eq!(slot.connection.load(Ordering::Relaxed), 3);
            assert!(!app.states.contains_key(&6));
        }
        let _ = app.update_inner(Message::Backend(vec![(
            epoch,
            Event::Terminal {
                terminal: 6,
                generation: 2,
                connection: 3,
                event: TerminalEvent::Closed {
                    reason: "current".into(),
                    code: None,
                },
            },
        )]));
        assert!(!slot.connecting.load(Ordering::Relaxed));
        assert_eq!(app.states[&6], "current");
    }
}
