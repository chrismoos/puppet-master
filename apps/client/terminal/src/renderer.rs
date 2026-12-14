//! Draws a frame of cells on the GPU: one pass of rectangles for
//! backgrounds, one of glyphs from the atlas, one of rectangles for
//! underlines, strikethrough and the cursor.
//!
//! Colors are written as given, so a target should use a non-sRGB format
//! (such as `Bgra8Unorm`) to show the terminal's colors exactly.

use crate::gpu as wgpu;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::atlas::{Atlas, Ink, ATLAS_SIZE};
use crate::font::{CellMetrics, Face, Fonts};
use crate::pointer::Scrollbar;
use crate::vt::{style, CursorShape, Frame, Rgb};

/// Rectangle and glyph instances a buffer holds before it is grown.
const INITIAL_INSTANCES: usize = 4096;
const FAINT_ALPHA: f32 = 0.5;
const OPAQUE: f32 = 1.0;
/// The scrollbar thumb's width, as a fraction of a cell's.
const SCROLLBAR_WIDTH_CELLS: f32 = 0.35;
const SCROLLBAR_ALPHA: f32 = 0.4;

/// The code of a single block element, U+2580 to U+259F.
fn block_element(text: &str) -> Option<u32> {
    let mut chars = text.chars();
    let code = chars.next()? as u32;
    (chars.next().is_none() && (0x2580..=0x259f).contains(&code)).then_some(code)
}

