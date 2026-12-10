use super::{catalog::Edit, state::Action};
use crate::{App, Message};

impl App {
    pub fn upload_bucket_icon(&mut self) -> iced::Task<Message> {
        if self.ui.catalog.busy()
            || !self
                .ui
                .catalog
                .editor
                .as_ref()
                .is_some_and(|e| e.entity.bucket())
        {
            return iced::Task::none();
        }
        self.ui.catalog.icon_version += 1;
        let version = self.ui.catalog.icon_version;
        let epoch = self
            .backend
            .epoch
            .load(std::sync::atomic::Ordering::Relaxed);
        self.ui.catalog.icon_loading = true;
        self.ui.catalog.icon_error.clear();
        iced::Task::perform(choose_image(), move |result| {
            Message::Ui(Action::Catalog(Edit::IconLoaded(epoch, version, result)))
        })
    }
}

#[cfg(target_arch = "wasm32")]
async fn choose_image() -> Result<Option<String>, String> {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace=pmClient,catch)]
        async fn chooseBucketImage() -> Result<JsValue, JsValue>;
    }
    chooseBucketImage()
        .await
        .map(|value| value.as_string())
        .map_err(|error| {
            js_sys::Reflect::get(&error, &JsValue::from_str("message"))
                .ok()
                .and_then(|v| v.as_string())
                .unwrap_or_else(|| "Could not read that image.".into())
        })
}

#[cfg(not(target_arch = "wasm32"))]
async fn choose_image() -> Result<Option<String>, String> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Rail icon")
        .add_filter("Images", &["png", "jpg", "jpeg", "webp", "gif", "svg"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let path = file.path().to_owned();
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err("Choose an image smaller than 16 MB.".into());
        }
        normalize(&bytes).map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(not(target_arch = "wasm32"))]
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
#[cfg(not(target_arch = "wasm32"))]
const MAX_IMAGE_SIDE: u32 = 8192;
#[cfg(not(target_arch = "wasm32"))]
const MAX_DECODE_BYTES: u64 = 64 * 1024 * 1024;
#[cfg(not(target_arch = "wasm32"))]
const ICON_PIXELS: u32 = 68;

#[cfg(not(target_arch = "wasm32"))]
fn normalize(bytes: &[u8]) -> Result<String, String> {
    use base64::Engine;
    use image::{DynamicImage, ImageDecoder, ImageReader};
    let reader = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let image = if reader.format().is_some() {
        let mut reader = reader;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_IMAGE_SIDE);
        limits.max_image_height = Some(MAX_IMAGE_SIDE);
        limits.max_alloc = Some(MAX_DECODE_BYTES);
        reader.limits(limits);
        let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
        let orientation = decoder.orientation().map_err(|e| e.to_string())?;
        let mut image = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
        image.apply_orientation(orientation);
        image.resize_to_fill(
            ICON_PIXELS,
            ICON_PIXELS,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        let mut options = resvg::usvg::Options::default();
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        options.fontdb_mut().load_system_fonts();
        let tree = resvg::usvg::Tree::from_data(bytes, &options)
            .map_err(|e| format!("Could not read that image: {e}"))?;
        let size = tree.size();
        if size.width() > MAX_IMAGE_SIDE as f32 || size.height() > MAX_IMAGE_SIDE as f32 {
            return Err("Choose an image no larger than 8192 pixels per side.".into());
        }
        let scale = ICON_PIXELS as f32 / size.width().min(size.height());
        let transform = resvg::tiny_skia::Transform::from_row(
            scale,
            0.0,
            0.0,
            scale,
            (ICON_PIXELS as f32 - size.width() * scale) / 2.0,
            (ICON_PIXELS as f32 - size.height() * scale) / 2.0,
        );
        let mut pixels = resvg::tiny_skia::Pixmap::new(ICON_PIXELS, ICON_PIXELS)
            .ok_or("Could not allocate the icon image.")?;
        resvg::render(&tree, transform, &mut pixels.as_mut());
        let straight: Vec<u8> = pixels
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let color = pixel.demultiply();
                [color.red(), color.green(), color.blue(), color.alpha()]
            })
            .collect();
        DynamicImage::ImageRgba8(
            image::RgbaImage::from_raw(ICON_PIXELS, ICON_PIXELS, straight)
                .ok_or("Could not decode the icon image.")?,
        )
    };
    let mut encoded = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut encoded, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(encoded.into_inner())
    ))
}

