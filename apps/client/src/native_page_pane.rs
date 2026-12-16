use crate::Message;
use iced::advanced::{layout, mouse, widget::Tree, Clipboard, Layout, Shell, Widget};
use iced::widget::image;
use iced::{window, Element, Event, Fill, Length, Rectangle, Renderer, Size, Task, Theme};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};
use url::Url;

const FALLBACK_GAP: f32 = 10.0;
/// How long a page waits for its snapshot before hiding without one.
#[cfg(target_os = "linux")]
const SNAPSHOT_WAIT: Duration = Duration::from_millis(250);
/// How long a new snapshot is drawn under the live page before the page
/// moves away. The renderer uploads a new image in the background, so moving
/// at once would show an empty pane for a frame or two.
#[cfg(target_os = "linux")]
const SNAPSHOT_UPLOAD: Duration = Duration::from_millis(60);
/// How long a snapshot stays under a page that came back, which repaints a
/// frame or two after returning to the window.
const SNAPSHOT_LINGER: Duration = Duration::from_millis(200);
/// How long a new page stays out of the window waiting to finish loading,
/// so its blank first frame never shows.
const LOAD_WAIT: Duration = Duration::from_millis(1500);
/// Pages kept loaded out of the window after leaving the screen, so going
/// back to their session shows them at once instead of reloading.
const KEPT_PAGES: usize = 6;

#[derive(Default)]
struct Pages {
    views: HashMap<String, NativePage>,
    visible: HashSet<String>,
    failed: HashSet<String>,
    /// Where the app draws something over pages, such as the alert cards or
    /// an open menu, by what it is. On Linux a native page draws above
    /// everything the app paints, so a page these overlap has those parts
    /// cut out. On macOS clicks there go to the app instead of the page.
    covers: BTreeMap<&'static str, Rectangle>,
    /// Whether every click goes to the app, such as while a menu or dialog
    /// is open over the pages.
    #[cfg(target_os = "macos")]
    input_blocked: bool,
}

/// Sends every click to the app while `blocked`, rather than to the pages
/// under it.
#[cfg(target_os = "macos")]
pub fn block_input(blocked: bool) {
    PAGES.with_borrow_mut(|pages| {
        let changed = pages.input_blocked != blocked;
        pages.input_blocked = blocked;
        crate::page_layering::route_clicks(blocked, pages.covers.values().copied());
        if changed && blocked {
            for page in pages.views.values() {
                if page.visible {
                    let _ = page.view.focus_parent();
                }
            }
        }
    });
}

/// Puts a new page's web view under the app's drawing and lets the app take
/// clicks over what it draws above the page.
#[cfg(target_os = "macos")]
fn under_app(view: &wry::WebView) {
    use wry::WebViewExtMacOS as _;
    let webview = view.webview();
    let page: &objc2_app_kit::NSView = &webview;
    if let Some(window_view) = unsafe { page.superview() } {
        crate::page_layering::raise_app_layer(&window_view);
    }
}

/// The alert card stack, as a cover.
pub const ALERT_COVER: &str = "alerts";
/// An open menu or popover, as a cover.
pub const MENU_COVER: &str = "menu";

/// Forgets a cover once what it names is no longer shown.
pub fn clear_cover(key: &'static str) {
    PAGES.with_borrow_mut(|pages| {
        pages.covers.remove(key);
    });
}

/// Fills what it is stacked with and records those bounds as the cover
/// named `key` each frame.
pub fn cover_probe(key: &'static str) -> Element<'static, Message> {
    Element::new(CoverProbe(key))
}

struct CoverProbe(&'static str);

impl Widget<Message, Theme, Renderer> for CoverProbe {
    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(Fill, Fill, Size::ZERO))
    }

    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        if !matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
            return;
        }
        let bounds = layout.bounds();
        let key = self.0;
        let changed =
            PAGES.with_borrow_mut(|pages| pages.covers.insert(key, bounds) != Some(bounds));
        if changed {
            shell.publish(Message::PagePositioned);
        }
    }

    fn draw(
        &self,
        _: &Tree,
        _: &mut Renderer,
        _: &Theme,
        _: &iced::advanced::renderer::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
    }
}

