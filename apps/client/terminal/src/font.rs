//! The terminal face, JetBrains Mono, rasterized with swash.

use std::collections::HashMap;
use std::sync::Arc;

use swash::scale::{
    image::{Content, Image},
    Render, ScaleContext, Source, StrikeWith,
};
use swash::zeno::{Format, Vector};
use swash::FontRef;

const REGULAR: &[u8] = include_bytes!("../fonts/JetBrainsMono-Regular.ttf");
const BOLD: &[u8] = include_bytes!("../fonts/JetBrainsMono-Bold.ttf");
const ITALIC: &[u8] = include_bytes!("../fonts/JetBrainsMono-Italic.ttf");
const BOLD_ITALIC: &[u8] = include_bytes!("../fonts/JetBrainsMono-BoldItalic.ttf");
/// Prompt and powerline icons, the same symbols font the web terminal uses.
const SYMBOLS: &[u8] = include_bytes!("../fonts/SymbolsNerdFontMono-Regular.ttf");

#[cfg(target_arch = "wasm32")]
mod browser_glyph {
    use super::{Face, Glyph, GlyphImage};
    use js_sys::{Reflect, Uint8Array};
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = pmClientBrowserGlyph)]
        fn measure(px: f32, bold: bool, italic: bool, text: &str) -> f32;
        #[wasm_bindgen(js_namespace = pmClientBrowserGlyph)]
        fn rasterize(px: f32, bold: bool, italic: bool, text: &str, offset: f32) -> JsValue;
    }

    pub fn advance(px: f32, face: Face, text: &str) -> f32 {
        measure(px, face.is_bold(), face.is_italic(), text)
    }

    pub fn draw(px: f32, face: Face, text: &str, offset: f32) -> Option<Glyph> {
        let value = rasterize(px, face.is_bold(), face.is_italic(), text, offset);
        if value.is_null() || value.is_undefined() {
            return None;
        }
        let width = Reflect::get(&value, &JsValue::from_str("width"))
            .ok()?
            .as_f64()? as u32;
        let height = Reflect::get(&value, &JsValue::from_str("height"))
            .ok()?
            .as_f64()? as u32;
        if width == 0 || height == 0 {
            return None;
        }
        let left = Reflect::get(&value, &JsValue::from_str("left"))
            .ok()?
            .as_f64()? as i32;
        let top = Reflect::get(&value, &JsValue::from_str("top"))
            .ok()?
            .as_f64()? as i32;
        let color = Reflect::get(&value, &JsValue::from_str("color"))
            .ok()?
            .as_bool()
            .unwrap_or(false);
        let bytes =
            Uint8Array::new(&Reflect::get(&value, &JsValue::from_str("bytes")).ok()?).to_vec();
        let pixels = usize::try_from(width)
            .ok()?
            .checked_mul(usize::try_from(height).ok()?)?;
        let image = if color {
            if bytes.len() != pixels.checked_mul(4)? {
                return None;
            }
            GlyphImage::Color(bytes)
        } else {
            if bytes.len() != pixels {
                return None;
            }
            GlyphImage::Mask(bytes)
        };
        Some(Glyph {
            width,
            height,
            left,
            top,
            image,
        })
    }
}

/// Splits a fallback run into clusters so variation selectors, skin-tone
/// modifiers, and ZWJ sequences stay attached to their base character.
#[cfg(any(target_arch = "wasm32", test))]
fn split_clusters(text: &str) -> Vec<(usize, &str)> {
    const VARIATION_SELECTOR_TEXT: char = '\u{FE0E}';
    const VARIATION_SELECTOR_EMOJI: char = '\u{FE0F}';
    const KEYCAP_COMBINING: char = '\u{20E3}';
    const ZERO_WIDTH_JOINER: char = '\u{200D}';
    const SKIN_TONE_FIRST: char = '\u{1F3FB}';
    const SKIN_TONE_LAST: char = '\u{1F3FF}';

    let is_extender = |ch: char| {
        matches!(
            ch,
            VARIATION_SELECTOR_TEXT | VARIATION_SELECTOR_EMOJI | KEYCAP_COMBINING | SKIN_TONE_FIRST
                ..=SKIN_TONE_LAST
        )
    };

    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, first)) = chars.next() {
        let mut end = start + first.len_utf8();
        while let Some(&(next_idx, next_ch)) = chars.peek() {
            if is_extender(next_ch) {
                chars.next();
                end = next_idx + next_ch.len_utf8();
            } else if next_ch == ZERO_WIDTH_JOINER {
                chars.next();
                end = next_idx + next_ch.len_utf8();
                if let Some((joined_idx, joined_ch)) = chars.next() {
                    end = joined_idx + joined_ch.len_utf8();
                }
            } else {
                break;
            }
        }
        out.push((start, &text[start..end]));
    }
    out
}

