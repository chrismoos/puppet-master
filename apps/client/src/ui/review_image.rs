use super::{
    design, forms,
    shell::txt,
    state::{Action, Request},
};
use crate::{App, Message};
use iced::{
    widget::{column, container, row, scrollable, slider},
    Element, Fill, Task,
};
use serde_json::Value;
use std::sync::Arc;

const MAX_IMAGE_SIDE: u32 = 16_384;
const MAX_DECODE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_DISPLAY_HEIGHT: f32 = 480.0;
const IMAGE_PADDING: f32 = 16.0;
const MIN_PANE_HEIGHT: f32 = 120.0;
const STACKED_VIEWPORT_WIDTH: f32 = 768.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Old,
    New,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    TwoUp,
    Swipe,
    After,
    Before,
}
#[derive(Debug)]
pub struct Decoded {
    pub width: u32,
    pub height: u32,
    pub handle: iced::widget::image::Handle,
}
#[derive(Default)]
pub struct ImageState {
    pub busy: bool,
    pub image: Option<Arc<Decoded>>,
    pub error: String,
    pub missing: bool,
}
#[derive(Default)]
pub struct Comparison {
    pub old: ImageState,
    pub new: ImageState,
    pub mode: Mode,
    pub swipe: f32,
}
impl Comparison {
    fn side_mut(&mut self, side: Side) -> &mut ImageState {
        match side {
            Side::Old => &mut self.old,
            Side::New => &mut self.new,
        }
    }
    fn both(&self) -> bool {
        self.old.image.is_some() && self.new.image.is_some()
    }
    fn added(&self, diff: &super::review_diff::Diff) -> bool {
        diff.new_file || (!diff.deleted_file && self.old.missing && self.new.image.is_some())
    }
}
#[derive(Debug, Clone)]
pub enum Edit {
    Mode(Mode),
    Swipe(f32),
    Loaded {
        epoch: u64,
        review: u64,
        generation: u64,
        side: Side,
        result: Result<Arc<Decoded>, String>,
    },
}
pub fn is_image(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, extension)| {
        [
            "png", "jpg", "jpeg", "gif", "webp", "ico", "bmp", "avif", "svg",
        ]
        .contains(&extension.to_ascii_lowercase().as_str())
    })
}
impl App {
    pub fn load_review_images(&mut self) {
        let reader = &self.ui.review;
        let Some(review) = reader.id.filter(|_| is_image(&reader.file)) else {
            return;
        };
        let generation = reader.generation;
        let path = reader.file.clone();
        let view = reader.detail["viewer"]["view"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        self.ui.review.image.swipe = 50.0;
        for side in [Side::Old, Side::New] {
            let mut query = url::form_urlencoded::Serializer::new(String::new());
            query
                .append_pair("file", &path)
                .append_pair("view", &view)
                .append_pair(
                    "side",
                    match side {
                        Side::Old => "old",
                        Side::New => "new",
                    },
                );
            self.ui.review.image.side_mut(side).busy = true;
            self.api(
                Request::ReviewImage(review, generation, side),
                "GET",
                &format!("api/reviews/{review}/file?{}", query.finish()),
                None,
            );
        }
    }
    pub fn review_image_api(
        &mut self,
        id: u64,
        result: &Result<Arc<Value>, crate::http_error::Failure>,
    ) -> Task<Message> {
        let Some(Request::ReviewImage(review, generation, side)) =
            self.ui.requests.get(&id).cloned()
        else {
            return Task::none();
        };
        self.ui.requests.remove(&id);
        if self.ui.review.id != Some(review) || self.ui.review.generation != generation {
            return Task::none();
        }
        match result {
            Err(error) => {
                let state = self.ui.review.image.side_mut(side);
                state.busy = false;
                state.missing = error.status == Some(404);
                state.error = error.to_string();
                Task::none()
            }
            Ok(response) => {
                let response = Arc::clone(response);
                let epoch = self
                    .backend
                    .epoch
                    .load(std::sync::atomic::Ordering::Relaxed);
                Task::perform(decode(response), move |result| {
                    Message::Ui(Action::ReviewImage(Edit::Loaded {
                        epoch,
                        review,
                        generation,
                        side,
                        result,
                    }))
                })
            }
        }
    }
    pub fn review_image_edit(&mut self, edit: Edit) {
        match edit {
            Edit::Mode(mode) => self.ui.review.image.mode = mode,
            Edit::Swipe(position) => self.ui.review.image.swipe = position.clamp(0.0, 100.0),
            Edit::Loaded {
                epoch,
                review,
                generation,
                side,
                result,
            } => {
                if epoch
                    != self
                        .backend
                        .epoch
                        .load(std::sync::atomic::Ordering::Relaxed)
                    || self.ui.review.id != Some(review)
                    || self.ui.review.generation != generation
                {
                    return;
                }
                let state = self.ui.review.image.side_mut(side);
                state.busy = false;
                state.missing = false;
                match result {
                    Ok(image) => {
                        state.image = Some(image);
                        state.error.clear();
                    }
                    Err(error) => {
                        state.image = None;
                        state.error = error;
                    }
                }
            }
        }
    }
}
#[cfg(not(target_arch = "wasm32"))]
async fn decode(response: Arc<Value>) -> Result<Arc<Decoded>, String> {
    tokio::task::spawn_blocking(move || decode_native(&response).map(Arc::new))
        .await
        .map_err(|_| "Image decoding stopped.".to_owned())?
}
#[cfg(not(target_arch = "wasm32"))]
fn decode_native(response: &Value) -> Result<Decoded, String> {
    use base64::Engine;
    use image::{DynamicImage, ImageDecoder, ImageReader};
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(
            response["bytes"]
                .as_str()
                .ok_or("The controller did not return image content.")?,
        )
        .map_err(|_| "Invalid image content.")?;
    let reader = ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let pixels = if response["content_type"]
        .as_str()
        .is_some_and(|kind| kind.starts_with("image/svg+xml"))
        || reader.format().is_none()
    {
        let mut options = resvg::usvg::Options::default();
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        options.fontdb_mut().load_system_fonts();
        let tree = resvg::usvg::Tree::from_data(&bytes, &options)
            .map_err(|e| format!("Could not decode image: {e}"))?;
        let size = tree.size().to_int_size();
        check_dimensions(size.width(), size.height())?;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(size.width(), size.height())
            .ok_or("Could not allocate image pixels.")?;
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::identity(),
            &mut pixmap.as_mut(),
        );
        let straight: Vec<u8> = pixmap
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let c = pixel.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect();
        image::RgbaImage::from_raw(size.width(), size.height(), straight)
            .ok_or("Could not read image pixels.")?
    } else {
        let mut reader = reader;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_IMAGE_SIDE);
        limits.max_image_height = Some(MAX_IMAGE_SIDE);
        limits.max_alloc = Some(MAX_DECODE_BYTES);
        reader.limits(limits);
        let mut decoder = reader
            .into_decoder()
            .map_err(|e| format!("Could not decode image: {e}"))?;
        let (width, height) = decoder.dimensions();
        check_dimensions(width, height)?;
        let orientation = decoder.orientation().map_err(|e| e.to_string())?;
        let mut image = DynamicImage::from_decoder(decoder)
            .map_err(|e| format!("Could not decode image: {e}"))?;
        image.apply_orientation(orientation);
        image.into_rgba8()
    };
    let (width, height) = pixels.dimensions();
    check_dimensions(width, height)?;
    Ok(Decoded {
        width,
        height,
        handle: iced::widget::image::Handle::from_rgba(width, height, pixels.into_raw()),
    })
}
fn check_dimensions(width: u32, height: u32) -> Result<(), String> {
    if width == 0
        || height == 0
        || width > MAX_IMAGE_SIDE
        || height > MAX_IMAGE_SIDE
        || u64::from(width) * u64::from(height) * 4 > MAX_DECODE_BYTES
    {
        Err("Image exceeds the 16384-pixel side or 128 MB decoded-image limit.".into())
    } else {
        Ok(())
    }
}
#[cfg(target_arch = "wasm32")]
async fn decode(response: Arc<Value>) -> Result<Arc<Decoded>, String> {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace=pmClient,catch)]
        async fn decodeReviewImage(bytes: String, content_type: String)
            -> Result<JsValue, JsValue>;
    }
    #[derive(serde::Deserialize)]
    struct Pixels {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    }
    let value = decodeReviewImage(
        response["bytes"]
            .as_str()
            .ok_or("Missing image content.")?
            .into(),
        response["content_type"].as_str().unwrap_or_default().into(),
    )
    .await
    .map_err(|error| {
        js_sys::Reflect::get(&error, &"message".into())
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_else(|| "Could not decode image.".into())
    })?;
    let pixels: Pixels = serde_wasm_bindgen::from_value(value).map_err(|e| e.to_string())?;
    check_dimensions(pixels.width, pixels.height)?;
    if pixels.pixels.len() as u64 != u64::from(pixels.width) * u64::from(pixels.height) * 4 {
        return Err("Invalid decoded image length.".into());
    }
    Ok(Arc::new(Decoded {
        width: pixels.width,
        height: pixels.height,
        handle: iced::widget::image::Handle::from_rgba(pixels.width, pixels.height, pixels.pixels),
    }))
}
fn dimensions(image: &ImageState) -> String {
    image
        .image
        .as_ref()
        .map(|image| format!("{} × {} px", image.width, image.height))
        .unwrap_or_else(|| {
            if image.busy {
                "loading…".into()
            } else {
                "unavailable".into()
            }
        })
}
pub fn view(app: &App) -> Element<'_, Message> {
    let d = app.ui.design;
    let reader = &app.ui.review;
    let comparison = &reader.image;
    let toolbar =
        iced::widget::responsive(move |size| toolbar(app, size.width)).height(iced::Length::Shrink);
    let display: Element<'_, Message> = if reader.diff.deleted_file {
        pane(app, "Deleted image", &comparison.old)
    } else if comparison.added(&reader.diff) {
        pane(app, "New image", &comparison.new)
    } else {
        match comparison.mode {
            Mode::TwoUp if app.ui.viewport.width <= STACKED_VIEWPORT_WIDTH => column![
                pane(app, "Before", &comparison.old),
                pane(app, "After", &comparison.new)
            ]
            .spacing(16)
            .into(),
            Mode::TwoUp => row![
                pane(app, "Before", &comparison.old),
                pane(app, "After", &comparison.new)
            ]
            .spacing(16)
            .into(),
            Mode::Before => pane(app, "Before", &comparison.old),
            Mode::After => pane(app, "After", &comparison.new),
            Mode::Swipe => {
                let image = ImagePane {
                    old: comparison.old.image.clone(),
                    new: comparison.new.image.clone(),
                    swipe: Some(comparison.swipe),
                    design: d,
                };
                column![
                    Element::new(image),
                    row![
                        txt(d, "Before", 11.0),
                        slider(0.0..=100.0, comparison.swipe, |v| Message::Ui(
                            Action::ReviewImage(Edit::Swipe(v))
                        )),
                        txt(d, "After", 11.0)
                    ]
                    .spacing(12)
                    .align_y(iced::Center)
                ]
                .spacing(10)
                .into()
            }
        }
    };
    super::scroll_fade::fade(
        &app.ui.scroll_fade,
        "review-image",
        scrollable(
            container(column![toolbar, display].spacing(12))
                .padding([12, 16])
                .width(Fill),
        ),
    )
    .height(Fill)
    .into()
}
fn toolbar(app: &App, width: f32) -> Element<'_, Message> {
    let d = app.ui.design;
    let reader = &app.ui.review;
    let comparison = &reader.image;
    let mut toolbar = row![].spacing(2).align_y(iced::Center);
    if comparison.both() {
        for (mode, label) in [
            (Mode::TwoUp, "2-Up"),
            (Mode::Swipe, "Swipe"),
            (Mode::After, "After"),
            (Mode::Before, "Before"),
        ] {
            toolbar = toolbar.push(
                super::controls::button(txt(d, label, 11.5))
                    .padding([3, 8])
                    .style(move |_, status| iced::widget::button::Style {
                        background: (mode == comparison.mode).then(|| d.color("panel").into()),
                        text_color: d.color(
                            if mode == comparison.mode
                                || status == iced::widget::button::Status::Hovered
                            {
                                "text"
                            } else {
                                "slate"
                            },
                        ),
                        border: iced::Border {
                            radius: 4.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .on_press(Message::Ui(Action::ReviewImage(Edit::Mode(mode)))),
            );
        }
    } else {
        toolbar = toolbar.push(
            txt(
                d,
                if reader.diff.deleted_file {
                    "Deleted"
                } else if comparison.added(&reader.diff) {
                    "Added"
                } else {
                    "Modified"
                },
                11.0,
            )
            .color(d.color(if reader.diff.deleted_file {
                "red"
            } else if comparison.added(&reader.diff) {
                "green"
            } else {
                "slate"
            })),
        );
    }
    let meta = match (&comparison.old.image, &comparison.new.image) {
        (Some(old), Some(new)) if (old.width, old.height) != (new.width, new.height) => format!(
            "{} × {} → {} × {} px",
            old.width, old.height, new.width, new.height
        ),
        (_, Some(_)) => dimensions(&comparison.new),
        _ => dimensions(&comparison.old),
    };
    let finished = reader.detail["review"]["state"].as_str() == Some("finished");
    let meta = row![
        txt(d, meta, 11.0).color(d.color("slate")),
        forms::action(
            app,
            "Comment on image",
            Action::ReviewComment(super::review_comments::Edit::Begin),
            finished || reader.busy || app.review_composer_open(reader.id.unwrap_or_default())
        )
    ]
    .spacing(12)
    .align_y(iced::Center)
    .wrap();
    let modes: Element<'_, Message> = if comparison.both() {
        container(toolbar)
            .padding(2)
            .style(move |_| container::Style {
                background: Some(d.color("panel-2").into()),
                border: iced::Border {
                    color: d.color("line"),
                    width: 1.0,
                    radius: 6.into(),
                },
                ..Default::default()
            })
            .into()
    } else {
        toolbar.into()
    };
    if width < 600.0 {
        column![modes, meta].spacing(12).into()
    } else {
        row![modes, iced::widget::space::horizontal(), meta]
            .spacing(12)
            .align_y(iced::Center)
            .into()
    }
}

fn pane<'a>(app: &App, title: &'a str, state: &'a ImageState) -> Element<'a, Message> {
    let d = app.ui.design;
    let mut body = column![row![
        txt(d, title, 12.0).color(d.color("slate")),
        iced::widget::space::horizontal(),
        txt(d, dimensions(state), 11.0).color(d.color("muted"))
    ]
    .align_y(iced::Center)]
    .spacing(6)
    .width(Fill);
    if let Some(image) = &state.image {
        body = body.push(Element::new(ImagePane {
            old: Some(Arc::clone(image)),
            new: None,
            swipe: None,
            design: d,
        }));
    } else {
        body = body.push(
            container(
                txt(
                    d,
                    if state.busy {
                        "Loading image…"
                    } else {
                        &state.error
                    },
                    12.0,
                )
                .color(d.color(if state.busy { "muted" } else { "red" })),
            )
            .padding(16)
            .height(MIN_PANE_HEIGHT)
            .width(Fill),
        );
    }
    body.into()
}

struct ImagePane {
    old: Option<Arc<Decoded>>,
    new: Option<Arc<Decoded>>,
    swipe: Option<f32>,
    design: design::Design,
}
fn fitted(image: &Decoded, bounds: iced::Rectangle) -> iced::Rectangle {
    let available_width = (bounds.width - IMAGE_PADDING * 2.0).max(0.0);
    let available_height = (bounds.height - IMAGE_PADDING * 2.0)
        .max(0.0)
        .min(MAX_DISPLAY_HEIGHT);
    let scale = (available_width / image.width as f32)
        .min(available_height / image.height as f32)
        .min(1.0);
    let width = image.width as f32 * scale;
    let height = image.height as f32 * scale;
    iced::Rectangle {
        x: bounds.center_x() - width / 2.0,
        y: bounds.center_y() - height / 2.0,
        width,
        height,
    }
}
fn fitted_overlay(image: &Decoded, bounds: iced::Rectangle) -> iced::Rectangle {
    let scale = (bounds.width / image.width as f32)
        .min(MAX_DISPLAY_HEIGHT / image.height as f32)
        .min(1.0);
    let width = image.width as f32 * scale;
    let height = image.height as f32 * scale;
    iced::Rectangle {
        x: bounds.center_x() - width / 2.0,
        y: bounds.center_y() - height / 2.0,
        width,
        height,
    }
}
fn solid(color: iced::Color) -> iced::widget::image::Handle {
    use std::sync::{Mutex, OnceLock};
    type Cache = Vec<([u8; 4], iced::widget::image::Handle)>;
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let rgba = [
        (color.r * 255.0).round() as u8,
        (color.g * 255.0).round() as u8,
        (color.b * 255.0).round() as u8,
        (color.a * 255.0).round() as u8,
    ];
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap();
    if let Some((_, handle)) = cache.iter().find(|(key, _)| *key == rgba) {
        return handle.clone();
    }
    let handle = iced::widget::image::Handle::from_rgba(1, 1, rgba.to_vec());
    cache.push((rgba, handle.clone()));
    handle
}
impl iced::advanced::Widget<Message, iced::Theme, iced::Renderer> for ImagePane {
    fn size(&self) -> iced::Size<iced::Length> {
        iced::Size::new(iced::Length::Fill, iced::Length::Shrink)
    }
    fn layout(
        &mut self,
        _tree: &mut iced::advanced::widget::Tree,
        _renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) -> iced::advanced::layout::Node {
        let width = limits.max().width;
        let height = self
            .old
            .as_ref()
            .or(self.new.as_ref())
            .map(|image| {
                ((width - IMAGE_PADDING * 2.0).max(0.0) / image.width as f32).min(1.0)
                    * image.height as f32
            })
            .unwrap_or_default()
            .min(MAX_DISPLAY_HEIGHT)
            + IMAGE_PADDING * 2.0;
        iced::advanced::layout::Node::new(limits.resolve(
            iced::Length::Fill,
            iced::Length::Shrink,
            iced::Size::new(width, height.max(MIN_PANE_HEIGHT)),
        ))
    }
    fn draw(
        &self,
        _tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout<'_>,
        _cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        use iced::advanced::{image::Renderer as _, Renderer as _};
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        renderer.fill_quad(
            iced::advanced::renderer::Quad {
                bounds,
                border: iced::Border {
                    color: self.design.color("line"),
                    width: 1.0,
                    radius: 4.into(),
                },
                ..Default::default()
            },
            self.design.color("panel-2"),
        );
        let checker = checker(self.design);
        let checker_clip = bounds.shrink(1.0).intersection(&clip).unwrap_or(clip);
        let tile_size = 64.0;
        let mut y = bounds.y;
        while y < bounds.y + bounds.height {
            let mut x = bounds.x;
            while x < bounds.x + bounds.width {
                renderer.draw_image(
                    iced::advanced::image::Image {
                        handle: checker.clone(),
                        filter_method: iced::advanced::image::FilterMethod::Nearest,
                        rotation: iced::Radians(0.0),
                        opacity: 1.0,
                        snap: true,
                        border_radius: 0.into(),
                    },
                    iced::Rectangle {
                        x,
                        y,
                        width: tile_size,
                        height: tile_size,
                    },
                    checker_clip,
                );
                x += tile_size;
            }
            y += tile_size;
        }
        let draw = |renderer: &mut iced::Renderer,
                    image: &Decoded,
                    clip: iced::Rectangle,
                    overlay: bool| {
            renderer.draw_image(
                iced::advanced::image::Image {
                    handle: image.handle.clone(),
                    filter_method: iced::advanced::image::FilterMethod::Linear,
                    rotation: iced::Radians(0.0),
                    opacity: 1.0,
                    snap: true,
                    border_radius: 0.into(),
                },
                if overlay {
                    fitted_overlay(image, bounds)
                } else {
                    fitted(image, bounds)
                },
                clip,
            );
        };
        if let Some(old) = &self.old {
            draw(renderer, old, clip, false);
        }
        if let Some(new) = &self.new {
            let position = self.swipe.unwrap_or(100.0) / 100.0;
            let over = iced::Rectangle {
                width: bounds.width * position,
                ..bounds
            };
            if let Some(over) = clip.intersection(&over) {
                draw(renderer, new, over, true);
            }
            let divider = iced::Rectangle {
                x: bounds.x + bounds.width * position - 1.0,
                y: bounds.y,
                width: 2.0,
                height: bounds.height,
            };
            if let Some(divider) = divider.intersection(&clip) {
                renderer.draw_image(
                    iced::advanced::image::Image {
                        handle: solid(self.design.color("blue")),
                        filter_method: iced::advanced::image::FilterMethod::Nearest,
                        rotation: iced::Radians(0.0),
                        opacity: 1.0,
                        snap: true,
                        border_radius: 0.into(),
                    },
                    divider,
                    clip,
                );
            }
        }
    }
}
fn checker(d: design::Design) -> iced::widget::image::Handle {
    use std::sync::{Mutex, OnceLock};
    type Cache = Vec<([u8; 8], iced::widget::image::Handle)>;
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let bytes = |color: iced::Color| {
        [
            (color.r * 255.0).round() as u8,
            (color.g * 255.0).round() as u8,
            (color.b * 255.0).round() as u8,
            255,
        ]
    };
    let a = bytes(d.color("panel-2"));
    let b = bytes(d.color("line-soft"));
    let key = [a[0], a[1], a[2], a[3], b[0], b[1], b[2], b[3]];
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap();
    if let Some((_, handle)) = cache.iter().find(|(colors, _)| *colors == key) {
        return handle.clone();
    }
    let pixels: Vec<u8> = (0..64)
        .flat_map(|y| (0..64).flat_map(move |x| if (x / 8 + y / 8) % 2 == 0 { a } else { b }))
        .collect();
    let handle = iced::widget::image::Handle::from_rgba(64, 64, pixels);
    cache.push((key, handle.clone()));
    handle
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use serde_json::json;
    fn fixture() -> Arc<Decoded> {
        Arc::new(Decoded {
            width: 2,
            height: 1,
            handle: iced::widget::image::Handle::from_rgba(2, 1, vec![255, 0, 0, 255, 0, 0, 0, 0]),
        })
    }
    #[test]
    fn stale_decodes_and_missing_sides_do_not_replace_another_file() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(4);
        app.ui.review.generation = 8;
        let epoch = app.backend.epoch.load(std::sync::atomic::Ordering::Relaxed);
        app.review_image_edit(Edit::Loaded {
            epoch,
            review: 4,
            generation: 7,
            side: Side::New,
            result: Ok(fixture()),
        });
        assert!(app.ui.review.image.new.image.is_none());
        app.review_image_edit(Edit::Loaded {
            epoch: epoch.wrapping_add(1),
            review: 4,
            generation: 8,
            side: Side::New,
            result: Ok(fixture()),
        });
        assert!(app.ui.review.image.new.image.is_none());
        app.review_image_edit(Edit::Loaded {
            epoch,
            review: 4,
            generation: 8,
            side: Side::New,
            result: Ok(fixture()),
        });
        assert!(app.ui.review.image.new.image.is_some());
        assert!(!app.ui.review.image.both());
        app.ui
            .requests
            .insert(20, Request::ReviewImage(4, 8, Side::Old));
        let _ = app.review_image_api(
            20,
            &Err(crate::http_error::Failure::response(
                503,
                &json!({"error":"Unavailable"}),
            )),
        );
        assert!(!app.ui.review.image.added(&app.ui.review.diff));
        app.ui
            .requests
            .insert(21, Request::ReviewImage(4, 8, Side::Old));
        let _ = app.review_image_api(
            21,
            &Err(crate::http_error::Failure::response(
                404,
                &json!({"error":"Missing"}),
            )),
        );
        assert!(app.ui.review.image.added(&app.ui.review.diff));
        app.ui.review.diff.deleted_file = true;
        assert!(!app.ui.review.image.added(&app.ui.review.diff));
        app.review_image_edit(Edit::Swipe(-5.0));
        assert_eq!(app.ui.review.image.swipe, 0.0);
        app.review_image_edit(Edit::Swipe(105.0));
        assert_eq!(app.ui.review.image.swipe, 100.0);
    }
    #[test]
    fn image_fit_preserves_aspect_and_does_not_upscale() {
        let image = fixture();
        let bounds = iced::Rectangle {
            x: 30.0,
            y: 40.0,
            width: 320.0,
            height: 120.0,
        };
        let fit = fitted(&image, bounds);
        assert_eq!((fit.width, fit.height), (2.0, 1.0));
        assert_eq!(fit.center(), bounds.center());
        let large = Decoded {
            width: 2000,
            height: 1000,
            handle: image.handle.clone(),
        };
        let fit = fitted(&large, bounds);
        assert_eq!((fit.width, fit.height), (176.0, 88.0));
        let overlay = fitted_overlay(&large, bounds);
        assert_eq!((overlay.width, overlay.height), (320.0, 160.0));
        assert_eq!(overlay.center(), bounds.center());
        assert!(is_image("SCREENSHOT.PNG"));
        assert!(!is_image("picture.png.txt"));
        assert!(check_dimensions(MAX_IMAGE_SIDE, MAX_IMAGE_SIDE).is_err());
        assert!(check_dimensions(0, 1).is_err());
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn raster_and_svg_decode_preserve_dimensions_and_alpha() {
        let rgba = image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 0, 0, 0]).unwrap();
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(rgba)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let response = json!({"bytes":base64::engine::general_purpose::STANDARD.encode(bytes.into_inner()),"content_type":"image/png"});
        let decoded = decode_native(&response).unwrap();
        assert_eq!((decoded.width, decoded.height), (2, 1));
        let iced::widget::image::Handle::Rgba { pixels, .. } = decoded.handle else {
            panic!()
        };
        assert_eq!(pixels.as_ref(), &[255, 0, 0, 255, 0, 0, 0, 0]);
        let svg = include_bytes!("../../../../web/public/brand/puppet-master-app-icon.svg");
        let response = json!({"bytes":base64::engine::general_purpose::STANDARD.encode(svg),"content_type":"image/svg+xml"});
        let decoded = decode_native(&response).unwrap();
        assert_eq!((decoded.width, decoded.height), (512, 512));
        let iced::widget::image::Handle::Rgba { pixels, .. } = decoded.handle else {
            panic!()
        };
        assert!(pixels.as_ref().chunks_exact(4).any(|pixel| pixel[3] == 0));
        assert!(pixels.as_ref().chunks_exact(4).any(|pixel| pixel[3] == 255));
    }
}