pub fn editor<'a>(app: &'a App, e: &'a super::catalog::Editor) -> iced::Element<'a, Message> {
    use super::{catalog::Field, controls::button, design, shell::txt};
    use iced::{
        widget::{column, container, image, row},
        Border, Fill,
    };
    let d = app.ui.design;
    let letters = super::buckets::monogram(&e.name);
    let label = e
        .icon
        .text
        .as_ref()
        .filter(|s| !s.is_empty())
        .unwrap_or(&letters);
    let face: iced::Element<'a, Message> = if let Some(handle) = e.icon_preview.clone() {
        image(handle)
            .width(Fill)
            .height(Fill)
            .content_fit(iced::ContentFit::Cover)
            .border_radius((d.px("radius-card") - 1.0).max(0.0))
            .into()
    } else {
        container(
            txt(
                d,
                label.clone(),
                if label.chars().count() >= 3 {
                    11.0
                } else {
                    16.0
                },
            )
            .font(iced::Font {
                weight: iced::font::Weight::Bold,
                ..d.font()
            }),
        )
        .center(Fill)
        .into()
    };
    let color = e
        .icon
        .color
        .as_deref()
        .and_then(|c| design::parse_color(c, true));
    let has_image = e.icon_preview.is_some();
    let preview = container(face)
        .width(38)
        .height(38)
        .style(move |_| container::Style {
            background: (!has_image).then(|| {
                color
                    .map(|c| super::buckets::mix(c, d.color("panel-2"), 0.28))
                    .unwrap_or(d.color("panel-2"))
                    .into()
            }),
            text_color: Some(d.color(if color.is_some() { "bright" } else { "muted" })),
            border: Border {
                width: 1.0,
                radius: d.px("radius-card").into(),
                color: if has_image {
                    iced::Color::TRANSPARENT
                } else {
                    color
                        .map(|c| super::buckets::mix(c, d.color("line"), 0.70))
                        .unwrap_or(d.color("line"))
                },
            },
            ..Default::default()
        });
    let edit = |field, value| Message::Ui(Action::Catalog(Edit::Field(field, value)));
    let mut letters_input = super::controls::input(&letters, e.icon.text.as_deref().unwrap_or(""))
        .font(d.font())
        .size(d.px("base-font-size"))
        .padding(d.control_padding())
        .style(design::input)
        .width(120);
    if e.icon.image.is_none() {
        letters_input =
            letters_input.on_input(move |value| edit(Field::IconText, truncate_letters(&value)));
    }
    let color_input = super::controls::input("#4da3ff", e.icon.color.as_deref().unwrap_or(""))
        .font(d.font())
        .size(12)
        .padding([3, 5])
        .width(100)
        .style(design::input)
        .on_input(move |value| edit(Field::IconColor, value));
    let link = |label: &'static str, field| {
        button(txt(d, label, 11.0))
            .padding(0)
            .style(design::quiet)
            .on_press_maybe((!app.ui.catalog.busy()).then(|| edit(field, String::new())))
    };
    let mut color_row = row![color_input].spacing(8).align_y(iced::Center);
    if e.icon.color.is_some() {
        color_row = color_row.push(link("use default", Field::IconColor));
    } else {
        color_row = color_row.push(txt(d, "default", 11.0).color(d.color("muted")));
    }
    let mut image_row = row![button(txt(
        d,
        if app.ui.catalog.icon_loading {
            "Reading…"
        } else if e.icon.image.is_some() {
            "Replace…"
        } else {
            "Upload…"
        },
        12.0
    ))
    .padding(d.control_padding())
    .style(design::control)
    .on_press_maybe(
        (!app.ui.catalog.busy()).then(|| Message::Ui(Action::Catalog(Edit::UploadIcon)))
    )]
    .spacing(8)
    .align_y(iced::Center);
    if e.icon.image.is_some() {
        image_row = image_row.push(link("remove", Field::IconImage));
    }
    let fields = column![
        column![
            txt(d, "Letters or emoji", 11.0).color(d.color("muted")),
            letters_input
        ]
        .spacing(3),
        column![txt(d, "Color", 11.0).color(d.color("muted")), color_row].spacing(3),
        column![txt(d, "Image", 11.0).color(d.color("muted")), image_row].spacing(3)
    ]
    .spacing(8)
    .width(Fill);
    let mut body = column![
        txt(d, "Rail icon", 12.0),
        row![container(preview).padding([4, 0]), fields].spacing(14),
        txt(
            d,
            format!(
                "A picture takes the place of letters. Leave everything blank to use {letters}."
            ),
            11.0
        )
        .color(d.color("muted"))
    ]
    .spacing(10);
    if !app.ui.catalog.icon_error.is_empty() {
        body = body.push(txt(d, &app.ui.catalog.icon_error, 12.0).color(d.color("red")));
    }
    container(body)
        .padding(12)
        .width(Fill)
        .style(move |_| container::Style {
            border: Border {
                width: 1.0,
                radius: d.px("radius-card").into(),
                color: d.color("line"),
            },
            ..Default::default()
        })
        .into()
}

