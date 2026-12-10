//! On macOS a page pane's web view sits under the app's drawing instead of on
//! top of it. The app's Metal layer is raised above the web views, the app
//! clears the page's area to transparent so the page shows through, and the
//! web views pass clicks over anything the app draws above them to the app.

use iced::widget::shader;
use iced::{mouse, wgpu, Rectangle};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{class, msg_send, sel};
use objc2_app_kit::NSView;
use objc2_foundation::NSPoint;
use std::cell::{Cell, RefCell};
use std::sync::{Mutex, OnceLock};

/// Above the layers AppKit gives the web view subviews, which keep the
/// default of zero.
const APP_LAYER_Z: f64 = 1000.0;

thread_local! {
    static WINDOW_VIEW: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };
    static BACKDROP: Cell<Option<iced::Color>> = const { Cell::new(None) };
}

/// Paints the window behind the app and its pages in `color`. A page can
/// take its new size a frame after the app draws a resized pane, and the
/// strip between them shows this rather than the system's window gray.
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
/// the window view's layer.
pub fn raise_app_layer(window_view: &Retained<NSView>) {
    WINDOW_VIEW.with_borrow_mut(|view| *view = Some(window_view.clone()));
    BACKDROP.set(None);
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

static PAGE_HIT_TEST: OnceLock<usize> = OnceLock::new();

/// Makes web views of `page`'s class decline clicks the app should get, so
/// AppKit hands them to the window view beneath.
pub fn take_clicks_for_app(page: &NSView) {
    PAGE_HIT_TEST.get_or_init(|| unsafe {
        let class = page.class() as *const AnyClass as *mut AnyClass;
        let method = objc2::ffi::class_getInstanceMethod(class, sel!(hitTest:));
        let original = objc2::ffi::method_getImplementation(method).map_or(0, |imp| imp as usize);
        objc2::ffi::class_replaceMethod(
            class,
            sel!(hitTest:),
            std::mem::transmute::<
                unsafe extern "C-unwind" fn(*mut AnyObject, Sel, NSPoint) -> *mut AnyObject,
                Imp,
            >(page_hit_test),
            c"@@:{CGPoint=dd}".as_ptr(),
        );
        original
    });
}

/// `-[NSView hitTest:]`, whose point is in the superview's coordinates.
unsafe extern "C-unwind" fn page_hit_test(
    this: *mut AnyObject,
    selector: Sel,
    point: NSPoint,
) -> *mut AnyObject {
    let view = unsafe { &*(this as *const NSView) };
    if let (Some(parent), Some(content)) = (
        unsafe { view.superview() },
        view.window().and_then(|window| window.contentView()),
    ) {
        let in_window = parent.convertPoint_toView(point, None);
        let height = content.frame().size.height;
        if routed_to_app(in_window.x as f32, (height - in_window.y) as f32) {
            return std::ptr::null_mut();
        }
    }
    match PAGE_HIT_TEST.get().copied().filter(|&imp| imp != 0) {
        Some(imp) => unsafe {
            let original = std::mem::transmute::<
                usize,
                unsafe extern "C-unwind" fn(*mut AnyObject, Sel, NSPoint) -> *mut AnyObject,
            >(imp);
            original(this, selector, point)
        },
        None => std::ptr::null_mut(),
    }
}

/// Clears its bounds to transparent while `open`, so the page under the
/// app's layer shows there. Whatever the app draws in later layers, such as
/// menus and alerts, still lands on top.
pub fn see_through<'a, Message: 'a>(open: bool) -> iced::Element<'a, Message> {
    shader(Hole { open })
        .width(iced::Fill)
        .height(iced::Fill)
        .into()
}

struct Hole {
    open: bool,
}

impl<Message> shader::Program<Message> for Hole {
    type State = ();
    type Primitive = Clear;

    fn draw(&self, _: &(), _: mouse::Cursor, _: Rectangle) -> Clear {
        Clear { open: self.open }
    }
}

#[derive(Debug)]
pub struct Clear {
    open: bool,
}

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

pub struct ClearPipeline(wgpu::RenderPipeline);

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
