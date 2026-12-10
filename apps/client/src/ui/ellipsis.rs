//! Truncation as CSS `text-overflow: ellipsis` and `-webkit-line-clamp` perform it.

use iced::advanced::graphics::text::{cosmic_text, font_system, to_attributes};
use iced::Font;

const ELLIPSIS: char = '…';

/// The unwrapped width of `text` at `size`.
pub fn width(text: &str, size: f32, font: Font) -> f32 {
    rich_width(&[(text, font)], size)
}

/// `text` unchanged when it fits in `max_width`, or its longest prefix that
/// fits with a trailing ellipsis.
pub fn fit(text: &str, size: f32, font: Font, max_width: f32) -> String {
    if width(text, size, font) <= max_width {
        return text.to_owned();
    }
    let ends: Vec<usize> = text.char_indices().map(|(at, _)| at).skip(1).collect();
    let candidate = |count: usize| {
        let mut prefix = text[..ends.get(count).copied().unwrap_or(text.len())].to_owned();
        prefix.push(ELLIPSIS);
        prefix
    };
    let (mut low, mut high) = (0, ends.len());
    while low < high {
        let mid = (low + high).div_ceil(2);
        if width(&candidate(mid), size, font) <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    candidate(low)
}

/// `spans` wrapped at `max_width` and cut to `lines` lines, the last one ending
/// in an ellipsis when anything was cut, as `-webkit-line-clamp` draws them.
/// Returns each span's kept text, in order.
pub fn clamp(spans: &[(&str, Font)], size: f32, max_width: f32, lines: usize) -> Vec<String> {
    let lines = lines.max(1);
    let starts = line_starts(spans, size, max_width);
    let Some(&cut) = starts.get(lines - 1).filter(|_| starts.len() > lines) else {
        return spans.iter().map(|(text, _)| (*text).to_owned()).collect();
    };
    let joined: String = spans.iter().map(|(text, _)| *text).collect();
    let ends: Vec<usize> = joined[cut..]
        .char_indices()
        .map(|(at, _)| cut + at)
        .skip(1)
        .collect();
    let end_at = |count: usize| ends.get(count).copied().unwrap_or(joined.len());
    let fits = |count: usize| {
        let last = with_ellipsis(slice(spans, cut, end_at(count)));
        let borrowed: Vec<_> = last
            .iter()
            .map(|(text, font)| (text.as_str(), *font))
            .collect();
        rich_width(&borrowed, size) <= max_width
    };
    let (mut low, mut high) = (0, ends.len());
    while low < high {
        let mid = (low + high).div_ceil(2);
        if fits(mid) {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    with_ellipsis(slice(spans, 0, end_at(low)))
        .into_iter()
        .map(|(text, _)| text)
        .collect()
}

fn slice(spans: &[(&str, Font)], from: usize, to: usize) -> Vec<(String, Font)> {
    let mut offset = 0;
    spans
        .iter()
        .map(|(text, font)| {
            let start = from.clamp(offset, offset + text.len()) - offset;
            let end = to.clamp(offset, offset + text.len()) - offset;
            offset += text.len();
            (text[start..end.max(start)].to_owned(), *font)
        })
        .collect()
}

fn with_ellipsis(mut spans: Vec<(String, Font)>) -> Vec<(String, Font)> {
    let last = spans
        .iter()
        .rposition(|(text, _)| !text.is_empty())
        .unwrap_or(0);
    if let Some((text, _)) = spans.get_mut(last) {
        text.push(ELLIPSIS);
    }
    spans
}

fn buffer_for(
    raw: &mut cosmic_text::FontSystem,
    spans: &[(&str, Font)],
    size: f32,
    max_width: Option<f32>,
) -> cosmic_text::Buffer {
    let mut buffer = cosmic_text::Buffer::new(raw, cosmic_text::Metrics::new(size, size));
    buffer.set_size(raw, max_width, None);
    buffer.set_wrap(raw, cosmic_text::Wrap::WordOrGlyph);
    let default = to_attributes(spans.first().map_or(Font::DEFAULT, |(_, font)| *font));
    buffer.set_rich_text(
        raw,
        spans
            .iter()
            .map(|(text, font)| (*text, to_attributes(*font))),
        &default,
        cosmic_text::Shaping::Advanced,
        None,
    );
    buffer.shape_until_scroll(raw, false);
    buffer
}

fn rich_width(spans: &[(&str, Font)], size: f32) -> f32 {
    let mut system = font_system().write().unwrap();
    let raw = system.raw();
    buffer_for(raw, spans, size, None)
        .layout_runs()
        .map(|run| run.line_w)
        .fold(0.0, f32::max)
}

/// Where each wrapped line starts, as a byte offset into the spans' joined text.
fn line_starts(spans: &[(&str, Font)], size: f32, max_width: f32) -> Vec<usize> {
    let mut system = font_system().write().unwrap();
    let raw = system.raw();
    buffer_for(raw, spans, size, Some(max_width))
        .layout_runs()
        .filter_map(|run| run.glyphs.iter().map(|glyph| glyph.start).min())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{clamp, fit, line_starts, width};

    #[test]
    fn short_text_is_kept_and_long_text_ends_in_an_ellipsis_that_fits() {
        let font = iced::Font::MONOSPACE;
        assert_eq!(fit("short", 12.0, font, 200.0), "short");
        let fitted = fit("recovered after daemon restart", 11.5, font, 169.0);
        assert!(fitted.ends_with('…'), "{fitted}");
        assert!(fitted.len() < "recovered after daemon restart".len());
        assert!(width(&fitted, 11.5, font) <= 169.0);
    }

    #[test]
    fn clamp_keeps_text_that_fits_and_ends_the_last_kept_line_in_an_ellipsis() {
        let font = iced::Font::MONOSPACE;
        let bold = iced::Font {
            weight: iced::font::Weight::Bold,
            ..font
        };
        assert_eq!(
            clamp(&[("Deploy", bold), (" done", font)], 12.0, 400.0, 2),
            ["Deploy", " done"]
        );
        let body = "the quick brown fox jumps over the lazy dog ".repeat(6);
        let clamped = clamp(
            &[("Heading", bold), (" ", font), (&body, font)],
            12.0,
            160.0,
            2,
        );
        assert_eq!(clamped[0], "Heading");
        assert!(clamped[2].ends_with('…'), "{clamped:?}");
        let joined: String = clamped.concat();
        assert_eq!(line_starts(&[(&joined, font)], 12.0, 160.0).len(), 2);
        let single = clamp(&[(&body, font)], 12.0, 160.0, 1);
        assert!(width(&single[0], 12.0, font) <= 160.0);
    }
}
