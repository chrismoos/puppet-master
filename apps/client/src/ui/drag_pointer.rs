//! The pointer position during an operating system file drag, which winit
//! does not report. X11 and macOS can be asked directly, other platforms
//! report nothing and a drop then counts anywhere in the window.

use iced::{Point, Rectangle};
use std::cell::Cell;

thread_local! {
    static DROP_AREA: Cell<Option<Rectangle>> = const { Cell::new(None) };
}

/// Where the pointer is, in logical pixels or in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Position {
    Logical(Point),
    Physical(Point),
}

impl Position {
    pub fn logical(self, scale: f32) -> Point {
        match self {
            Self::Logical(point) => point,
            Self::Physical(point) => Point::new(point.x / scale, point.y / scale),
        }
    }
}

/// Records where the session's drop area was last drawn.
pub fn set_area(bounds: Rectangle) {
    DROP_AREA.with(|area| area.set(Some(bounds)));
}

/// Whether a drop at `pointer` lands on the session, given where its area
/// was drawn. An unknown pointer counts as inside.
pub fn inside(pointer: Option<Point>, area: Option<Rectangle>) -> bool {
    match (pointer, area) {
        (None, _) => true,
        (Some(point), Some(area)) => area.contains(point),
        (Some(_), None) => false,
    }
}

pub fn area() -> Option<Rectangle> {
    DROP_AREA.with(Cell::get)
}

#[cfg(target_os = "macos")]
pub fn query(window: &dyn iced::window::Window) -> Option<Position> {
    use objc2_app_kit::{NSEvent, NSView};
    use raw_window_handle::RawWindowHandle;
    let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
    let ns_window = view.window()?;
    let in_window = ns_window.convertPointFromScreen(NSEvent::mouseLocation());
    let in_view = view.convertPoint_fromView(in_window, None);
    let y = if view.isFlipped() {
        in_view.y
    } else {
        view.bounds().size.height - in_view.y
    };
    Some(Position::Logical(Point::new(in_view.x as f32, y as f32)))
}

#[cfg(target_os = "linux")]
pub fn query(window: &dyn iced::window::Window) -> Option<Position> {
    use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
    thread_local! {
        static XLIB: Option<x11_dl::xlib::Xlib> = x11_dl::xlib::Xlib::open().ok();
    }
    let RawWindowHandle::Xlib(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let RawDisplayHandle::Xlib(display) = window.display_handle().ok()?.as_raw() else {
        return None;
    };
    let display = display.display?.as_ptr().cast();
    XLIB.with(|xlib| {
        let xlib = xlib.as_ref()?;
        let (mut root, mut child) = (0, 0);
        let (mut root_x, mut root_y, mut x, mut y) = (0, 0, 0, 0);
        let mut mask = 0;
        let found = unsafe {
            (xlib.XQueryPointer)(
                display,
                handle.window,
                &mut root,
                &mut child,
                &mut root_x,
                &mut root_y,
                &mut x,
                &mut y,
                &mut mask,
            )
        };
        (found != 0).then(|| Position::Physical(Point::new(x as f32, y as f32)))
    })
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn query(_: &dyn iced::window::Window) -> Option<Position> {
    None
}

/// Records the session drop area's bounds each time it is drawn.
pub struct Area;

impl<Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer> for Area {
    fn size(&self) -> iced::Size<iced::Length> {
        iced::Size::new(iced::Fill, iced::Fill)
    }

    fn layout(
        &mut self,
        _: &mut iced::advanced::widget::Tree,
        _: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) -> iced::advanced::layout::Node {
        iced::advanced::layout::Node::new(limits.resolve(iced::Fill, iced::Fill, iced::Size::ZERO))
    }

    fn draw(
        &self,
        _: &iced::advanced::widget::Tree,
        _: &mut iced::Renderer,
        _: &iced::Theme,
        _: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout<'_>,
        _: iced::advanced::mouse::Cursor,
        _: &Rectangle,
    ) {
        set_area(layout.bounds());
    }
}

impl<'a, Message: 'a> From<Area> for iced::Element<'a, Message> {
    fn from(area: Area) -> Self {
        iced::Element::new(area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_counts_only_over_the_session_area() {
        let area = Rectangle::new(Point::new(300.0, 50.0), iced::Size::new(600.0, 700.0));
        assert!(inside(Some(Point::new(500.0, 400.0)), Some(area)));
        assert!(!inside(Some(Point::new(100.0, 400.0)), Some(area)));
        assert!(!inside(Some(Point::new(500.0, 400.0)), None));
        assert!(inside(None, None));
    }

    #[test]
    fn physical_positions_scale_to_logical_pixels() {
        let position = Position::Physical(Point::new(400.0, 200.0));
        assert_eq!(position.logical(2.0), Point::new(200.0, 100.0));
        let position = Position::Logical(Point::new(400.0, 200.0));
        assert_eq!(position.logical(2.0), Point::new(400.0, 200.0));
    }
}
