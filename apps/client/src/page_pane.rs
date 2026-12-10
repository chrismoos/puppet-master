use crate::Message;
use iced::advanced::{layout, mouse, renderer, widget::Tree, Layout, Widget};
use iced::{Element, Fill, Length, Rectangle, Renderer, Size, Theme};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = pmClientPages)]
    fn sync(retained: js_sys::Array, visible: js_sys::Array);

    #[wasm_bindgen(js_namespace = pmClientPages)]
    fn position(url: &str, title: &str, x: f32, y: f32, width: f32, height: f32);
}

pub fn sync_views(views: impl Iterator<Item = (String, bool)>) {
    let retained = js_sys::Array::new();
    let visible = js_sys::Array::new();
    for (url, shown) in views {
        let url = JsValue::from(url);
        retained.push(&url);
        if shown {
            visible.push(&url);
        }
    }
    sync(retained, visible);
}

struct Page {
    url: String,
    title: String,
}

impl Widget<Message, Theme, Renderer> for Page {
    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(Fill, Fill, Size::ZERO))
    }

    fn draw(
        &self,
        _: &Tree,
        _: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = viewport.intersection(&layout.bounds()).unwrap_or_default();
        position(
            &self.url,
            &self.title,
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height,
        );
    }
}

pub fn view(url: String, title: String) -> Element<'static, Message> {
    Element::new(Page { url, title })
}
