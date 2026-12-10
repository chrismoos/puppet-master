//! A single line of text set top to bottom, as CSS `writing-mode:
//! vertical-rl` lays Latin text: shaped and rasterized like other text, then
//! turned a quarter clockwise.

use iced::advanced::graphics::text::{cosmic_text, font_system, to_attributes};
use iced::widget::image;
use iced::{Color, Element, Font};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

type Key = (String, u32, u32, [u8; 4], Font);
type Rendered = (image::Handle, f32, f32);

/// The text as an image `height` logical pixels tall, `line` logical pixels
/// wide, at the display scale.
pub fn vertical_text<'a, Message: 'a>(
    content: &str,
    size: f32,
    line: f32,
    font: Font,
    color: Color,
) -> Element<'a, Message> {
    static CACHE: OnceLock<Mutex<HashMap<Key, Rendered>>> = OnceLock::new();
    let scale = super::snap::current_scale();
    let rgba = color.into_rgba8();
    let key = (
        content.to_owned(),
        size.to_bits(),
        scale.to_bits(),
        rgba,
        font,
    );
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap();
    let (handle, width, height) = cache
        .entry(key)
        .or_insert_with(|| render(content, size, line, font, rgba, scale))
        .clone();
    image(handle)
        .width(width / scale)
        .height(height / scale)
        .into()
}

fn render(content: &str, size: f32, line: f32, font: Font, rgba: [u8; 4], scale: f32) -> Rendered {
    let mut system = font_system().write().unwrap();
    let raw = system.raw();
    let metrics = cosmic_text::Metrics::new(size * scale, line * scale);
    let mut buffer = cosmic_text::Buffer::new(raw, metrics);
    buffer.set_size(raw, None, None);
    buffer.set_text(
        raw,
        content,
        &to_attributes(font),
        cosmic_text::Shaping::Advanced,
        None,
    );
    buffer.shape_until_scroll(raw, false);
    let width = buffer
        .layout_runs()
        .map(|run| run.line_w)
        .fold(0.0_f32, f32::max)
        .ceil()
        .max(1.0) as usize;
    let height = (line * scale).ceil().max(1.0) as usize;
    let mut coverage = vec![0u8; width * height];
    let mut cache = cosmic_text::SwashCache::new();
    buffer.draw(
        raw,
        &mut cache,
        cosmic_text::Color::rgb(255, 255, 255),
        |x, y, w, h, c| {
            for dy in 0..h as i32 {
                for dx in 0..w as i32 {
                    let (px, py) = (x + dx, y + dy);
                    if px >= 0 && py >= 0 && (px as usize) < width && (py as usize) < height {
                        let cell = &mut coverage[py as usize * width + px as usize];
                        *cell = (*cell).max(c.a());
                    }
                }
            }
        },
    );
    let (out_w, out_h) = (height, width);
    let mut pixels = vec![0u8; out_w * out_h * 4];
    for y in 0..height {
        for x in 0..width {
            let a = coverage[y * width + x];
            let (rx, ry) = (height - 1 - y, x);
            let o = (ry * out_w + rx) * 4;
            pixels[o] = rgba[0];
            pixels[o + 1] = rgba[1];
            pixels[o + 2] = rgba[2];
            pixels[o + 3] = ((u16::from(a) * u16::from(rgba[3])) / 255) as u8;
        }
    }
    (
        image::Handle::from_rgba(out_w as u32, out_h as u32, pixels),
        out_w as f32,
        out_h as f32,
    )
}
