use super::{
    design,
    state::{Action, Request},
};
use crate::{App, Message};
use base64::Engine;
use iced::{
    widget::{container, markdown, scrollable},
    Element, Fill,
};
use serde_json::Value;
use std::collections::BTreeSet;

#[cfg(any(test, target_arch = "wasm32"))]
fn preview_key(review: u64) -> String {
    format!("pm.review.{review}.markdownPreviewOn")
}

fn decode_markdown_on(value: &Value) -> BTreeSet<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
const MARKDOWN_FILE: &str = "client-review-markdown-preview.json";

#[cfg(not(target_arch = "wasm32"))]
type PreviewProfiles = std::collections::BTreeMap<String, std::collections::BTreeMap<u64, Value>>;

#[cfg(not(target_arch = "wasm32"))]
fn preview_profiles() -> PreviewProfiles {
    super::local_preferences::read(MARKDOWN_FILE, "")
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn load_markdown_on(_scope: Option<&str>, review: u64) -> BTreeSet<String> {
    #[cfg(target_arch = "wasm32")]
    let raw = super::local_preferences::read("", &preview_key(review))
        .and_then(|raw| serde_json::from_str(&raw).ok());
    #[cfg(not(target_arch = "wasm32"))]
    let raw = _scope.and_then(|scope| preview_profiles().remove(scope)?.remove(&review));
    raw.as_ref().map(decode_markdown_on).unwrap_or_default()
}

pub fn save_markdown_on(_scope: Option<&str>, review: u64, paths: &BTreeSet<String>) {
    #[cfg(target_arch = "wasm32")]
    if let Ok(raw) = serde_json::to_string(paths) {
        super::local_preferences::write("", &preview_key(review), &raw);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(scope) = _scope {
        let mut profiles = preview_profiles();
        profiles
            .entry(scope.into())
            .or_default()
            .insert(review, serde_json::json!(paths));
        if let Ok(raw) = serde_json::to_string(&profiles) {
            super::local_preferences::write(MARKDOWN_FILE, "", &raw);
        }
    }
}

#[derive(Default)]
pub struct Preview {
    pub busy: bool,
    pub error: String,
    pub snapshot: Option<u64>,
    pub content: Option<super::review_document::Document>,
}
pub fn is_markdown(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, extension)| {
        ["md", "markdown", "mdown", "mkd"].contains(&extension.to_ascii_lowercase().as_str())
    })
}
pub fn enabled(app: &App) -> bool {
    enabled_for(app, &app.ui.review.file)
}
pub fn enabled_for(app: &App, path: &str) -> bool {
    let reader = &app.ui.review;
    (is_markdown(path) || super::review_image::is_image(path))
        && !reader.detail["viewer"]["preview_off_files"]
            .as_array()
            .is_some_and(|files| files.iter().any(|file| file.as_str() == Some(path)))
        && (super::review_image::is_image(path)
            || reader.detail["review"]["mode"].as_str() == Some("file")
            || app
                .ui
                .review_viewer
                .markdown_on
                .get(&reader.id.unwrap_or_default())
                .is_some_and(|paths| paths.contains(path)))
}
pub(super) fn decode(
    response: &Value,
) -> Result<(super::review_document::Document, Option<u64>), String> {
    let text = response["bytes"]
        .as_str()
        .ok_or("The controller did not return file content.")
        .and_then(|encoded| {
            base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .map_err(|_| "The controller returned invalid file content.")
        })
        .and_then(|bytes| {
            String::from_utf8(bytes).map_err(|_| "The document is not UTF-8 text.")
        })?;
    let snapshot = response["snapshot"]
        .as_u64()
        .or_else(|| response["snapshot"].as_str()?.parse().ok());
    Ok((super::review_document::Document::parse(&text), snapshot))
}
impl App {
    pub fn load_review_preview(&mut self) {
        let reader = &self.ui.review;
        let Some(id) = reader.id.filter(|_| is_markdown(&reader.file)) else {
            return;
        };
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        query.append_pair("file", &reader.file);
        query.append_pair(
            "view",
            reader.detail["viewer"]["view"].as_str().unwrap_or_default(),
        );
        self.ui.review.preview.busy = true;
        self.api(
            Request::ReviewPreview(id, self.ui.review.generation),
            "GET",
            &format!("api/reviews/{id}/file?{}", query.finish()),
            None,
        );
    }
    pub fn review_preview_result(&mut self, id: u64, generation: u64, response: Value) {
        if self.ui.review.id != Some(id) || self.ui.review.generation != generation {
            return;
        }
        let preview = &mut self.ui.review.preview;
        preview.busy = false;
        match decode(&response) {
            Ok((content, snapshot)) => {
                preview.content = Some(content);
                preview.snapshot = snapshot;
                preview.error.clear();
            }
            Err(error) => {
                preview.content = None;
                preview.snapshot = None;
                preview.error = error;
            }
        }
    }
}
pub(super) fn document_settings(d: design::Design) -> markdown::Settings {
    let mut style = markdown::Style::from(iced::Theme::Dark);
    style.font = design::system_ui();
    style.code_block_font = design::MONO;
    style.inline_code_font = design::MONO;
    style.inline_code_color = d.color("text");
    style.inline_code_highlight.background = iced::Color::TRANSPARENT.into();
    style.inline_code_highlight.border = iced::Border::default();
    style.inline_code_padding = iced::Padding::ZERO;
    style.link_color = d.color("blue");
    let mut settings = markdown::Settings::with_text_size(14, style);
    settings.h1_size = 21.into();
    settings.h2_size = 17.into();
    settings.h3_size = 14.5.into();
    settings.h4_size = 13.5.into();
    settings.h5_size = 13.into();
    settings.h6_size = 13.into();
    settings.code_size = 12.5.into();
    settings.spacing = 10.into();
    settings
}