/// Which of the four faces a cell is drawn in.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Face {
    Regular = 0,
    Bold = 1,
    Italic = 2,
    BoldItalic = 3,
}

impl Face {
    pub fn of(bold: bool, italic: bool) -> Face {
        match (bold, italic) {
            (false, false) => Face::Regular,
            (true, false) => Face::Bold,
            (false, true) => Face::Italic,
            (true, true) => Face::BoldItalic,
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn is_bold(self) -> bool {
        matches!(self, Face::Bold | Face::BoldItalic)
    }

    #[cfg(target_arch = "wasm32")]
    fn is_italic(self) -> bool {
        matches!(self, Face::Italic | Face::BoldItalic)
    }

    fn data(self) -> &'static [u8] {
        match self {
            Face::Regular => REGULAR,
            Face::Bold => BOLD,
            Face::Italic => ITALIC,
            Face::BoldItalic => BOLD_ITALIC,
        }
    }

    fn font(self) -> FontRef<'static> {
        FontRef::from_index(self.data(), 0).expect("the bundled face is a valid font")
    }
}

/// A cell's size and where the baseline sits in it, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellMetrics {
    pub width: f32,
    pub height: f32,
    pub baseline: f32,
}

/// One rasterized glyph and where it sits relative to the pen on the baseline.
pub struct Glyph {
    pub width: u32,
    pub height: u32,
    pub left: i32,
    pub top: i32,
    pub image: GlyphImage,
}

/// Coverage is one alpha byte per pixel. Color is the glyph's own straight RGBA.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GlyphImage {
    Mask(Vec<u8>),
    Color(Vec<u8>),
}

impl GlyphImage {
    pub fn bytes_per_row(&self, width: u32) -> u32 {
        match self {
            GlyphImage::Mask(_) => width,
            GlyphImage::Color(_) => width.saturating_mul(4),
        }
    }
}

fn image_of(content: Content, width: u32, height: u32, data: Vec<u8>) -> Option<GlyphImage> {
    let pixels = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?;
    let (color, expected) = match content {
        Content::Color => (true, pixels.checked_mul(4)?),
        Content::Mask => (false, pixels),
        Content::SubpixelMask => return None,
    };
    if data.len() != expected {
        return None;
    }
    Some(if color {
        GlyphImage::Color(data)
    } else {
        GlyphImage::Mask(data)
    })
}

/// A font file a fallback glyph comes from, and the face within it.
#[derive(Clone)]
struct FallbackFace {
    data: Arc<Vec<u8>>,
    index: u32,
}

impl FallbackFace {
    fn font(&self) -> Option<FontRef<'_>> {
        FontRef::from_index(&self.data, self.index as usize)
    }
}

/// The code points the dashboard's JetBrains Mono webfont subsets cover
/// (Latin, Latin Extended, Vietnamese, Cyrillic, Greek). The browser draws
/// anything else, box drawing included, from the next font in its stack.
const WEB_FACE_RANGES: &[(u32, u32)] = &[
    (0x0000, 0x02FF),
    (0x0300, 0x0309),
    (0x0323, 0x0323),
    (0x0329, 0x0329),
    (0x0370, 0x03FF),
    (0x0400, 0x052F),
    (0x1C80, 0x1C8A),
    (0x1D00, 0x1DBF),
    (0x1E00, 0x1EFF),
    (0x2000, 0x206F),
    (0x20A0, 0x20C0),
    (0x2113, 0x2113),
    (0x2116, 0x2116),
    (0x2122, 0x2122),
    (0x2191, 0x2191),
    (0x2193, 0x2193),
    (0x2212, 0x2212),
    (0x2215, 0x2215),
    (0x2C60, 0x2C7F),
    (0x2DE0, 0x2DFF),
    (0xA640, 0xA69F),
    (0xA720, 0xA7FF),
    (0xFE2E, 0xFE2F),
    (0xFEFF, 0xFEFF),
    (0xFFFD, 0xFFFD),
];