/// Dropping a WebKit view from a thread-local destructor while the process
/// exits panics, and a panic there aborts, so the views that remain at exit
/// are left to the process teardown.
impl Drop for Pages {
    fn drop(&mut self) {
        for (_, page) in self.views.drain() {
            std::mem::forget(page);
        }
    }
}

/// On Linux a native page draws above everything the app paints, so a
/// dialog over it moves the view out of the window and the pane shows this
/// picture of it instead. Moving keeps the page rendered, where hiding it
/// would blank the view for a moment when it returns.
struct NativePage {
    view: wry::WebView,
    bounds: Rectangle,
    visible: bool,
    snapshot: Option<image::Handle>,
    snapshot_since: Option<Instant>,
    shown_at: Option<Instant>,
    hiding_since: Option<Instant>,
    created: Instant,
    loaded: bool,
    last_shown: Instant,
    /// The parts of the page cut out so what the app draws beneath shows
    /// through, relative to the page.
    #[cfg(target_os = "linux")]
    holes: Vec<Rectangle>,
}

/// The page's bounds pulled in past the pane dividers' grab reach. A native
/// view takes every press inside it, so a page reaching the divider would
/// swallow presses meant to drag it.
fn clear_of_gutters(bounds: Rectangle) -> Rectangle {
    bounds.shrink(crate::ui::pane_area::GUTTER_REACH_PX)
}

/// The parts of `page` the covers overlap, relative to the page.
#[cfg(target_os = "linux")]
fn holes_in(page: Rectangle, covers: &BTreeMap<&'static str, Rectangle>) -> Vec<Rectangle> {
    covers
        .values()
        .filter_map(|cover| cover.intersection(&page))
        .map(|overlap| {
            Rectangle::new(
                iced::Point::new(overlap.x - page.x, overlap.y - page.y),
                overlap.size(),
            )
        })
        .collect()
}

#[cfg(target_os = "linux")]
impl NativePage {
    /// Cuts `holes` out of the page so what the app draws there shows, and
    /// sends clicks there to the app. The page itself stays where it is,
    /// live, so nothing is hidden, moved or repainted.
    fn cut(&mut self, holes: Vec<Rectangle>) {
        if self.holes == holes {
            return;
        }
        self.holes = holes;
        self.apply_holes();
    }

    fn apply_holes(&mut self) {
        use gtk::prelude::*;
        use wry::WebViewExtUnix as _;
        let webview = self.view.webview();
        let Some(window) = webview.toplevel().and_then(|top| top.window()) else {
            return;
        };
        let full = gtk::cairo::RectangleInt::new(
            0,
            0,
            self.bounds.width.ceil() as i32,
            self.bounds.height.ceil() as i32,
        );
        let region = gtk::cairo::Region::create_rectangle(&full);
        for hole in &self.holes {
            let _ = region.subtract_rectangle(&gtk::cairo::RectangleInt::new(
                hole.x.floor() as i32,
                hole.y.floor() as i32,
                hole.width.ceil() as i32,
                hole.height.ceil() as i32,
            ));
        }
        if self.holes.is_empty() {
            window.shape_combine_region(None, 0, 0);
        } else {
            window.shape_combine_region(Some(&region), 0, 0);
        }
        window.input_shape_combine_region(&region, 0, 0);
    }
}

impl NativePage {
    fn ready(&mut self, url: &str, now: Instant) -> bool {
        if !self.loaded && LOADED.with_borrow_mut(|loaded| loaded.remove(url)) {
            self.loaded = true;
        }
        self.loaded || now.duration_since(self.created) >= LOAD_WAIT
    }
}

thread_local! {
    static PAGES: RefCell<Pages> = RefCell::new(Pages::default());
    static LOADED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    #[cfg(target_os = "linux")]
    static SNAPSHOTS: RefCell<HashMap<String, image::Handle>> = RefCell::new(HashMap::new());
}

#[cfg(target_os = "linux")]
fn store_snapshot(url: String, width: u32, height: u32, rgba: Vec<u8>) {
    SNAPSHOTS.with_borrow_mut(|snapshots| {
        snapshots.insert(url, image::Handle::from_rgba(width, height, rgba));
    });
}

