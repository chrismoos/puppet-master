//! On macOS a page pane's web view sits under the app's drawing instead of on
//! top of it. The app's Metal layer is raised above the web views, the app
//! clears the page's area to transparent so the page shows through, and a local
//! AppKit event monitor routes pointer events over anything the app draws above
//! a page directly to the window view before the web view sees them.

#[cfg(target_os = "macos")]
use block2::RcBlock;
#[cfg(target_os = "macos")]
use iced::widget::shader;
use iced::Rectangle;
#[cfg(target_os = "macos")]
use iced::{mouse, wgpu};
#[cfg(target_os = "macos")]
use objc2::rc::Retained;
#[cfg(target_os = "macos")]
use objc2::runtime::{AnyClass, AnyObject, Bool};
#[cfg(target_os = "macos")]
use objc2::{class, msg_send};
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSEvent, NSEventMask, NSEventType, NSView};
#[cfg(target_os = "macos")]
use objc2_foundation::{NSPoint, NSRect};
#[cfg(target_os = "macos")]
use std::cell::{Cell, RefCell};
#[cfg(target_os = "macos")]
use std::ptr::NonNull;
use std::sync::Mutex;

/// Above the layers AppKit gives the web view subviews, which keep the
/// default of zero.
#[cfg(target_os = "macos")]
const APP_LAYER_Z: f64 = 1000.0;

const CAPTURE_LEFT: u8 = 1 << 0;
const CAPTURE_RIGHT: u8 = 1 << 1;
const CAPTURE_OTHER: u8 = 1 << 2;

#[cfg(target_os = "macos")]
thread_local! {
    static WINDOW_VIEW: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };
    static BACKDROP: Cell<Option<iced::Color>> = const { Cell::new(None) };
    static EVENT_MONITOR_INSTALLED: Cell<bool> = const { Cell::new(false) };
    static CAPTURED_BUTTONS: Cell<u8> = const { Cell::new(0) };
}

/// Paints the window behind the app and its pages in `color`. A page can
/// take its new size a frame after the app draws a resized pane, and the
/// strip between them shows this rather than the system's window gray.
#[cfg(target_os = "macos")]
pub fn set_backdrop(color: iced::Color) {
    if BACKDROP.get() == Some(color) {
        return;
    }
    WINDOW_VIEW.with_borrow(|view| {
        let Some(window) = view.as_ref().and_then(|view| view.window()) else {
            return;
        };
        BACKDROP.set(Some(color));
        unsafe {
            let ns_color: *mut AnyObject = msg_send![
                class!(NSColor),
                colorWithSRGBRed: f64::from(color.r),
                green: f64::from(color.g),
                blue: f64::from(color.b),
                alpha: 1.0f64
            ];
            let () = msg_send![&*window, setBackgroundColor: ns_color];
        }
    });
}

/// Raises the Metal layer the app draws into above the web views that share
/// the window view's layer and installs the pointer router once.
#[cfg(target_os = "macos")]
pub fn raise_app_layer(window_view: &Retained<NSView>) {
    WINDOW_VIEW.with_borrow_mut(|view| *view = Some(window_view.clone()));
    BACKDROP.set(None);
    install_event_monitor();
    let Some(metal) = AnyClass::get(c"CAMetalLayer") else {
        return;
    };
    let Some(root) = window_view.layer() else {
        return;
    };
    unsafe {
        let sublayers: *mut AnyObject = msg_send![&*root, sublayers];
        if sublayers.is_null() {
            return;
        }
        let count: usize = msg_send![sublayers, count];
        for index in 0..count {
            let layer: *mut AnyObject = msg_send![sublayers, objectAtIndex: index];
            let is_metal: Bool = msg_send![layer, isKindOfClass: metal];
            if is_metal.as_bool() {
                let () = msg_send![layer, setZPosition: APP_LAYER_Z];
            }
        }
    }
}

/// Where clicks go to the app rather than to a page under it, in window
/// coordinates with the origin at the top left.
struct Routing {
    everywhere: bool,
    covers: Vec<Rectangle>,
}

static ROUTING: Mutex<Routing> = Mutex::new(Routing {
    everywhere: false,
    covers: Vec::new(),
});

/// Sends clicks to the app everywhere while `everywhere`, such as while a
/// menu or dialog is open, and otherwise over `covers`.
pub fn route_clicks(everywhere: bool, covers: impl Iterator<Item = Rectangle>) {
    if let Ok(mut routing) = ROUTING.lock() {
        routing.everywhere = everywhere;
        routing.covers.clear();
        routing.covers.extend(covers);
    }
}