/// `.review-preview .markdown` line height, which headings inherit too.
const PROSE_LINE: f32 = 1.65;

/// Whether the dashboard's Markdown draws `href` as a link: http(s) and
/// `pm:` hrefs are anchors, anything else renders as plain text.
fn live_link(href: &str) -> bool {
    href.starts_with("http://") || href.starts_with("https://") || href.starts_with("pm:")
}

/// Spans styled as `.review-preview .markdown` draws them: inline code in
/// the mono face at code size with no chip, and inert links as plain text.
fn prose_spans(
    text: &markdown::Text,
    settings: markdown::Settings,
) -> Vec<iced::widget::text::Span<'static, markdown::Uri>> {
    let code_font = settings.style.inline_code_font;
    text.spans(settings.style)
        .iter()
        .cloned()
        .map(|mut span| {
            if span.font == Some(code_font) {
                span.size = Some(settings.code_size);
                span.color = None;
                span.highlight = None;
                span.padding = iced::Padding::ZERO;
            }
            if span.link.as_deref().is_some_and(|href| !live_link(href)) {
                span.link = None;
                span.color = None;
            }
            span
        })
        .collect()
}

/// The CSS top margin of a heading, less the spacing every block already
/// gets from the column it sits in.
fn heading_gap(level: markdown::HeadingLevel, spacing: f32) -> f32 {
    let margin = match level {
        markdown::HeadingLevel::H1 | markdown::HeadingLevel::H2 => 22.0,
        markdown::HeadingLevel::H3 => 18.0,
        _ => 16.0,
    };
    (margin - spacing).max(0.0)
}