fn truncate_letters(value: &str) -> String {
    const MAX_UTF16_UNITS: usize = 8;
    let mut units = 0;
    value
        .chars()
        .take_while(|ch| {
            units += ch.len_utf16();
            units <= MAX_UTF16_UNITS
        })
        .collect()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use base64::Engine;
    fn decoded(source: &str) -> image::RgbaImage {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(source.split_once(',').unwrap().1)
            .unwrap();
        image::load_from_memory(&bytes).unwrap().to_rgba8()
    }
    #[test]
    fn icon_normalization_center_crops_and_preserves_svg_transparency() {
        let source = image::RgbaImage::from_fn(6, 2, |x, _| {
            if (2..4).contains(&x) {
                image::Rgba([0, 255, 0, 255])
            } else {
                image::Rgba([255, 0, 0, 255])
            }
        });
        let mut bytes = std::io::Cursor::new(Vec::new());
        source
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let icon = decoded(&normalize(&bytes.into_inner()).unwrap());
        assert_eq!(icon.dimensions(), (ICON_PIXELS, ICON_PIXELS));
        assert_eq!(
            icon.get_pixel(ICON_PIXELS / 2, ICON_PIXELS / 2).0,
            [0, 255, 0, 255]
        );
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect width="100" height="100" fill="#ff0000" opacity="0.5"/></svg>"##;
        let icon = decoded(&normalize(svg).unwrap());
        let color = icon.get_pixel(ICON_PIXELS / 2, ICON_PIXELS / 2).0;
        assert_eq!(color[0], 255);
        assert_eq!(&color[1..3], &[0, 0]);
        assert!((127..=128).contains(&color[3]));
        assert!(normalize(b"not an image").is_err());
        assert_eq!(truncate_letters("abcdefghijk"), "abcdefgh");
        assert_eq!(truncate_letters("🌈🌈🌈🌈🌈"), "🌈🌈🌈🌈");
    }
    #[test]
    fn picker_result_cannot_change_an_editor_after_navigation_or_reconnect() {
        use super::super::catalog::Entity;
        use std::sync::atomic::Ordering;
        let (mut app, _) = App::boot();
        app.catalog_edit(Edit::Open(Entity::NewBucket));
        let version = app.ui.catalog.icon_version;
        let epoch = app.backend.epoch.load(Ordering::Relaxed);
        app.catalog_edit(Edit::Open(Entity::NewBucket));
        app.catalog_edit(Edit::IconLoaded(epoch, version, Ok(Some("stale".into()))));
        assert!(app.ui.catalog.editor.as_ref().unwrap().icon.image.is_none());
        app.ui.route = super::super::state::Route::Settings("projects".into());
        app.ui.catalog.icon_loading = true;
        let version = app.ui.catalog.icon_version;
        let _ = app.update(Message::Ui(Action::Sessions));
        assert!(!app.ui.catalog.icon_loading);
        app.catalog_edit(Edit::IconLoaded(
            epoch,
            version,
            Ok(Some("left-page".into())),
        ));
        assert!(app.ui.catalog.editor.as_ref().unwrap().icon.image.is_none());
        let version = app.ui.catalog.icon_version;
        app.backend.epoch.fetch_add(1, Ordering::Relaxed);
        app.catalog_edit(Edit::IconLoaded(
            epoch,
            version,
            Ok(Some("stale-controller".into())),
        ));
        assert!(app.ui.catalog.editor.as_ref().unwrap().icon.image.is_none());
    }
}