fn routed_to_app(x: f32, y: f32) -> bool {
    ROUTING.lock().is_ok_and(|routing| {
        routing.everywhere
            || routing
                .covers
                .iter()
                .any(|cover| cover.contains(iced::Point::new(x, y)))
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PointerEvent {
    LeftDown,
    LeftUp,
    LeftDragged,
    RightDown,
    RightUp,
    RightDragged,
    OtherDown,
    OtherUp,
    OtherDragged,
    Moved,
    Scroll,
}

impl PointerEvent {
    fn is_down(self) -> bool {
        matches!(self, Self::LeftDown | Self::RightDown | Self::OtherDown)
    }
}

/// Decides whether a pointer event in the app window should be consumed before
/// AppKit dispatches it to any embedded web view and forwarded directly to the
/// app's window view instead.
fn should_intercept(
    kind: PointerEvent,
    over_page: bool,
    routed: bool,
    no_buttons_pressed: bool,
    captured: &mut u8,
) -> bool {
    match kind {
        PointerEvent::LeftDown => {
            if over_page && routed {
                *captured |= CAPTURE_LEFT;
                true
            } else {
                *captured &= !CAPTURE_LEFT;
                false
            }
        }
        PointerEvent::LeftDragged => *captured & CAPTURE_LEFT != 0,
        PointerEvent::LeftUp => {
            if *captured & CAPTURE_LEFT != 0 {
                *captured &= !CAPTURE_LEFT;
                true
            } else {
                false
            }
        }
        PointerEvent::RightDown => {
            if over_page && routed {
                *captured |= CAPTURE_RIGHT;
                true
            } else {
                *captured &= !CAPTURE_RIGHT;
                false
            }
        }
        PointerEvent::RightDragged => *captured & CAPTURE_RIGHT != 0,
        PointerEvent::RightUp => {
            if *captured & CAPTURE_RIGHT != 0 {
                *captured &= !CAPTURE_RIGHT;
                true
            } else {
                false
            }
        }
        PointerEvent::OtherDown => {
            if over_page && routed {
                *captured |= CAPTURE_OTHER;
                true
            } else {
                *captured &= !CAPTURE_OTHER;
                false
            }
        }
        PointerEvent::OtherDragged => *captured & CAPTURE_OTHER != 0,
        PointerEvent::OtherUp => {
            if *captured & CAPTURE_OTHER != 0 {
                *captured &= !CAPTURE_OTHER;
                true
            } else {
                false
            }
        }
        PointerEvent::Moved => {
            if no_buttons_pressed {
                *captured = 0;
            }
            over_page && routed
        }
        PointerEvent::Scroll => over_page && routed,
    }
}

#[cfg(target_os = "macos")]
fn pointer_event(kind: NSEventType) -> Option<PointerEvent> {
    match kind {
        NSEventType::LeftMouseDown => Some(PointerEvent::LeftDown),
        NSEventType::LeftMouseUp => Some(PointerEvent::LeftUp),
        NSEventType::LeftMouseDragged => Some(PointerEvent::LeftDragged),
        NSEventType::RightMouseDown => Some(PointerEvent::RightDown),
        NSEventType::RightMouseUp => Some(PointerEvent::RightUp),
        NSEventType::RightMouseDragged => Some(PointerEvent::RightDragged),
        NSEventType::OtherMouseDown => Some(PointerEvent::OtherDown),
        NSEventType::OtherMouseUp => Some(PointerEvent::OtherUp),
        NSEventType::OtherMouseDragged => Some(PointerEvent::OtherDragged),
        NSEventType::MouseMoved => Some(PointerEvent::Moved),
        NSEventType::ScrollWheel => Some(PointerEvent::Scroll),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
fn point_in_rect(point: NSPoint, rect: NSRect) -> bool {
    point.x >= rect.origin.x
        && point.y >= rect.origin.y
        && point.x <= rect.origin.x + rect.size.width
        && point.y <= rect.origin.y + rect.size.height
}

#[cfg(target_os = "macos")]
fn over_subview(window_view: &NSView, local: NSPoint) -> bool {
    let subviews = window_view.subviews();
    let count = subviews.count();
    for index in 0..count {
        let subview = subviews.objectAtIndex(index);
        if !subview.isHidden() && point_in_rect(local, subview.frame()) {
            return true;
        }
    }
    false
}

/// Intercepts pointer events before `NSWindow::sendEvent:` reaches `WKWebView`,
/// since WebKit handles clicks through internal compositing views that bypass
/// `-[WryWebView hitTest:]`.
#[cfg(target_os = "macos")]
fn install_event_monitor() {
    if EVENT_MONITOR_INSTALLED.replace(true) {
        return;
    }
    let mask = NSEventMask::LeftMouseDown
        | NSEventMask::LeftMouseUp
        | NSEventMask::LeftMouseDragged
        | NSEventMask::RightMouseDown
        | NSEventMask::RightMouseUp
        | NSEventMask::RightMouseDragged
        | NSEventMask::OtherMouseDown
        | NSEventMask::OtherMouseUp
        | NSEventMask::OtherMouseDragged
        | NSEventMask::MouseMoved
        | NSEventMask::ScrollWheel;
    let block = RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent { handle_event(event) });
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block) };
    // The monitor lives for the process lifetime so it is not torn down from a
    // thread-local destructor after NSApplication shuts down.
    if let Some(monitor) = monitor {
        std::mem::forget(monitor);
    }
}

#[cfg(target_os = "macos")]
fn handle_event(event: NonNull<NSEvent>) -> *mut NSEvent {
    let ns_event = unsafe { event.as_ref() };
    let Some(kind) = pointer_event(ns_event.r#type()) else {
        return event.as_ptr();
    };
    let Some(window_view) = WINDOW_VIEW.with_borrow(|view| view.clone()) else {
        return event.as_ptr();
    };
    let Some(window) = window_view.window() else {
        return event.as_ptr();
    };
    if ns_event.windowNumber() != window.windowNumber() {
        return event.as_ptr();
    }
    let local = window_view.convertPoint_fromView(ns_event.locationInWindow(), None);
    let bounds = window_view.bounds();
    let over_page = point_in_rect(local, bounds) && over_subview(&window_view, local);
    let y = if window_view.isFlipped() {
        local.y
    } else {
        bounds.size.height - local.y
    };
    let routed = over_page && routed_to_app(local.x as f32, y as f32);
    let mut captured = CAPTURED_BUTTONS.get();
    let intercept = should_intercept(
        kind,
        over_page,
        routed,
        NSEvent::pressedMouseButtons() == 0,
        &mut captured,
    );
    CAPTURED_BUTTONS.set(captured);
    if !intercept {
        return event.as_ptr();
    }
    if kind.is_down() {
        if !window.isKeyWindow() {
            window.makeKeyAndOrderFront(None);
        }
        window.makeFirstResponder(Some(&window_view));
    }
    match kind {
        PointerEvent::LeftDown => window_view.mouseDown(ns_event),
        PointerEvent::LeftUp => window_view.mouseUp(ns_event),
        PointerEvent::LeftDragged => window_view.mouseDragged(ns_event),
        PointerEvent::RightDown => window_view.rightMouseDown(ns_event),
        PointerEvent::RightUp => window_view.rightMouseUp(ns_event),
        PointerEvent::RightDragged => window_view.rightMouseDragged(ns_event),
        PointerEvent::OtherDown => window_view.otherMouseDown(ns_event),
        PointerEvent::OtherUp => window_view.otherMouseUp(ns_event),
        PointerEvent::OtherDragged => window_view.otherMouseDragged(ns_event),
        PointerEvent::Moved => window_view.mouseMoved(ns_event),
        PointerEvent::Scroll => window_view.scrollWheel(ns_event),
    }
    std::ptr::null_mut()
}

/// Clears its bounds to transparent while `open`, so the page under the
/// app's layer shows there. Whatever the app draws in later layers, such as
/// menus and alerts, still lands on top.
#[cfg(target_os = "macos")]
pub fn see_through<'a, Message: 'a>(open: bool) -> iced::Element<'a, Message> {
    shader(Hole { open })
        .width(iced::Fill)
        .height(iced::Fill)
        .into()
}

#[cfg(target_os = "macos")]
struct Hole {
    open: bool,
}

#[cfg(target_os = "macos")]
impl<Message> shader::Program<Message> for Hole {
    type State = ();
    type Primitive = Clear;

    fn draw(&self, _: &(), _: mouse::Cursor, _: Rectangle) -> Clear {
        Clear { open: self.open }
    }
}

#[cfg(target_os = "macos")]
#[derive(Debug)]
pub struct Clear {
    open: bool,
}

#[cfg(target_os = "macos")]
impl shader::Primitive for Clear {
    type Pipeline = ClearPipeline;

    fn prepare(
        &self,
        _: &mut ClearPipeline,
        _: &wgpu::Device,
        _: &wgpu::Queue,
        _: &Rectangle,
        _: &shader::Viewport,
    ) {
    }

    fn draw(&self, pipeline: &ClearPipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        if self.open {
            pass.set_pipeline(&pipeline.0);
            pass.draw(0..3, 0..1);
        }
        true
    }
}

#[cfg(target_os = "macos")]
pub struct ClearPipeline(wgpu::RenderPipeline);

#[cfg(target_os = "macos")]
const CLEAR_SHADER: &str = "
@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 0.0);
}
";

