use pm_protocol::domain::Bucket;
use std::collections::{HashMap, HashSet};
fn words(name: &str) -> Vec<&str> {
    name.split(|c: char| c.is_whitespace() || matches!(c, '.' | '_' | '-'))
        .filter(|s| !s.is_empty())
        .collect()
}
pub fn monogram(name: &str) -> String {
    let words = words(name);
    if words.len() >= 2 {
        words
            .iter()
            .take(2)
            .filter_map(|w| w.chars().next())
            .collect::<String>()
            .to_uppercase()
    } else {
        words
            .first()
            .copied()
            .unwrap_or("?")
            .chars()
            .take(2)
            .collect::<String>()
            .to_uppercase()
    }
}
pub fn monograms<'a>(buckets: impl Iterator<Item = &'a Bucket>) -> HashMap<u64, String> {
    let buckets: Vec<_> = buckets.collect();
    let mut counts = HashMap::new();
    for bucket in &buckets {
        *counts.entry(monogram(&bucket.name)).or_insert(0) += 1;
    }
    let mut taken = HashSet::new();
    let mut result = HashMap::new();
    for bucket in buckets {
        let original = monogram(&bucket.name);
        let mut choices = vec![original.clone()];
        if counts.get(&original).copied().unwrap_or_default() > 1 {
            let letters: Vec<_> = words(&bucket.name)
                .join("")
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect();
            let first = letters.first().copied().unwrap_or('?');
            choices.extend(
                letters
                    .iter()
                    .skip(1)
                    .map(|ch| format!("{first}{ch}").to_uppercase()),
            );
            let parts = words(&bucket.name);
            choices.push(if parts.len() >= 3 {
                parts
                    .iter()
                    .take(3)
                    .filter_map(|p| p.chars().next())
                    .collect::<String>()
                    .to_uppercase()
            } else {
                letters.iter().take(3).collect::<String>().to_uppercase()
            });
        }
        let chosen = choices
            .into_iter()
            .find(|v| !taken.contains(v))
            .unwrap_or(original);
        taken.insert(chosen.clone());
        result.insert(bucket.id, chosen);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_keep_master_word_and_unicode_rules() {
        assert_eq!(monogram("Network tests"), "NT");
        assert_eq!(monogram("Default"), "DE");
        assert_eq!(monogram("hello_world"), "HW");
        assert_eq!(monogram(""), "?");
        assert_eq!(monogram("Élan tests"), "ÉT");
    }
}

const MAX_ICON_BYTES: usize = 1024 * 1024;
const MAX_ICON_SIDE: u32 = 1024;
const ICON_PIXELS: u32 = 68;

#[derive(Default)]
pub struct Images(HashMap<u64, (String, Option<iced::widget::image::Handle>)>);
impl Images {
    pub fn refresh(&mut self, buckets: &std::collections::BTreeMap<u64, Bucket>) {
        self.0
            .retain(|id, _| buckets.get(id).is_some_and(|b| b.icon.image.is_some()));
        for bucket in buckets.values() {
            let Some(source) = bucket.icon.image.as_ref() else {
                continue;
            };
            if self.0.get(&bucket.id).is_some_and(|(old, _)| old == source) {
                continue;
            }
            self.0
                .insert(bucket.id, (source.clone(), decode_icon(source)));
        }
    }
    pub fn get(&self, id: u64) -> Option<iced::widget::image::Handle> {
        self.0.get(&id).and_then(|(_, image)| image.clone())
    }
}
pub(super) fn decode_icon(source: &str) -> Option<iced::widget::image::Handle> {
    use base64::Engine;
    use image::ImageReader;
    let (header, encoded) = source.split_once(',')?;
    if !matches!(
        header,
        "data:image/png;base64" | "data:image/jpeg;base64" | "data:image/webp;base64"
    ) || encoded.len() > MAX_ICON_BYTES
    {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let mut reader = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_ICON_SIDE);
    limits.max_image_height = Some(MAX_ICON_SIDE);
    reader.limits(limits);
    let image = reader
        .decode()
        .ok()?
        .resize_to_fill(
            ICON_PIXELS,
            ICON_PIXELS,
            image::imageops::FilterType::Lanczos3,
        )
        .to_rgba8();
    Some(iced::widget::image::Handle::from_rgba(
        ICON_PIXELS,
        ICON_PIXELS,
        image.into_raw(),
    ))
}
pub fn mix(color: iced::Color, base: iced::Color, amount: f32) -> iced::Color {
    iced::Color::from_rgba(
        color.r * amount + base.r * (1.0 - amount),
        color.g * amount + base.g * (1.0 - amount),
        color.b * amount + base.b * (1.0 - amount),
        color.a * amount + base.a * (1.0 - amount),
    )
}

#[cfg(test)]
mod image_tests {
    use super::*;
    use base64::Engine;
    #[test]
    fn rail_images_decode_to_bounded_pixels_and_reject_invalid_data() {
        let source = image::RgbaImage::from_pixel(4, 2, image::Rgba([50, 100, 150, 255]));
        let mut encoded = std::io::Cursor::new(Vec::new());
        source
            .write_to(&mut encoded, image::ImageFormat::Png)
            .unwrap();
        let url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(encoded.into_inner())
        );
        let handle = decode_icon(&url).unwrap();
        let iced::widget::image::Handle::Rgba {
            width,
            height,
            pixels,
            ..
        } = handle
        else {
            panic!("expected decoded pixels")
        };
        assert_eq!((width, height), (ICON_PIXELS, ICON_PIXELS));
        assert_eq!(&pixels[..4], &[50, 100, 150, 255]);
        assert!(decode_icon("data:image/png;base64,broken").is_none());
        assert!(decode_icon("not-a-data-url").is_none());
        let oversized = image::RgbaImage::new(MAX_ICON_SIDE + 1, 1);
        let mut encoded = std::io::Cursor::new(Vec::new());
        oversized
            .write_to(&mut encoded, image::ImageFormat::Png)
            .unwrap();
        let url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(encoded.into_inner())
        );
        assert!(decode_icon(&url).is_none());
    }
    #[test]
    fn rail_color_mixing_uses_source_srgb_weights() {
        let mixed = mix(iced::Color::WHITE, iced::Color::BLACK, 0.28);
        assert_eq!(mixed, iced::Color::from_rgb(0.28, 0.28, 0.28));
    }
}