#[cfg(target_os = "linux")]
fn request_snapshot(url: &str, view: &wry::WebView) {
    use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt as _};
    use wry::WebViewExtUnix as _;
    let url = url.to_owned();
    view.webview().snapshot(
        SnapshotRegion::Visible,
        SnapshotOptions::NONE,
        None::<&webkit2gtk::gio::Cancellable>,
        move |result| {
            let Ok(surface) = result.and_then(|surface| {
                cairo::ImageSurface::try_from(surface).map_err(|_| {
                    webkit2gtk::glib::Error::new(webkit2gtk::gio::IOErrorEnum::Failed, "")
                })
            }) else {
                return;
            };
            surface.flush();
            let (width, height, stride) = (surface.width(), surface.height(), surface.stride());
            let mut rgba = None;
            let _ = surface.with_data(|data| {
                rgba = Some(bgra_rows_to_rgba(
                    data,
                    width as usize,
                    height as usize,
                    stride as usize,
                ));
            });
            if let Some(rgba) = rgba {
                store_snapshot(url, width as u32, height as u32, rgba);
            }
        },
    );
}

/// Converts premultiplied little-endian ARGB32 rows, as cairo stores them, to
/// straight RGBA.
#[cfg(any(target_os = "linux", test))]
fn bgra_rows_to_rgba(data: &[u8], width: usize, height: usize, stride: usize) -> Vec<u8> {
    const OPAQUE: u8 = u8::MAX;
    let mut rgba = Vec::with_capacity(width * height * 4);
    for row in data.chunks(stride).take(height) {
        for pixel in row[..width * 4].chunks_exact(4) {
            let [b, g, r, a] = [pixel[0], pixel[1], pixel[2], pixel[3]];
            let straight = |channel: u8| match a {
                0 => 0,
                OPAQUE => channel,
                _ => ((u16::from(channel) * u16::from(OPAQUE) + u16::from(a) / 2) / u16::from(a))
                    .min(255) as u8,
            };
            rgba.extend_from_slice(&[straight(r), straight(g), straight(b), a]);
        }
    }
    rgba
}

/// WebKitGTK views need GTK running on this thread. It is started with the
/// first page and stays off when the display is not X11, such as Wayland.
#[cfg(target_os = "linux")]
fn gtk_ready() -> bool {
    thread_local! {
        static READY: bool = gtk::init().is_ok();
    }
    READY.with(|ready| *ready)
}

/// Runs pending GTK work so Linux pages paint and take input.
#[cfg(target_os = "linux")]
pub fn pump() {
    if PAGES.with_borrow(|pages| pages.views.is_empty()) || !gtk_ready() {
        return;
    }
    while gtk::events_pending() {
        gtk::main_iteration_do(false);
    }
}

/// Whether any page is open, which keeps the Linux GTK pump scheduled.
#[cfg(target_os = "linux")]
pub fn open() -> bool {
    PAGES.with_borrow(|pages| !pages.views.is_empty())
}

pub fn sync_views(views: impl Iterator<Item = (String, bool)>) {
    let retained: HashMap<_, _> = views.collect();
    PAGES.with_borrow_mut(|pages| {
        let now = Instant::now();
        let covers = pages.covers.clone();
        #[cfg(target_os = "macos")]
        crate::page_layering::route_clicks(pages.input_blocked, covers.values().copied());
        pages.views.retain(|url, page| {
            #[cfg(target_os = "linux")]
            if page.visible {
                page.cut(holes_in(page.bounds, &covers));
            }
            let hide = retained.get(url).is_some_and(|visible| !visible);
            if !hide {
                let cancelled = page.hiding_since.take().is_some();
                let lingered = page
                    .shown_at
                    .is_none_or(|at| now.duration_since(at) >= SNAPSHOT_LINGER);
                if page.visible && (cancelled || lingered) {
                    page.snapshot = None;
                    page.snapshot_since = None;
                    page.shown_at = None;
                }
            } else if page.visible {
                move_out(url, page, now);
            }
            if retained.contains_key(url) {
                page.last_shown = now;
            } else if page.visible {
                let _ = page.view.set_bounds(offscreen(page.bounds));
                page.visible = false;
                page.hiding_since = None;
            }
            true
        });
        let mut kept: Vec<(Instant, String)> = pages
            .views
            .iter()
            .filter(|(url, _)| !retained.contains_key(*url))
            .map(|(url, page)| (page.last_shown, url.clone()))
            .collect();
        for url in evicted(&mut kept) {
            pages.views.remove(&url);
        }
        pages.failed.retain(|url| retained.contains_key(url));
        pages.visible = retained
            .into_iter()
            .filter_map(|(url, visible)| visible.then_some(url))
            .collect();
    });
}