fn in_web_face(ch: char) -> bool {
    let code = ch as u32;
    WEB_FACE_RANGES
        .iter()
        .any(|&(first, last)| (first..=last).contains(&code))
}

/// The browser's generic `monospace` face, which the dashboard's terminal
/// stack falls back to before any symbol font.
const MONOSPACE_FALLBACKS: &[&str] = if cfg!(target_os = "macos") {
    &["Menlo"]
} else {
    &["DejaVu Sans Mono", "Liberation Mono"]
};

/// Families tried before scanning every installed font, covering CJK and
/// symbols on macOS and common Linux installs.
const PREFERRED_FALLBACKS: &[&str] = &[
    "PingFang SC",
    "Hiragino Sans",
    "Apple SD Gothic Neo",
    "Apple Symbols",
    "Noto Sans CJK SC",
    "Noto Sans Symbols 2",
    "DejaVu Sans",
];

/// Where a character the bundled faces lack is drawn from: the bundled
/// symbols font first, then a preferred installed family, then any installed
/// font that has it. Each character is looked up once, and only fonts that
/// supplied a glyph stay in memory.
struct Fallbacks {
    symbols: FallbackFace,
    system: Option<fontdb::Database>,
    files: HashMap<fontdb::ID, Arc<Vec<u8>>>,
    by_char: HashMap<char, Option<u32>>,
    faces: Vec<FallbackFace>,
}

impl Fallbacks {
    /// The first of `families` installed with a glyph for `ch`.
    fn installed(&mut self, families: &[&str], ch: char) -> Option<FallbackFace> {
        let db = self.system.get_or_insert_with(|| {
            let mut db = fontdb::Database::new();
            #[cfg(not(target_arch = "wasm32"))]
            db.load_system_fonts();
            db
        });
        for family in families {
            let Some(id) = db.query(&fontdb::Query {
                families: &[fontdb::Family::Name(family)],
                ..fontdb::Query::default()
            }) else {
                continue;
            };
            let covers = db.with_face_data(id, |data, index| {
                FontRef::from_index(data, index as usize)
                    .is_some_and(|font| font.charmap().map(ch) != 0)
            });
            if covers == Some(true) {
                let data = match self.files.get(&id) {
                    Some(data) => data.clone(),
                    None => {
                        let data = db.with_face_data(id, |data, _| Arc::new(data.to_vec()))?;
                        self.files.insert(id, data.clone());
                        data
                    }
                };
                let index = db.face(id).map_or(0, |face| face.index);
                return Some(FallbackFace { data, index });
            }
        }
        None
    }

    fn new() -> Self {
        Fallbacks {
            symbols: FallbackFace {
                data: Arc::new(SYMBOLS.to_vec()),
                index: 0,
            },
            system: None,
            files: HashMap::new(),
            by_char: HashMap::new(),
            faces: Vec::new(),
        }
    }

    fn face_for(&mut self, ch: char) -> Option<FallbackFace> {
        let index = self.index_for(ch)?;
        self.faces.get(index as usize).cloned()
    }

    /// The fallback face for `ch` as a stable index into the loaded faces.
    fn index_for(&mut self, ch: char) -> Option<u32> {
        if let Some(found) = self.by_char.get(&ch) {
            return *found;
        }
        let found =
            self.search(ch).map(|face| {
                match self.faces.iter().position(|known| {
                    Arc::ptr_eq(&known.data, &face.data) && known.index == face.index
                }) {
                    Some(index) => index as u32,
                    None => {
                        self.faces.push(face);
                        (self.faces.len() - 1) as u32
                    }
                }
            });
        self.by_char.insert(ch, found);
        found
    }

