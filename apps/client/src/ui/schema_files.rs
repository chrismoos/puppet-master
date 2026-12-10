use super::{connection_editor::Edit, state::Action};
use crate::{App, Message};
pub const MAX_BYTES: usize = 4 * 1024 * 1024;
impl App {
    pub fn import_connection_schema(&mut self) -> iced::Task<Message> {
        if !(matches!(
            self.ui.overlay,
            Some(super::state::Overlay::ConnectionEditor)
        ) || self.ui.connection_editor.id.is_some())
            || self
                .ui
                .fields
                .get("connection-edit:kind")
                .map(String::as_str)
                != Some("openapi")
        {
            return iced::Task::none();
        }
        let draft = &mut self.ui.connection_editor;
        if draft.busy || draft.file_busy {
            return iced::Task::none();
        }
        draft.file_busy = true;
        draft.error.clear();
        let generation = draft.generation;
        let epoch = self
            .backend
            .epoch
            .load(std::sync::atomic::Ordering::Relaxed);
        iced::Task::perform(choose(), move |result| {
            Message::Ui(Action::ConnectionEditor(Edit::SchemaFile(
                epoch, generation, result,
            )))
        })
    }
}
#[cfg(not(target_arch = "wasm32"))]
async fn choose() -> Result<Option<String>, String> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Import OpenAPI file")
        .add_filter("JSON", &["json"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let path = file.path().to_owned();
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .map_err(|error| error.to_string())?
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        decode(bytes).map(Some)
    })
    .await
    .map_err(|error| error.to_string())?
}
fn decode(bytes: Vec<u8>) -> Result<String, String> {
    if bytes.len() > MAX_BYTES {
        return Err("OpenAPI file exceeds 4 MiB".into());
    }
    String::from_utf8(bytes).map_err(|_| "OpenAPI file must be UTF-8 JSON.".into())
}
#[cfg(target_arch = "wasm32")]
async fn choose() -> Result<Option<String>, String> {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace=pmClient,catch)]
        async fn chooseOpenAPISchema() -> Result<JsValue, JsValue>;
    }
    let value = chooseOpenAPISchema().await.map_err(|error| {
        js_sys::Reflect::get(&error, &JsValue::from_str("message"))
            .ok()
            .and_then(|value| value.as_string())
            .unwrap_or_else(|| "Could not read OpenAPI file.".into())
    })?;
    value
        .as_string()
        .map(|text| decode(text.into_bytes()))
        .transpose()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn schema_import_enforces_utf8_and_byte_limit_without_changing_document_text() {
        assert_eq!(
            decode(b"{\n  \"openapi\": \"3.0.3\"\n}\n".to_vec()).unwrap(),
            "{\n  \"openapi\": \"3.0.3\"\n}\n"
        );
        assert!(decode(vec![b' '; MAX_BYTES + 1]).is_err());
        assert!(decode(vec![0xff]).is_err());
    }
}