/// Moves a page out of the window once its snapshot is drawn in its place,
/// since a dialog over a native page would otherwise be hidden under it.
#[cfg(target_os = "linux")]
fn move_out(url: &str, page: &mut NativePage, now: Instant) {
    let since = *page.hiding_since.get_or_insert_with(|| {
        request_snapshot(url, &page.view);
        now
    });
    if let Some(snapshot) = SNAPSHOTS.with_borrow_mut(|snapshots| snapshots.remove(url)) {
        page.snapshot = Some(snapshot);
        page.snapshot_since = Some(now);
    }
    let uploaded = page
        .snapshot_since
        .is_some_and(|at| now.duration_since(at) >= SNAPSHOT_UPLOAD);
    if uploaded || now.duration_since(since) >= SNAPSHOT_WAIT + SNAPSHOT_UPLOAD {
        let _ = page.view.set_bounds(offscreen(page.bounds));
        page.visible = false;
        page.hiding_since = None;
    }
}

/// Moves a page out of the window. The app draws over pages on macOS, so a
/// page only leaves when its pane does.
#[cfg(target_os = "macos")]
fn move_out(_: &str, page: &mut NativePage, _: Instant) {
    let _ = page.view.set_bounds(offscreen(page.bounds));
    page.visible = false;
}

/// The off-screen pages beyond the newest [`KEPT_PAGES`], oldest first.
fn evicted(kept: &mut Vec<(Instant, String)>) -> Vec<String> {
    kept.sort_by(|a, b| b.0.cmp(&a.0));
    kept.split_off(kept.len().min(KEPT_PAGES))
        .into_iter()
        .map(|(_, url)| url)
        .collect()
}

/// Whether a page is waiting to load before it first shows, which keeps
/// the window redrawing on macOS until it does.
#[cfg(target_os = "macos")]
pub fn loading() -> bool {
    PAGES.with_borrow(|pages| {
        pages
            .views
            .values()
            .any(|page| !page.loaded && !page.visible)
    })
}

/// The page's bounds moved out of the window, keeping its size so it does
/// not lay out again on return.
fn offscreen(bounds: Rectangle) -> wry::Rect {
    const OFFSCREEN: f32 = -100_000.0;
    wry::Rect {
        position: wry::dpi::LogicalPosition::new(OFFSCREEN, OFFSCREEN).into(),
        size: wry::dpi::LogicalSize::new(bounds.width, bounds.height).into(),
    }
}

fn onscreen(bounds: Rectangle) -> wry::Rect {
    wry::Rect {
        position: wry::dpi::LogicalPosition::new(bounds.x, bounds.y).into(),
        size: wry::dpi::LogicalSize::new(bounds.width, bounds.height).into(),
    }
}

fn navigation_allowed(root: &Url, destination: &str) -> bool {
    Url::parse(destination)
        .is_ok_and(|url| url.origin() == root.origin() && url.path().starts_with(root.path()))
}