pub(super) struct DocumentViewer(pub design::Design);
impl<'a> markdown::Viewer<'a, Message> for DocumentViewer {
    fn on_link_click(uri: markdown::Uri) -> Message {
        Message::Ui(Action::Open(uri))
    }
    fn heading(
        &self,
        mut settings: markdown::Settings,
        level: &'a markdown::HeadingLevel,
        text: &'a markdown::Text,
        _index: usize,
    ) -> Element<'a, Message> {
        let d = self.0;
        settings.style.font = iced::Font {
            weight: iced::font::Weight::Bold,
            ..design::system_ui()
        };
        let size = match level {
            markdown::HeadingLevel::H1 => settings.h1_size,
            markdown::HeadingLevel::H2 => settings.h2_size,
            markdown::HeadingLevel::H3 => settings.h3_size,
            markdown::HeadingLevel::H4 => settings.h4_size,
            markdown::HeadingLevel::H5 => settings.h5_size,
            markdown::HeadingLevel::H6 => settings.h6_size,
        };
        let heading = iced::widget::rich_text(prose_spans(text, settings))
            .size(size)
            .line_height(PROSE_LINE)
            .on_link_click(Self::on_link_click);
        let heading = container(heading)
            .padding(iced::Padding::default().top(heading_gap(*level, settings.spacing.0)))
            .style(move |_| container::Style {
                text_color: Some(d.color("bright")),
                ..Default::default()
            });
        if *level == markdown::HeadingLevel::H1 {
            iced::widget::column![
                heading,
                iced::widget::rule::horizontal(1).style(move |_| iced::widget::rule::Style {
                    color: d.color("line-soft"),
                    snap: true,
                    radius: 0.into(),
                    fill_mode: iced::widget::rule::FillMode::Full
                })
            ]
            .spacing(6)
            .into()
        } else {
            heading.into()
        }
    }
    fn paragraph(
        &self,
        settings: markdown::Settings,
        text: &markdown::Text,
    ) -> Element<'a, Message> {
        iced::widget::rich_text(prose_spans(text, settings))
            .size(settings.text_size)
            .line_height(PROSE_LINE)
            .on_link_click(Self::on_link_click)
            .into()
    }
    fn code_block(
        &self,
        settings: markdown::Settings,
        _language: Option<&'a str>,
        code: &'a str,
        _lines: &'a [markdown::Text],
    ) -> Element<'a, Message> {
        let d = self.0;
        container(
            scrollable(
                iced::widget::text(code)
                    .font(design::MONO)
                    .size(settings.code_size)
                    .line_height(1.65),
            )
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::default(),
            )),
        )
        .padding([8, 10])
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(d.color("panel-2").into()),
            text_color: Some(d.color("text")),
            border: iced::Border {
                color: d.color("line-soft"),
                width: 1.0,
                radius: 6.into(),
            },
            ..Default::default()
        })
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn prose_spans_drop_the_code_chip_and_render_relative_links_as_text() {
        let settings = document_settings(design::Design::default());
        let items: Vec<_> = markdown::parse(
            "Reads `key=value`. See [the format](docs/format.md) or [site](https://example.com).",
        )
        .collect();
        let [markdown::Item::Paragraph(text)] = items.as_slice() else {
            panic!("expected one paragraph");
        };
        let spans = prose_spans(text, settings);
        let code = spans.iter().find(|span| span.text == "key=value").unwrap();
        assert_eq!(code.font, Some(design::MONO));
        assert_eq!(code.size, Some(settings.code_size));
        assert!(code.highlight.is_none());
        assert!(code.color.is_none());
        let inert = spans.iter().find(|span| span.text == "the format").unwrap();
        assert!(inert.link.is_none());
        assert!(inert.color.is_none());
        let live = spans.iter().find(|span| span.text == "site").unwrap();
        assert_eq!(live.link.as_deref(), Some("https://example.com"));
        assert_eq!(live.color, Some(settings.style.link_color));
    }

    #[test]
    fn heading_gaps_are_the_css_margins_less_block_spacing() {
        assert_eq!(heading_gap(markdown::HeadingLevel::H1, 10.0), 12.0);
        assert_eq!(heading_gap(markdown::HeadingLevel::H3, 10.0), 8.0);
        assert_eq!(heading_gap(markdown::HeadingLevel::H4, 10.0), 6.0);
        assert!(live_link("pm:item/1/2"));
        assert!(!live_link("docs/format.md"));
    }

    #[test]
    fn markdown_preview_storage_matches_the_dashboard_file_set() {
        assert_eq!(preview_key(42), "pm.review.42.markdownPreviewOn");
        let paths = decode_markdown_on(&serde_json::json!(["b.md", "a.md", 1, "a.md"]));
        assert_eq!(serde_json::to_string(&paths).unwrap(), r#"["a.md","b.md"]"#);
        assert!(decode_markdown_on(&Value::Null).is_empty());
    }

    #[test]
    fn previews_preserve_raw_text_and_snapshot_and_reject_stale_file_replies() {
        let (mut app, _) = App::boot();
        app.ui.review.id = Some(2);
        app.ui.review.generation = 4;
        app.ui.review.file = "README.MD".into();
        app.ui.review.detail = json!({"review":{"mode":"file"},"viewer":{}});
        assert!(enabled(&app));
        let response = json!({"bytes":base64::engine::general_purpose::STANDARD.encode("{\"document\":true}\n\n# 日本語"),"snapshot":"42"});
        app.review_preview_result(2, 3, response.clone());
        assert!(app.ui.review.preview.content.is_none());
        app.review_preview_result(2, 4, response);
        assert_eq!(app.ui.review.preview.snapshot, Some(42));
        assert_eq!(
            app.ui
                .review
                .preview
                .content
                .as_ref()
                .unwrap()
                .items()
                .len(),
            2
        );
        app.ui.review.detail["viewer"]["preview_off_files"] = json!(["README.MD"]);
        assert!(!enabled(&app));
        app.review_preview_result(2, 4, json!({"bytes":"invalid!"}));
        assert!(app.ui.review.preview.content.is_none());
        assert!(app.ui.review.preview.snapshot.is_none());
        assert!(!app.ui.review.preview.error.is_empty());
        assert!(!is_markdown("readme.md.rs"));
    }
}