#[cfg(target_os = "macos")]
impl shader::Pipeline for ClearPipeline {
    fn new(device: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("page_see_through"),
            source: wgpu::ShaderSource::Wgsl(CLEAR_SHADER.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("page_see_through"),
            bind_group_layouts: &[],
            push_constant_ranges: &[],
        });
        Self(
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("page_see_through"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_click_over_page_captures_press_and_matching_release_after_menu_closes() {
        let mut captured = 0;
        assert!(PointerEvent::LeftDown.is_down());
        assert!(!PointerEvent::LeftUp.is_down());

        assert!(should_intercept(
            PointerEvent::LeftDown,
            true,
            true,
            false,
            &mut captured,
        ));
        assert_eq!(captured, CAPTURE_LEFT);

        // The press closes the menu so routing is off by the time the release arrives.
        assert!(should_intercept(
            PointerEvent::LeftDragged,
            false,
            false,
            false,
            &mut captured,
        ));
        assert!(should_intercept(
            PointerEvent::LeftUp,
            true,
            false,
            true,
            &mut captured,
        ));
        assert_eq!(captured, 0);

        // The next click over the page goes straight to the web view.
        assert!(!should_intercept(
            PointerEvent::LeftDown,
            true,
            false,
            false,
            &mut captured,
        ));
    }

    #[test]
    fn clicks_outside_pages_pass_through_even_while_menus_are_open() {
        let mut captured = 0;
        assert!(!should_intercept(
            PointerEvent::LeftDown,
            false,
            true,
            false,
            &mut captured,
        ));
        assert!(!should_intercept(
            PointerEvent::LeftUp,
            false,
            false,
            true,
            &mut captured,
        ));
        assert!(!should_intercept(
            PointerEvent::RightDown,
            false,
            true,
            false,
            &mut captured,
        ));
        assert_eq!(captured, 0);
    }

    #[test]
    fn right_click_and_scroll_over_routed_page_are_intercepted_and_stale_capture_recovers() {
        let mut captured = 0;
        assert!(should_intercept(
            PointerEvent::RightDown,
            true,
            true,
            false,
            &mut captured,
        ));
        assert!(should_intercept(
            PointerEvent::RightDragged,
            true,
            false,
            false,
            &mut captured,
        ));
        assert!(should_intercept(
            PointerEvent::RightUp,
            true,
            false,
            true,
            &mut captured,
        ));
        assert_eq!(captured, 0);

        assert!(should_intercept(
            PointerEvent::OtherDown,
            true,
            true,
            false,
            &mut captured,
        ));
        assert!(should_intercept(
            PointerEvent::OtherDragged,
            false,
            false,
            false,
            &mut captured,
        ));
        assert!(should_intercept(
            PointerEvent::OtherUp,
            false,
            false,
            true,
            &mut captured,
        ));
        assert_eq!(captured, 0);

        assert!(should_intercept(
            PointerEvent::Scroll,
            true,
            true,
            true,
            &mut captured,
        ));
        assert!(!should_intercept(
            PointerEvent::Scroll,
            true,
            false,
            true,
            &mut captured,
        ));

        // If a release is lost to another window, mouse movement with no buttons clears capture.
        assert!(should_intercept(
            PointerEvent::OtherDown,
            true,
            true,
            false,
            &mut captured,
        ));
        assert_eq!(captured, CAPTURE_OTHER);
        assert!(!should_intercept(
            PointerEvent::Moved,
            false,
            false,
            true,
            &mut captured,
        ));
        assert_eq!(captured, 0);
    }

    #[test]
    fn route_clicks_matches_everywhere_or_cover_bounds() {
        let cover = Rectangle::new(iced::Point::new(100.0, 20.0), iced::Size::new(200.0, 80.0));
        route_clicks(false, std::iter::once(cover));
        assert!(routed_to_app(150.0, 50.0));
        assert!(!routed_to_app(10.0, 10.0));

        route_clicks(true, std::iter::empty());
        assert!(routed_to_app(10.0, 10.0));

        route_clicks(false, std::iter::empty());
        assert!(!routed_to_app(150.0, 50.0));
    }
}
