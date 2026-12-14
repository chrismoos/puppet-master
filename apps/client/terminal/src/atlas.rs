//! Glyph bitmaps packed into a coverage texture and a color texture.

use crate::gpu as wgpu;

use std::collections::HashMap;

use crate::font::{FontKey, Fonts, GlyphImage, SUBPIXEL_PHASES};

/// The atlas texture's side, in pixels. A full one is cleared and refilled
/// with the glyphs still on screen.
pub const ATLAS_SIZE: u32 = 2048;
/// Space between packed glyphs, so sampling never bleeds into a neighbor.
const GUTTER: u32 = 1;

/// Where a glyph is in the atlas and how it sits on the baseline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub left: i32,
    pub top: i32,
}

/// Which atlas holds the glyph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ink {
    Mask(Placed),
    Color(Placed),
}

impl Ink {
    pub fn placed(self) -> Placed {
        match self {
            Ink::Mask(placed) | Ink::Color(placed) => placed,
        }
    }
}

#[derive(Default)]
struct Shelf {
    cursor_x: u32,
    cursor_y: u32,
    shelf_height: u32,
}

impl Shelf {
    fn clear(&mut self) {
        *self = Self::default();
    }

    fn is_full(&self) -> bool {
        self.cursor_y >= ATLAS_SIZE
    }

    fn allocate(&mut self, width: u32, height: u32) -> Option<(u32, u32)> {
        if width + GUTTER > ATLAS_SIZE || height + GUTTER > ATLAS_SIZE {
            return None;
        }
        if self.cursor_x + width + GUTTER > ATLAS_SIZE {
            self.cursor_x = 0;
            self.cursor_y += self.shelf_height + GUTTER;
            self.shelf_height = 0;
        }
        if self.cursor_y + height + GUTTER > ATLAS_SIZE {
            self.cursor_y = ATLAS_SIZE;
            return None;
        }
        let at = (self.cursor_x, self.cursor_y);
        self.cursor_x += width + GUTTER;
        self.shelf_height = self.shelf_height.max(height);
        Some(at)
    }
}

/// Packs glyphs in rows ("shelves") from the top down.
pub struct Atlas {
    mask: wgpu::Texture,
    // A color glyph's pixels are its own RGBA, so they cannot share the coverage atlas.
    color: wgpu::Texture,
    glyphs: HashMap<(FontKey, u16, u8), Option<Ink>>,
    mask_shelf: Shelf,
    color_shelf: Shelf,
}

impl Atlas {
    pub fn new(device: &wgpu::Device) -> Self {
        Atlas {
            mask: texture(device, "glyph atlas", wgpu::TextureFormat::R8Unorm),
            color: texture(device, "glyph color atlas", wgpu::TextureFormat::Rgba8Unorm),
            glyphs: HashMap::new(),
            mask_shelf: Shelf::default(),
            color_shelf: Shelf::default(),
        }
    }

    pub fn mask_view(&self) -> wgpu::TextureView {
        self.mask
            .create_view(&wgpu::TextureViewDescriptor::default())
    }

    pub fn color_view(&self) -> wgpu::TextureView {
        self.color
            .create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// Drops every glyph, for a font size change or a full atlas.
    pub fn clear(&mut self) {
        self.glyphs.clear();
        self.mask_shelf.clear();
        self.color_shelf.clear();
    }

    /// The glyph's place in the atlas, rasterizing and uploading it the first
    /// time. `None` for a character with nothing to draw.
    pub fn glyph(
        &mut self,
        queue: &wgpu::Queue,
        fonts: &mut Fonts,
        font: FontKey,
        id: u16,
        phase: u8,
    ) -> Option<Ink> {
        if let Some(found) = self.glyphs.get(&(font, id, phase)) {
            return *found;
        }
        let offset = f32::from(phase) / f32::from(SUBPIXEL_PHASES);
        let placed = fonts.rasterize_id(font, id, offset).and_then(|glyph| {
            let color = matches!(glyph.image, GlyphImage::Color(_));
            let (x, y) = if color {
                self.color_shelf.allocate(glyph.width, glyph.height)?
            } else {
                self.mask_shelf.allocate(glyph.width, glyph.height)?
            };
            let texture = if color { &self.color } else { &self.mask };
            let data = match &glyph.image {
                GlyphImage::Mask(data) | GlyphImage::Color(data) => data.as_slice(),
            };
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(glyph.image.bytes_per_row(glyph.width)),
                    rows_per_image: Some(glyph.height),
                },
                wgpu::Extent3d {
                    width: glyph.width,
                    height: glyph.height,
                    depth_or_array_layers: 1,
                },
            );
            let placed = Placed {
                x,
                y,
                width: glyph.width,
                height: glyph.height,
                left: glyph.left,
                top: glyph.top,
            };
            Some(if color {
                Ink::Color(placed)
            } else {
                Ink::Mask(placed)
            })
        });
        self.glyphs.insert((font, id, phase), placed);
        placed
    }

    /// Whether either atlas ran out of room and must be cleared before more
    /// glyphs fit.
    pub fn is_full(&self) -> bool {
        self.mask_shelf.is_full() || self.color_shelf.is_full()
    }
}

fn texture(device: &wgpu::Device, label: &str, format: wgpu::TextureFormat) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: ATLAS_SIZE,
            height: ATLAS_SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}