pub fn position(window: window::Id, url: String, bounds: Rectangle) -> Task<Message> {
    window::run(window, move |handle| {
        PAGES.with_borrow_mut(|pages| {
            if !pages.visible.contains(&url) || pages.failed.contains(&url) {
                return;
            }
            #[cfg(target_os = "linux")]
            let covers = pages.covers.clone();
            let rect = onscreen(bounds);
            if let Some(page) = pages.views.get_mut(&url) {
                if !page.visible && !page.ready(&url, Instant::now()) {
                    page.bounds = bounds;
                    return;
                }
                if page.bounds != bounds {
                    let _ = page.view.set_bounds(rect);
                    page.bounds = bounds;
                }
                if !page.visible {
                    let _ = page.view.set_bounds(rect);
                    page.visible = true;
                    page.shown_at = Some(Instant::now());
                }
                #[cfg(target_os = "linux")]
                {
                    page.holes.clear();
                    page.cut(holes_in(bounds, &covers));
                }
                return;
            }
            let Ok(root) = Url::parse(&url) else {
                return;
            };
            #[cfg(target_os = "linux")]
            if !gtk_ready() {
                pages.failed.insert(url);
                return;
            }
            let loaded_url = url.clone();
            let view = wry::WebViewBuilder::new()
                .with_url(&url)
                .with_bounds(offscreen(bounds))
                .with_on_page_load_handler(move |event, _| {
                    if matches!(event, wry::PageLoadEvent::Finished) {
                        LOADED.with_borrow_mut(|loaded| loaded.insert(loaded_url.clone()));
                    }
                })
                .with_incognito(true)
                .with_navigation_handler(move |destination| navigation_allowed(&root, &destination))
                .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
                .build_as_child(&handle);
            match view {
                Ok(view) => {
                    #[cfg(target_os = "macos")]
                    under_app(&view);
                    pages.views.insert(
                        url,
                        NativePage {
                            view,
                            bounds,
                            visible: false,
                            snapshot: None,
                            snapshot_since: None,
                            shown_at: None,
                            hiding_since: None,
                            created: Instant::now(),
                            loaded: false,
                            last_shown: Instant::now(),
                            #[cfg(target_os = "linux")]
                            holes: Vec::new(),
                        },
                    );
                }
                Err(_) => {
                    pages.failed.insert(url);
                }
            }
        });
    })
    .map(|()| Message::PagePositioned)
}

struct Page {
    url: String,
    visible: bool,
}

impl Widget<Message, Theme, Renderer> for Page {
    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(Fill, Fill, Size::ZERO))
    }

    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if !self.visible || !matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
            return;
        }
        if let Some(bounds) = viewport
            .intersection(&layout.bounds())
            .map(clear_of_gutters)
        {
            // A shown page follows its pane within the frame being drawn, so
            // the page and its see-through area move together while a divider
            // is dragged. Showing or creating a page needs the window, so that
            // still goes through the app.
            let needs_position = PAGES.with_borrow_mut(|pages| {
                if pages.failed.contains(&self.url) {
                    return false;
                }
                match pages.views.get_mut(&self.url) {
                    Some(page) if page.visible => {
                        if page.bounds == bounds {
                            return false;
                        }
                        let _ = page.view.set_bounds(onscreen(bounds));
                        page.bounds = bounds;
                        cfg!(target_os = "linux")
                    }
                    _ => true,
                }
            });
            if needs_position {
                shell.publish(Message::PositionPage(self.url.clone(), bounds));
            }
        }
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &iced::advanced::renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::image::Renderer as _;
        let snapshot = PAGES.with_borrow(|pages| {
            pages
                .views
                .get(&self.url)
                .and_then(|page| page.snapshot.clone())
        });
        let bounds = clear_of_gutters(layout.bounds());
        if let (Some(handle), Some(clip)) = (snapshot, viewport.intersection(&bounds)) {
            renderer.draw_image(
                iced::advanced::image::Image {
                    handle,
                    filter_method: iced::advanced::image::FilterMethod::Linear,
                    rotation: iced::Radians(0.0),
                    border_radius: Default::default(),
                    opacity: 1.0,
                    snap: false,
                },
                bounds,
                clip,
            );
        }
    }
}