    fn search(&mut self, ch: char) -> Option<FallbackFace> {
        if let Some(face) = self.installed(MONOSPACE_FALLBACKS, ch) {
            return Some(face);
        }
        if self
            .symbols
            .font()
            .is_some_and(|font| font.charmap().map(ch) != 0)
        {
            return Some(self.symbols.clone());
        }
        let db = self.system.get_or_insert_with(|| {
            let mut db = fontdb::Database::new();
            #[cfg(not(target_arch = "wasm32"))]
            db.load_system_fonts();
            db
        });
        let preferred = PREFERRED_FALLBACKS.iter().filter_map(|family| {
            db.query(&fontdb::Query {
                families: &[fontdb::Family::Name(family)],
                ..fontdb::Query::default()
            })
        });
        let mut candidates: Vec<fontdb::ID> = preferred.collect();
        candidates.extend(db.faces().map(|face| face.id));
        for id in candidates {
            if let Some(data) = self.files.get(&id) {
                let index = db.face(id).map_or(0, |face| face.index);
                let face = FallbackFace {
                    data: data.clone(),
                    index,
                };
                if face.font().is_some_and(|font| font.charmap().map(ch) != 0) {
                    return Some(face);
                }
                continue;
            }
            let covers = db.with_face_data(id, |data, index| {
                FontRef::from_index(data, index as usize)
                    .is_some_and(|font| font.charmap().map(ch) != 0)
            });
            if covers != Some(true) {
                continue;
            }
            let (data, index) =
                db.with_face_data(id, |data, index| (Arc::new(data.to_vec()), index))?;
            self.files.insert(id, data.clone());
            return Some(FallbackFace { data, index });
        }
        None
    }
}

/// The browser dashboard draws its canvas terminal unhinted, as macOS does.
const HINTING: bool = false;

/// Horizontal subpixel positions a glyph is rasterized at, as Skia uses.
pub const SUBPIXEL_PHASES: u8 = 4;

/// The subpixel phase of a pen position, and the whole pixel it rounds down to.
pub fn subpixel(x: f32) -> (f32, u8) {
    let whole = x.floor();
    let phases = f32::from(SUBPIXEL_PHASES);
    let phase = ((x - whole) * phases).round();
    if phase >= phases {
        (whole + 1.0, 0)
    } else {
        (whole, phase as u8)
    }
}

/// Which font a shaped glyph id belongs to.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum FontKey {
    Face(Face),
    Fallback(u32),
    #[cfg(target_arch = "wasm32")]
    Browser(Face),
}

/// A glyph placed by shaping a run: its pen offset from the run's start in
/// physical pixels, and the byte in the run's text it came from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapedGlyph {
    pub font: FontKey,
    pub id: u16,
    pub x: f32,
    pub y: f32,
    pub source: usize,
}

/// Shaped runs kept between frames before the cache starts over.
const SHAPE_CACHE_RUNS: usize = 4096;

pub struct Fonts {
    px: f32,
    context: ScaleContext,
    shaper: swash::shape::ShapeContext,
    fallbacks: Fallbacks,
    shaped: HashMap<(Face, String), (Vec<ShapedGlyph>, f32)>,
    #[cfg(target_arch = "wasm32")]
    browser_glyphs: Vec<String>,
    #[cfg(target_arch = "wasm32")]
    browser_glyph_ids: HashMap<String, u16>,
}