pub fn scrollbar_thumb(
    bar: Scrollbar,
    width: f32,
    height: f32,
    cell_width: f32,
) -> Option<[f32; 4]> {
    let max_offset = bar.total.saturating_sub(bar.len);
    if max_offset == 0 {
        return None;
    }
    let thumb = (cell_width * SCROLLBAR_WIDTH_CELLS).max(2.0);
    let length = (height * bar.len as f32 / bar.total as f32)
        .max(thumb * 2.0)
        .min(height);
    let top = (height - length) * bar.offset.min(max_offset) as f32 / max_offset as f32;
    Some([width - thumb * 1.5, top, thumb, length])
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Viewport {
    size: [f32; 2],
    pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RectInstance {
    origin: [f32; 2],
    size: [f32; 2],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlyphInstance {
    origin: [f32; 2],
    size: [f32; 2],
    uv_origin: [f32; 2],
    uv_size: [f32; 2],
    color: [f32; 4],
}

/// `tint` over `under`, by the tint's own opacity.
fn blend(under: Rgb, tint: Tint) -> Rgb {
    let mix = |a: u8, b: u8| -> u8 {
        (f32::from(a) * (1.0 - tint.alpha) + f32::from(b) * tint.alpha).round() as u8
    };
    Rgb {
        r: mix(under.r, tint.color.r),
        g: mix(under.g, tint.color.g),
        b: mix(under.b, tint.color.b),
    }
}

/// A translucent color, such as the theme's selection highlight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    pub color: Rgb,
    pub alpha: f32,
}

fn color(rgb: Rgb, alpha: f32) -> [f32; 4] {
    [
        f32::from(rgb.r) / 255.0,
        f32::from(rgb.g) / 255.0,
        f32::from(rgb.b) / 255.0,
        alpha,
    ]
}

/// A growable GPU buffer of instances.
struct Instances {
    buffer: wgpu::Buffer,
    capacity: usize,
    label: &'static str,
}

impl Instances {
    fn new<T: Pod>(device: &wgpu::Device, label: &'static str) -> Self {
        Instances {
            buffer: Self::allocate::<T>(device, label, INITIAL_INSTANCES),
            capacity: INITIAL_INSTANCES,
            label,
        }
    }

    fn allocate<T: Pod>(
        device: &wgpu::Device,
        label: &'static str,
        capacity: usize,
    ) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: (capacity * std::mem::size_of::<T>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn upload<T: Pod>(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, items: &[T]) {
        if items.len() > self.capacity {
            self.capacity = items.len().next_power_of_two();
            self.buffer = Self::allocate::<T>(device, self.label, self.capacity);
        }
        if !items.is_empty() {
            queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(items));
        }
    }
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    fonts: Fonts,
    metrics: CellMetrics,
    atlas: Atlas,
    viewport: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    bind_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    rect_pipeline: wgpu::RenderPipeline,
    glyph_pipeline: wgpu::RenderPipeline,
    color_glyph_pipeline: wgpu::RenderPipeline,
    cut_pipeline: wgpu::RenderPipeline,
    /// The theme's selection highlight, or swapped colors without one.
    selection: Option<Tint>,
    focused: bool,
    cursor_shown: bool,
    shaped_runs: bool,
    /// Where the viewport is in the scrollback, shown while scrolled back.
    scrollbar: Option<Scrollbar>,
    hovered_link: Option<crate::pointer::LinkRange>,
    holes: Instances,
    hole_items: Vec<RectInstance>,
    backgrounds: Instances,
    glyphs: Instances,
    color_glyphs: Instances,
    overlays: Instances,
    background_items: Vec<RectInstance>,
    glyph_items: Vec<GlyphInstance>,
    color_glyph_items: Vec<GlyphInstance>,
    overlay_items: Vec<RectInstance>,
}

impl Renderer {
    /// `font_px` is the font size in physical pixels: points times the
    /// display's scale factor.
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        font_px: f32,
    ) -> Self {
        let fonts = Fonts::new(font_px);
        let metrics = fonts.metrics();
        let atlas = Atlas::new(&device);
        let viewport = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("terminal viewport"),
            contents: bytemuck::bytes_of(&Viewport {
                size: [1.0, 1.0],
                pad: [0.0; 2],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glyph sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("terminal bindings"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let bind_group = Self::bind(&device, &bind_layout, &viewport, &atlas, &sampler);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("terminal shader"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "const SRGB_TARGET: bool = {};\n{}",
                    format.is_srgb(),
                    include_str!("shader.wgsl")
                )
                .into(),
            ),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terminal pipeline layout"),
            bind_group_layouts: &[&bind_layout],
            push_constant_ranges: &[],
        });
        let rect_attributes =
            wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4];
        let glyph_attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32x2, 4 => Float32x4];
        let pipeline = |label, vs, fs, stride, attributes: &[wgpu::VertexAttribute], blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[vertex_layout(wgpu::VertexBufferLayout {
                        array_stride: stride,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes,
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview: None,
                cache: None,
            })
        };
        let rect_pipeline = pipeline(
            "terminal rects",
            "rect_vs",
            "rect_fs",
            std::mem::size_of::<RectInstance>() as u64,
            &rect_attributes,
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let glyph_pipeline = pipeline(
            "terminal glyphs",
            "glyph_vs",
            "glyph_fs",
            std::mem::size_of::<GlyphInstance>() as u64,
            &glyph_attributes,
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let color_glyph_pipeline = pipeline(
            "terminal color glyphs",
            "glyph_vs",
            "color_glyph_fs",
            std::mem::size_of::<GlyphInstance>() as u64,
            &glyph_attributes,
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        // Writes its color as is, so a hole is fully transparent.
        let cut_pipeline = pipeline(
            "terminal holes",
            "rect_vs",
            "rect_fs",
            std::mem::size_of::<RectInstance>() as u64,
            &rect_attributes,
            None,
        );
        Renderer {
            backgrounds: Instances::new::<RectInstance>(&device, "terminal backgrounds"),
            glyphs: Instances::new::<GlyphInstance>(&device, "terminal glyphs"),
            color_glyphs: Instances::new::<GlyphInstance>(&device, "terminal color glyphs"),
            overlays: Instances::new::<RectInstance>(&device, "terminal overlays"),
            holes: Instances::new::<RectInstance>(&device, "terminal holes"),
            cut_pipeline,
            hole_items: Vec::new(),
            selection: None,
            focused: true,
            cursor_shown: true,
            shaped_runs: false,
            scrollbar: None,
            hovered_link: None,
            device,
            queue,
            fonts,
            metrics,
            atlas,
            viewport,
            bind_group,
            bind_layout,
            sampler,
            rect_pipeline,
            glyph_pipeline,
            color_glyph_pipeline,
            background_items: Vec::new(),
            glyph_items: Vec::new(),
            color_glyph_items: Vec::new(),
            overlay_items: Vec::new(),
        }
    }

    fn bind(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        viewport: &wgpu::Buffer,
        atlas: &Atlas,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        let mask = atlas.mask_view();
        let color = atlas.color_view();
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("terminal bind group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: viewport.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&mask),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&color),
                },
            ],
        })
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn metrics(&self) -> CellMetrics {
        self.metrics
    }

    /// Lays cells out at exactly `width` by `height` physical pixels, such
    /// as the page's own cell size, so this grid lines up with the browser's.
    /// The glyphs stay at the font size, vertically centered in the cell.
    pub fn set_cell_size(&mut self, width: f32, height: f32) {
        let natural = self.fonts.metrics();
        let slack = (height - natural.height).max(0.0);
        self.metrics = CellMetrics {
            width: width.max(1.0),
            height: height.max(1.0),
            baseline: (natural.baseline + slack / 2.0).round(),
        };
    }

    pub fn set_metrics(&mut self, metrics: CellMetrics) {
        self.metrics = metrics;
    }

    pub fn set_scrollbar(&mut self, bar: Option<Scrollbar>) {
        self.scrollbar = bar;
    }

    /// An unfocused terminal draws a hollow cursor whatever its shape, as the
    /// dashboard does for a terminal without keyboard focus.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Hides the cursor for the off phase of a blink.
    pub fn set_cursor_shown(&mut self, shown: bool) {
        self.cursor_shown = shown;
    }

    pub fn set_selection(&mut self, tint: Option<Tint>) {
        self.selection = tint;
    }

    /// Leaves these rectangles, `[x, y, width, height]` in physical pixels,
    /// fully transparent, so page content over the terminal shows through
    /// when the surface composites with alpha.
    pub fn set_holes(&mut self, holes: &[[f32; 4]]) {
        self.hole_items = holes
            .iter()
            .map(|&[x, y, width, height]| RectInstance {
                origin: [x, y],
                size: [width, height],
                color: [0.0; 4],
            })
            .collect();
    }

    /// Changes the font size, for a zoom or a display with another scale.
    pub fn set_font_px(&mut self, px: f32) {
        if (px - self.fonts.px()).abs() < f32::EPSILON {
            return;
        }
        self.fonts = Fonts::new(px);
        self.metrics = self.fonts.metrics();
        self.atlas.clear();
    }

    /// The grid that fits `width` by `height` physical pixels inside
    /// `padding` on every side.
    pub fn grid_for(&self, width: f32, height: f32, padding: f32) -> (u16, u16) {
        let cols = ((width - 2.0 * padding) / self.metrics.width)
            .floor()
            .max(1.0);
        let rows = ((height - 2.0 * padding) / self.metrics.height)
            .floor()
            .max(1.0);
        (
            cols.min(f32::from(u16::MAX)) as u16,
            rows.min(f32::from(u16::MAX)) as u16,
        )
    }

    /// Draws `frame` onto `target`, a `width` by `height` pixel surface,
    /// with the grid inset by `padding` pixels.
    pub fn render(
        &mut self,
        frame: &Frame,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        padding: f32,
    ) {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("terminal"),
            });
        self.encode(frame, target, width, height, padding, &mut encoder, None);
        self.queue.submit([encoder.finish()]);
    }

    pub fn encode(
        &mut self,
        frame: &Frame,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        padding: f32,
        encoder: &mut wgpu::CommandEncoder,
        placement: Option<([f32; 4], [u32; 4])>,
    ) {
        self.prepare_frame(frame, width, height, padding);
        self.draw_prepared(frame.background, target, encoder, placement);
    }

    pub fn set_hovered_link(&mut self, range: Option<crate::pointer::LinkRange>) {
        self.hovered_link = range;
    }

    pub fn prepare_frame(&mut self, frame: &Frame, width: u32, height: u32, padding: f32) {
        self.build(frame, padding);
        if self.atlas.is_full() {
            // Rebuilt from an empty atlas: only the glyphs this frame uses come back.
            self.atlas.clear();
            self.build(frame, padding);
        }
        self.background_items.insert(
            0,
            RectInstance {
                origin: [0.0, 0.0],
                size: [width as f32, height as f32],
                color: color(frame.background, OPAQUE),
            },
        );
        self.push_scrollbar(frame, width as f32, height as f32);
        self.queue.write_buffer(
            &self.viewport,
            0,
            bytemuck::bytes_of(&Viewport {
                size: [width as f32, height as f32],
                pad: [0.0; 2],
            }),
        );
        self.backgrounds
            .upload(&self.device, &self.queue, &self.background_items);
        self.glyphs
            .upload(&self.device, &self.queue, &self.glyph_items);
        self.color_glyphs
            .upload(&self.device, &self.queue, &self.color_glyph_items);
        self.overlays
            .upload(&self.device, &self.queue, &self.overlay_items);
        self.holes
            .upload(&self.device, &self.queue, &self.hole_items);
    }

    pub fn draw_prepared(
        &self,
        background: Rgb,
        target: &wgpu::TextureView,
        encoder: &mut wgpu::CommandEncoder,
        placement: Option<([f32; 4], [u32; 4])>,
    ) {
        {
            let clear = color(background, OPAQUE);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("terminal pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if placement.is_some() {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(wgpu::Color {
                                r: f64::from(clear[0]),
                                g: f64::from(clear[1]),
                                b: f64::from(clear[2]),
                                a: 1.0,
                            })
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if let Some((viewport, clip)) = placement {
                pass.set_viewport(viewport[0], viewport[1], viewport[2], viewport[3], 0.0, 1.0);
                pass.set_scissor_rect(clip[0], clip[1], clip[2], clip[3]);
            }
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_pipeline(&self.rect_pipeline);
            if !self.background_items.is_empty() {
                pass.set_vertex_buffer(0, self.backgrounds.buffer.slice(..));
                pass.draw(0..4, 0..self.background_items.len() as u32);
            }
            if !self.glyph_items.is_empty() {
                pass.set_pipeline(&self.glyph_pipeline);
                pass.set_vertex_buffer(0, self.glyphs.buffer.slice(..));
                pass.draw(0..4, 0..self.glyph_items.len() as u32);
            }
            if !self.color_glyph_items.is_empty() {
                pass.set_pipeline(&self.color_glyph_pipeline);
                pass.set_vertex_buffer(0, self.color_glyphs.buffer.slice(..));
                pass.draw(0..4, 0..self.color_glyph_items.len() as u32);
            }
            if !self.overlay_items.is_empty() {
                pass.set_pipeline(&self.rect_pipeline);
                pass.set_vertex_buffer(0, self.overlays.buffer.slice(..));
                pass.draw(0..4, 0..self.overlay_items.len() as u32);
            }
            if !self.hole_items.is_empty() {
                pass.set_pipeline(&self.cut_pipeline);
                pass.set_vertex_buffer(0, self.holes.buffer.slice(..));
                pass.draw(0..4, 0..self.hole_items.len() as u32);
            }
        }
    }

    /// A slim thumb on the right edge while the viewport is scrolled back.
    fn push_scrollbar(&mut self, frame: &Frame, width: f32, height: f32) {
        let Some(bar) = self
            .scrollbar
            .filter(|bar| !bar.at_bottom() && bar.total > 0)
        else {
            return;
        };
        let Some([left, top, width, height]) =
            scrollbar_thumb(bar, width, height, self.metrics.width)
        else {
            return;
        };
        self.overlay_items.push(RectInstance {
            origin: [left, top],
            size: [width, height],
            color: color(frame.foreground, SCROLLBAR_ALPHA),
        });
    }

    fn build(&mut self, frame: &Frame, padding: f32) {
        self.background_items.clear();
        self.glyph_items.clear();
        self.color_glyph_items.clear();
        self.overlay_items.clear();
        let CellMetrics {
            width: cw,
            height: ch,
            baseline,
        } = self.metrics;
        let line = (self.fonts.px() / 14.0).round().max(1.0);
        let cursor_cell = frame
            .cursor
            .filter(|c| self.cursor_shown && c.x < frame.cols && c.y < frame.rows);
        for y in 0..frame.rows {
            for x in 0..frame.cols {
                let cell = frame.cell(x, y);
                let (mut fg, mut bg) = (cell.fg, cell.bg);
                if cell.flags & style::INVERSE != 0 {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if cell.selected {
                    match self.selection {
                        Some(tint) => bg = blend(bg, tint),
                        None => std::mem::swap(&mut fg, &mut bg),
                    }
                }
                let left = padding + f32::from(x) * cw;
                let top = padding + f32::from(y) * ch;
                let span = if cell.wide { 2.0 } else { 1.0 };
                let block_cursor = self.focused
                    && cursor_cell
                        .is_some_and(|c| c.x == x && c.y == y && c.shape == CursorShape::Block);
                if block_cursor {
                    bg = frame.cursor_color;
                    fg = frame.background;
                }
                if bg != frame.background {
                    self.background_items.push(RectInstance {
                        origin: [left, top],
                        size: [cw * span, ch],
                        color: color(bg, OPAQUE),
                    });
                }
                let alpha = if cell.flags & style::FAINT != 0 {
                    FAINT_ALPHA
                } else {
                    OPAQUE
                };
                if !cell.text.is_empty() && cell.flags & style::INVISIBLE == 0 {
                    let face = Face::of(
                        cell.flags & style::BOLD != 0,
                        cell.flags & style::ITALIC != 0,
                    );
                    if let Some(first) = cell.text.chars().next().filter(|_| !self.shaped_runs) {
                        let (pen, phase) = crate::font::subpixel(left);
                        let key = self.fonts.key_for(face, first);
                        let id = self.fonts.glyph_id(key, first);
                        if let Some(ink) =
                            self.atlas
                                .glyph(&self.queue, &mut self.fonts, key, id, phase)
                        {
                            self.push_glyph(ink, pen, top + baseline, color(fg, alpha));
                        }
                    }
                }
                if cell.flags & style::UNDERLINE_MASK != 0
                    || self.hovered_link.is_some_and(|range| range.contains(x, y))
                {
                    self.overlay_items.push(RectInstance {
                        origin: [left, top + baseline + line],
                        size: [cw * span, line],
                        color: color(fg, alpha),
                    });
                }
                if cell.flags & style::STRIKETHROUGH != 0 {
                    self.overlay_items.push(RectInstance {
                        origin: [left, top + (baseline * 0.62).round()],
                        size: [cw * span, line],
                        color: color(fg, alpha),
                    });
                }
            }
            if self.shaped_runs {
                let cursor = cursor_cell
                    .filter(|c| self.focused && c.y == y && c.shape == CursorShape::Block);
                self.build_runs(frame, y, padding, cursor.map(|c| c.x));
            }
        }
        if let Some(cursor) = cursor_cell {
            let left = padding + f32::from(cursor.x) * cw;
            let top = padding + f32::from(cursor.y) * ch;
            let tint = color(frame.cursor_color, OPAQUE);
            let thick = (line * 2.0).max(2.0);
            let shape = if self.focused {
                cursor.shape
            } else {
                CursorShape::HollowBlock
            };
            let rects: &[([f32; 2], [f32; 2])] = match shape {
                CursorShape::Block => &[],
                CursorShape::Bar => &[([left, top], [thick, ch])],
                CursorShape::Underline => &[([left, top + ch - thick], [cw, thick])],
                CursorShape::HollowBlock => &[
                    ([left, top], [cw, line]),
                    ([left, top + ch - line], [cw, line]),
                    ([left, top], [line, ch]),
                    ([left + cw - line, top], [line, ch]),
                ],
            };
            for &(origin, size) in rects {
                self.overlay_items.push(RectInstance {
                    origin,
                    size,
                    color: tint,
                });
            }
        }
    }

    /// Draws row `y`'s text as the browser dashboard does: cells of one style
    /// form a run shaped as a string, so ligatures join and fallback glyphs
    /// keep their own advance, condensed when the run outgrows its cells.
    /// Block elements are drawn as pixel-snapped rectangles instead.
    fn build_runs(&mut self, frame: &Frame, y: u16, padding: f32, block_cursor: Option<u16>) {
        let CellMetrics {
            width: cw,
            height: ch,
            baseline,
        } = self.metrics;
        let top = padding + f32::from(y) * ch;
        let tinted_selection = self.selection.is_some();
        let text_style = move |cell: &crate::frame::Cell| {
            let mut fg = cell.fg;
            if cell.flags & style::INVERSE != 0 {
                fg = cell.bg;
            }
            if cell.selected && !tinted_selection {
                fg = if cell.flags & style::INVERSE != 0 {
                    cell.fg
                } else {
                    cell.bg
                };
            }
            (
                fg,
                cell.flags & style::BOLD != 0,
                cell.flags & style::ITALIC != 0,
                cell.flags & style::INVISIBLE != 0,
                cell.flags & style::FAINT != 0,
            )
        };
        let mut start = 0u16;
        while start < frame.cols {
            let first = frame.cell(start, y);
            if first.text.is_empty() {
                start += 1;
                continue;
            }
            let style_of = text_style(first);
            let (fg, bold, italic, invisible, faint) = style_of;
            let alpha = if faint { FAINT_ALPHA } else { OPAQUE };
            if let Some(code) = block_element(&first.text) {
                if !invisible {
                    self.push_block(code, padding + f32::from(start) * cw, top, color(fg, alpha));
                }
                start += 1;
                continue;
            }
            let mut end = start + 1;
            let mut text = first.text.clone();
            let mut cells = vec![(0usize, start)];
            let mut previous_wide = first.wide;
            while end < frame.cols {
                let next = frame.cell(end, y);
                if previous_wide && next.text.is_empty() {
                    previous_wide = false;
                    end += 1;
                    continue;
                }
                if next.text.is_empty()
                    || block_element(&next.text).is_some()
                    || text_style(next) != style_of
                {
                    break;
                }
                cells.push((text.len(), end));
                text.push_str(&next.text);
                previous_wide = next.wide;
                end += 1;
            }
            if !invisible && !text.trim().is_empty() {
                let (glyphs, natural) = self.fonts.shape(Face::of(bold, italic), &text);
                let available = f32::from(end - start) * cw;
                let squeeze = if natural > available && natural > 0.0 {
                    available / natural
                } else {
                    1.0
                };
                let origin = padding + f32::from(start) * cw;
                for glyph in glyphs {
                    let column = cells
                        .iter()
                        .rev()
                        .find(|(offset, _)| *offset <= glyph.source)
                        .map_or(start, |(_, column)| *column);
                    let tint = if block_cursor == Some(column) {
                        color(frame.background, OPAQUE)
                    } else {
                        color(fg, alpha)
                    };
                    let (pen, phase) = crate::font::subpixel(origin + glyph.x * squeeze);
                    if let Some(ink) =
                        self.atlas
                            .glyph(&self.queue, &mut self.fonts, glyph.font, glyph.id, phase)
                    {
                        self.push_glyph(ink, pen, top + baseline - glyph.y, tint);
                    }
                }
            }
            start = end;
        }
    }

    fn push_glyph(&mut self, ink: Ink, pen: f32, baseline_y: f32, tint: [f32; 4]) {
        let placed = ink.placed();
        let size = ATLAS_SIZE as f32;
        let instance = GlyphInstance {
            origin: [pen + placed.left as f32, baseline_y - placed.top as f32],
            size: [placed.width as f32, placed.height as f32],
            uv_origin: [placed.x as f32 / size, placed.y as f32 / size],
            uv_size: [placed.width as f32 / size, placed.height as f32 / size],
            color: tint,
        };
        match ink {
            Ink::Mask(_) => self.glyph_items.push(instance),
            Ink::Color(_) => self.color_glyph_items.push(instance),
        }
    }

    /// `fillBlockElement`: U+2580..U+259F as cell-relative rectangles snapped
    /// to whole pixels, shades as translucent fills.
    fn push_block(&mut self, code: u32, left: f32, top: f32, tint: [f32; 4]) {
        const SHADE_FIRST: u32 = 0x2591;
        const SHADE_LAST: u32 = 0x2593;
        const SHADE_LEVELS: f32 = 4.0;
        const UPPER_HALF: u32 = 0x2580;
        const FULL: u32 = 0x2588;
        const LEFT_EIGHTH: u32 = 0x258f;
        const RIGHT_HALF: u32 = 0x2590;
        const UPPER_EIGHTH: u32 = 0x2594;
        const RIGHT_EIGHTH: u32 = 0x2595;
        const QUADRANT_FIRST: u32 = 0x2596;
        const EIGHTHS: f32 = 8.0;
        const QUADRANTS: [&[f32]; 10] = [
            &[0.0, 1.0],
            &[1.0, 1.0],
            &[0.0, 0.0],
            &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            &[0.0, 0.0, 1.0, 1.0],
            &[0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
            &[0.0, 0.0, 1.0, 0.0, 1.0, 1.0],
            &[1.0, 0.0],
            &[1.0, 0.0, 0.0, 1.0],
            &[1.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        ];
        let CellMetrics {
            width: cw,
            height: ch,
            ..
        } = self.metrics;
        let mut rects: Vec<(f32, f32, f32, f32, f32)> = Vec::new();
        if (SHADE_FIRST..=SHADE_LAST).contains(&code) {
            rects.push((
                0.0,
                0.0,
                1.0,
                1.0,
                (code - SHADE_FIRST + 1) as f32 / SHADE_LEVELS,
            ));
        } else if code == UPPER_HALF {
            rects.push((0.0, 0.0, 1.0, 0.5, 1.0));
        } else if code <= FULL {
            let height = (code - UPPER_HALF) as f32 / EIGHTHS;
            rects.push((0.0, 1.0 - height, 1.0, height, 1.0));
        } else if code <= LEFT_EIGHTH {
            rects.push((0.0, 0.0, (RIGHT_HALF - code) as f32 / EIGHTHS, 1.0, 1.0));
        } else if code == RIGHT_HALF {
            rects.push((0.5, 0.0, 0.5, 1.0, 1.0));
        } else if code == UPPER_EIGHTH {
            rects.push((0.0, 0.0, 1.0, 1.0 / EIGHTHS, 1.0));
        } else if code == RIGHT_EIGHTH {
            rects.push((1.0 - 1.0 / EIGHTHS, 0.0, 1.0 / EIGHTHS, 1.0, 1.0));
        } else if let Some(quadrants) = QUADRANTS.get((code - QUADRANT_FIRST) as usize) {
            for pair in quadrants.chunks(2) {
                rects.push((pair[0] / 2.0, pair[1] / 2.0, 0.5, 0.5, 1.0));
            }
        }
        for (x, y, width, height, coverage) in rects {
            let x1 = (left + x * cw).round();
            let y1 = (top + y * ch).round();
            let x2 = (left + (x + width) * cw).round();
            let y2 = (top + (y + height) * ch).round();
            self.background_items.push(RectInstance {
                origin: [x1, y1],
                size: [x2 - x1, y2 - y1],
                color: [tint[0], tint[1], tint[2], tint[3] * coverage],
            });
        }
    }

    /// Draws text the way the browser dashboard's canvas does: shaped runs
    /// rather than one glyph per cell.
    pub fn set_shaped_runs(&mut self, shaped: bool) {
        self.shaped_runs = shaped;
    }

    /// Recreates the bind group after the atlas texture changes.
    pub fn rebind(&mut self) {
        self.bind_group = Self::bind(
            &self.device,
            &self.bind_layout,
            &self.viewport,
            &self.atlas,
            &self.sampler,
        );
    }
}

fn vertex_layout(layout: wgpu::VertexBufferLayout<'_>) -> wgpu::VertexBufferLayout<'_> {
    layout
}