pub fn view(url: String, visible: bool) -> Element<'static, Message> {
    if PAGES.with_borrow(|pages| pages.failed.contains(&url)) {
        return iced::widget::container(
            iced::widget::column![
                iced::widget::text("Page unavailable in this pane"),
                iced::widget::button("Open page")
                    .on_press(Message::Ui(crate::ui::state::Action::Open(url))),
            ]
            .spacing(FALLBACK_GAP)
            .align_x(iced::Center),
        )
        .center(Fill)
        .into();
    }
    #[cfg(target_os = "macos")]
    {
        let open = visible
            && PAGES.with_borrow(|pages| pages.views.get(&url).is_some_and(|page| page.visible));
        iced::widget::stack![
            Element::new(Page { url, visible }),
            iced::widget::container(crate::page_layering::see_through(open))
                .padding(crate::ui::pane_area::GUTTER_REACH_PX),
        ]
        .into()
    }
    #[cfg(not(target_os = "macos"))]
    Element::new(Page { url, visible })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_most_recently_shown_off_screen_pages_are_kept() {
        let start = Instant::now();
        let mut kept: Vec<(Instant, String)> = (0..KEPT_PAGES + 2)
            .map(|age| {
                (
                    start + Duration::from_secs(age as u64),
                    format!("page-{age}"),
                )
            })
            .collect();
        let evicted = evicted(&mut kept);
        assert_eq!(evicted, vec!["page-1".to_owned(), "page-0".to_owned()]);
        assert_eq!(kept.len(), KEPT_PAGES);
    }

    #[test]
    fn a_page_leaves_the_divider_grab_reach_to_the_app() {
        let pane = Rectangle::new(iced::Point::new(600.0, 100.0), Size::new(240.0, 600.0));
        let page = clear_of_gutters(pane);
        let reach = crate::ui::pane_area::GUTTER_REACH_PX;
        assert_eq!(page.x, pane.x + reach);
        assert_eq!(page.width, pane.width - reach * 2.0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn holes_are_the_cover_overlaps_relative_to_the_page() {
        let page = Rectangle::new(iced::Point::new(600.0, 100.0), Size::new(240.0, 600.0));
        let mut covers = BTreeMap::new();
        assert!(holes_in(page, &covers).is_empty());
        covers.insert(
            ALERT_COVER,
            Rectangle::new(iced::Point::new(790.0, 56.0), Size::new(480.0, 90.0)),
        );
        covers.insert(
            MENU_COVER,
            Rectangle::new(iced::Point::new(500.0, 300.0), Size::new(200.0, 100.0)),
        );
        covers.insert(
            "apart",
            Rectangle::new(iced::Point::new(900.0, 56.0), Size::new(10.0, 10.0)),
        );
        assert_eq!(
            holes_in(page, &covers),
            vec![
                Rectangle::new(iced::Point::new(190.0, 0.0), Size::new(50.0, 46.0)),
                Rectangle::new(iced::Point::new(0.0, 200.0), Size::new(100.0, 100.0)),
            ]
        );
    }

    #[test]
    fn cairo_pixels_become_straight_rgba() {
        let stride = 12;
        let mut data = vec![0u8; stride * 2];
        data[..8].copy_from_slice(&[10, 20, 30, 255, 0, 64, 128, 128]);
        data[stride..stride + 4].copy_from_slice(&[0, 0, 0, 0]);
        let rgba = bgra_rows_to_rgba(&data, 2, 2, stride);
        assert_eq!(rgba.len(), 16);
        assert_eq!(&rgba[..4], &[30, 20, 10, 255]);
        assert_eq!(&rgba[4..8], &[255, 128, 0, 128]);
        assert_eq!(&rgba[8..12], &[0, 0, 0, 0]);
    }

    #[test]
    fn native_navigation_stays_on_the_same_controller_and_pane() {
        let root = Url::parse("http://127.0.0.1:1000/pane-pages/first/?v=4").unwrap();
        assert!(navigation_allowed(
            &root,
            "http://127.0.0.1:1000/pane-pages/first/next.html"
        ));
        assert!(!navigation_allowed(
            &root,
            "http://127.0.0.1:1000/pane-pages/second/"
        ));
        assert!(!navigation_allowed(&root, "http://127.0.0.1:1000/api/user"));
        assert!(!navigation_allowed(
            &root,
            "http://127.0.0.1:1001/pane-pages/first/"
        ));
    }
}