impl Fonts {
    /// `px` is the font size in physical pixels: points times the display scale.
    pub fn new(px: f32) -> Self {
        Fonts {
            px,
            context: ScaleContext::new(),
            shaper: swash::shape::ShapeContext::new(),
            fallbacks: Fallbacks::new(),
            shaped: HashMap::new(),
            #[cfg(target_arch = "wasm32")]
            browser_glyphs: Vec::new(),
            #[cfg(target_arch = "wasm32")]
            browser_glyph_ids: HashMap::new(),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn register_browser_glyph(&mut self, cluster: &str) -> u16 {
        if let Some(&id) = self.browser_glyph_ids.get(cluster) {
            return id;
        }
        let Ok(next) = u16::try_from(self.browser_glyphs.len() + 1) else {
            return 0;
        };
        let owned = cluster.to_owned();
        self.browser_glyphs.push(owned.clone());
        self.browser_glyph_ids.insert(owned, next);
        next
    }

    pub fn px(&self) -> f32 {
        self.px
    }

    pub fn metrics(&self) -> CellMetrics {
        let font = Face::Regular.font();
        let advance = font
            .glyph_metrics(&[])
            .scale(self.px)
            .advance_width(font.charmap().map('M'));
        {
            let mut context = ScaleContext::new();
            let mut scaler = context.builder(font).size(self.px).hint(false).build();
            let (ascent, descent) = ['M', 'g']
                .into_iter()
                .filter_map(|ch| scaler.scale_outline(font.charmap().map(ch)))
                .map(|outline| outline.bounds())
                .fold((0.0_f32, 0.0_f32), |(ascent, descent), bounds| {
                    (ascent.max(bounds.max.y), descent.max(-bounds.min.y))
                });
            let ink = ascent + descent;
            let height = (self.px * 1.35).round().max(ink).max(1.0);
            CellMetrics {
                width: advance.max(1.0),
                height,
                baseline: ((height - ink) / 2.0 + ascent).round(),
            }
        }
    }

    /// The glyph for `ch` in `face`, from a fallback font when the face has
    /// none, or `None` when no font has it or it draws nothing, such as a space.
    /// `offset` shifts the outline right by a fraction of a pixel, so a glyph
    /// whose cell starts between pixels keeps its shape instead of being
    /// resampled.
    pub fn rasterize(&mut self, face: Face, ch: char, offset: f32) -> Option<Glyph> {
        let font = face.font();
        let id = font.charmap().map(ch);
        if id != 0 {
            return Self::draw(&mut self.context, self.px, font, id, offset);
        }
        let fallback = self.fallbacks.face_for(ch)?;
        let font = fallback.font()?;
        let id = font.charmap().map(ch);
        Self::draw(&mut self.context, self.px, font, id, offset)
    }

    /// The font that draws `ch` in `face`: the face itself, or the fallback
    /// that has it.
    pub fn key_for(&mut self, face: Face, ch: char) -> FontKey {
        if in_web_face(ch) && face.font().charmap().map(ch) != 0 {
            return FontKey::Face(face);
        }
        if let Some(index) = self.fallbacks.index_for(ch) {
            return FontKey::Fallback(index);
        }
        if face.font().charmap().map(ch) != 0 {
            return FontKey::Face(face);
        }
        #[cfg(target_arch = "wasm32")]
        {
            let mut buf = [0u8; 4];
            let _ = self.register_browser_glyph(ch.encode_utf8(&mut buf));
            FontKey::Browser(face)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            FontKey::Face(face)
        }
    }

    fn font_of(&self, key: FontKey) -> Option<FontRef<'_>> {
        match key {
            FontKey::Face(face) => Some(face.font()),
            FontKey::Fallback(index) => self.fallbacks.faces.get(index as usize)?.font(),
            #[cfg(target_arch = "wasm32")]
            FontKey::Browser(_) => None,
        }
    }

    /// The glyph id `key` maps `ch` to.
    pub fn glyph_id(&self, key: FontKey, ch: char) -> u16 {
        #[cfg(target_arch = "wasm32")]
        if matches!(key, FontKey::Browser(_)) {
            let mut buf = [0u8; 4];
            return self
                .browser_glyph_ids
                .get(ch.encode_utf8(&mut buf))
                .copied()
                .unwrap_or(0);
        }
        self.font_of(key).map_or(0, |font| font.charmap().map(ch))
    }

    /// Shapes `text` in `face` with the font's contextual alternates, as a
    /// browser canvas draws a run of text. Characters the face lacks are
    /// shaped in their fallback font. Returns the glyphs and the run's advance.
    pub fn shape(&mut self, face: Face, text: &str) -> (Vec<ShapedGlyph>, f32) {
        if let Some(found) = self.shaped.get(&(face, text.to_owned())) {
            return found.clone();
        }
        let shaped = self.shape_uncached(face, text);
        if self.shaped.len() >= SHAPE_CACHE_RUNS {
            self.shaped.clear();
        }
        self.shaped.insert((face, text.to_owned()), shaped.clone());
        shaped
    }

    fn shape_uncached(&mut self, face: Face, text: &str) -> (Vec<ShapedGlyph>, f32) {
        let mut segments: Vec<(FontKey, usize, usize)> = Vec::new();
        for (start, ch) in text.char_indices() {
            let key = self.key_for(face, ch);
            let end = start + ch.len_utf8();
            match segments.last_mut() {
                Some(last) if last.0 == key => last.2 = end,
                _ => segments.push((key, start, end)),
            }
        }
        let mut glyphs = Vec::new();
        let mut pen = 0.0;
        for (key, start, end) in segments {
            #[cfg(target_arch = "wasm32")]
            if let FontKey::Browser(browser_face) = key {
                let fallback_width = self.metrics().width;
                for (rel, cluster) in split_clusters(&text[start..end]) {
                    let id = self.register_browser_glyph(cluster);
                    let measured = browser_glyph::advance(self.px, browser_face, cluster);
                    let advance = if measured > 0.0 {
                        measured
                    } else {
                        let cols = cluster
                            .chars()
                            .next()
                            .and_then(unicode_width::UnicodeWidthChar::width)
                            .unwrap_or(1)
                            .max(1);
                        fallback_width * cols as f32
                    };
                    glyphs.push(ShapedGlyph {
                        font: key,
                        id,
                        x: pen,
                        y: 0.0,
                        source: start + rel,
                    });
                    pen += advance;
                }
                continue;
            }
            let Some(font) = (match key {
                FontKey::Face(face) => Some(face.font()),
                FontKey::Fallback(index) => self
                    .fallbacks
                    .faces
                    .get(index as usize)
                    .and_then(|face| face.font()),
                #[cfg(target_arch = "wasm32")]
                FontKey::Browser(_) => None,
            }) else {
                continue;
            };
            let mut shaper = self.shaper.builder(font).size(self.px).build();
            shaper.add_str(&text[start..end]);
            shaper.shape_with(|cluster| {
                for glyph in cluster.glyphs {
                    glyphs.push(ShapedGlyph {
                        font: key,
                        id: glyph.id,
                        x: pen + glyph.x,
                        y: glyph.y,
                        source: start + cluster.source.start as usize,
                    });
                    pen += glyph.advance;
                }
            });
        }
        (glyphs, pen)
    }

    /// Rasterizes glyph `id` of `key`, shifted right by `offset` pixels.
    pub fn rasterize_id(&mut self, key: FontKey, id: u16, offset: f32) -> Option<Glyph> {
        let px = self.px;
        #[cfg(target_arch = "wasm32")]
        if let FontKey::Browser(browser_face) = key {
            let cluster = self.browser_glyphs.get(id.checked_sub(1)? as usize)?;
            return browser_glyph::draw(px, browser_face, cluster, offset);
        }
        let font = match key {
            FontKey::Face(face) => face.font(),
            FontKey::Fallback(index) => self.fallbacks.faces.get(index as usize)?.font()?,
            #[cfg(target_arch = "wasm32")]
            FontKey::Browser(_) => return None,
        };
        Self::draw(&mut self.context, px, font, id, offset)
    }

    fn draw(
        context: &mut ScaleContext,
        px: f32,
        font: FontRef<'_>,
        id: u16,
        offset: f32,
    ) -> Option<Glyph> {
        let mut scaler = context.builder(font).size(px).hint(HINTING).build();
        let image: Image = Render::new(&[
            Source::ColorOutline(0),
            Source::ColorBitmap(StrikeWith::BestFit),
            Source::Outline,
        ])
        .format(Format::Alpha)
        .offset(Vector::new(offset, 0.0))
        .render(&mut scaler, id)?;
        let width = image.placement.width;
        let height = image.placement.height;
        if width == 0 || height == 0 {
            return None;
        }
        Some(Glyph {
            width,
            height,
            left: image.placement.left,
            top: image.placement.top,
            image: image_of(image.content, width, height, image.data)?,
        })
    }
}

pub fn scaled_metrics(points: f32, scale: f32) -> CellMetrics {
    let logical = Fonts::new(points).metrics();
    CellMetrics {
        width: logical.width * scale,
        height: logical.height * scale,
        baseline: logical.baseline * scale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_use_the_browser_canvas_advance_and_row_height() {
        // The dashboard measures `M` with canvas measureText, which keeps the
        // fractional 0.6em advance, and rounds the row to 1.35 times the size.
        let terminal = Fonts::new(13.0).metrics();
        assert!((terminal.width - 7.8).abs() < 0.001, "{}", terminal.width);
        assert_eq!(terminal.height, 18.0);
        let small = Fonts::new(12.0).metrics();
        assert!((small.width - 7.2).abs() < 0.001, "{}", small.width);
        assert_eq!(small.height, 16.0);
        let normal = scaled_metrics(14.0, 1.0);
        for scale in [1.25, 1.5, 2.0] {
            let scaled = scaled_metrics(14.0, scale);
            assert_eq!(scaled.width, normal.width * scale);
            assert_eq!(scaled.height, normal.height * scale);
            assert_eq!(scaled.baseline, normal.baseline * scale);
        }
    }

    #[test]
    fn a_cell_is_taller_than_it_is_wide_and_grows_with_the_size() {
        let small = Fonts::new(13.0).metrics();
        let large = Fonts::new(26.0).metrics();
        assert!(small.height > small.width);
        assert!(large.width > small.width && large.height > small.height);
        assert!(small.baseline > 0.0 && small.baseline < small.height);
    }

    #[test]
    fn letters_have_ink_and_a_space_has_none() {
        let mut fonts = Fonts::new(16.0);
        let m = fonts
            .rasterize(Face::Regular, 'M', 0.0)
            .expect("M has a glyph");
        let GlyphImage::Mask(coverage) = &m.image else {
            panic!("a letter is a coverage glyph");
        };
        assert!(coverage.iter().any(|&a| a > 200));
        assert_eq!(coverage.len(), (m.width * m.height) as usize);
        assert!(fonts.rasterize(Face::Regular, ' ', 0.0).is_none());
        assert!(fonts.rasterize(Face::Bold, 'M', 0.0).is_some());
    }

    #[test]
    fn box_drawing_falls_outside_the_dashboard_webfont_subsets() {
        assert!(in_web_face('a') && in_web_face('ж') && in_web_face('—'));
        assert!(!in_web_face('│') && !in_web_face('日') && !in_web_face('✔'));
    }

    #[test]
    fn a_run_shapes_contextual_alternates_like_the_browser() {
        let mut fonts = Fonts::new(13.0);
        let (plain, _) = fonts.shape(Face::Regular, "a/b");
        let (slashes, _) = fonts.shape(Face::Regular, "//");
        let slash = fonts.glyph_id(FontKey::Face(Face::Regular), '/');
        assert!(plain.iter().any(|glyph| glyph.id == slash));
        assert!(slashes.iter().any(|glyph| glyph.id != slash));
    }

    #[test]
    fn a_fractional_pen_position_rounds_to_the_nearest_quarter_pixel_phase() {
        assert_eq!(subpixel(10.0), (10.0, 0));
        assert_eq!(subpixel(10.2), (10.0, 1));
        assert_eq!(subpixel(10.6), (10.0, 2));
        assert_eq!(subpixel(10.8), (10.0, 3));
        assert_eq!(subpixel(10.9), (11.0, 0));
    }

    #[test]
    fn a_subpixel_offset_moves_the_coverage_rather_than_the_bitmap_origin() {
        let mut fonts = Fonts::new(13.0);
        let whole = fonts.rasterize(Face::Regular, 'l', 0.0).unwrap();
        let shifted = fonts.rasterize(Face::Regular, 'l', 0.5).unwrap();
        assert_ne!(whole.image, shifted.image);
        assert!((shifted.left - whole.left).abs() <= 1);
    }

    #[test]
    fn a_color_glyph_keeps_four_bytes_per_pixel_and_a_mask_keeps_one() {
        let color = image_of(Content::Color, 2, 2, vec![7; 16]).expect("rgba");
        assert!(matches!(color, GlyphImage::Color(ref px) if px.len() == 16));
        assert_eq!(color.bytes_per_row(2), 8);
        let mask = image_of(Content::Mask, 2, 2, vec![9; 4]).expect("mask");
        assert!(matches!(mask, GlyphImage::Mask(ref px) if px == &vec![9; 4]));
        assert_eq!(mask.bytes_per_row(2), 2);
        assert!(image_of(Content::Color, 2, 2, vec![7; 4]).is_none());
        assert!(image_of(Content::Mask, 2, 2, vec![9; 16]).is_none());
        assert!(image_of(Content::SubpixelMask, 2, 2, vec![1; 16]).is_none());
    }

    #[test]
    fn browser_fallback_clusters_keep_symbols_separate_and_join_variation_sequences() {
        assert_eq!(split_clusters("⏵⏵"), vec![(0, "⏵"), (3, "⏵")]);
        assert_eq!(split_clusters("⚠️"), vec![(0, "⚠️")]);
        assert_eq!(split_clusters("🧑‍💻a"), vec![(0, "🧑‍💻"), (11, "a")]);
    }
}
