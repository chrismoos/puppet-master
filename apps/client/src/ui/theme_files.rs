use super::{state::Action, terminal_picker::Edit};
use crate::{App, Message};
use serde_json::Value;

impl App {
    pub fn terminal_theme_file(&mut self, export: bool) -> iced::Task<Message> {
        if self.ui.terminal_picker.file_busy
            || self.preference_busy(super::terminal_theme::USER_TERMINAL_THEME_KEY)
        {
            return iced::Task::none();
        }
        self.ui.terminal_picker.file_version += 1;
        let version = self.ui.terminal_picker.file_version;
        let epoch = self
            .backend
            .epoch
            .load(std::sync::atomic::Ordering::Relaxed);
        self.ui.terminal_picker.file_busy = true;
        self.ui.fields.remove("preference-error:terminal.theme");
        let value = export.then(|| self.shown_terminal_theme().clone());
        iced::Task::perform(file(value), move |result| {
            Message::Ui(Action::TerminalTheme(Edit::FileLoaded(
                epoch, version, result,
            )))
        })
    }
}
async fn file(export: Option<Value>) -> Result<Option<super::theme_import::Imported>, String> {
    if let Some(value) = export {
        let mut json = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
        json.push('\n');
        save_json(json, "terminal-theme.json", "Export terminal theme").await?;
        Ok(None)
    } else {
        match choose().await? {
            Some((text, name)) => {
                if text.len() > super::terminal_theme::MAX_BYTES {
                    return Err("theme exceeds the 64 KiB import limit".into());
                }
                super::theme_import::parse(&text, &name).map(Some)
            }
            None => Ok(None),
        }
    }
}
#[cfg(not(target_arch = "wasm32"))]
async fn choose() -> Result<Option<(String, String)>, String> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Import terminal theme")
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let path = file.path().to_owned();
    let name = file.file_name();
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .map_err(|e| e.to_string())?
            .take(super::terminal_theme::MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > super::terminal_theme::MAX_BYTES {
            return Err("theme exceeds the 64 KiB import limit".into());
        }
        String::from_utf8(bytes)
            .map(|text| Some((text, name)))
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[cfg(not(target_arch = "wasm32"))]
pub(super) async fn save_json(json: String, name: &str, title: &str) -> Result<(), String> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title(title)
        .set_file_name(name)
        .add_filter("JSON", &["json"])
        .save_file()
        .await
    else {
        return Ok(());
    };
    let path = file.path().to_owned();
    tokio::task::spawn_blocking(move || std::fs::write(path, json).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}
#[cfg(target_arch = "wasm32")]
mod browser {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace=pmClient,catch)]
        pub async fn chooseTerminalTheme() -> Result<JsValue, JsValue>;
        #[wasm_bindgen(js_namespace=pmClient,catch)]
        pub fn exportJson(json: &str, name: &str) -> Result<(), JsValue>;
    }
    pub fn error(value: JsValue) -> String {
        js_sys::Reflect::get(&value, &JsValue::from_str("message"))
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_else(|| "Could not read or write the theme file.".into())
    }
}
#[cfg(target_arch = "wasm32")]
async fn choose() -> Result<Option<(String, String)>, String> {
    browser::chooseTerminalTheme()
        .await
        .map_err(browser::error)
        .and_then(|v| {
            if v.is_null() || v.is_undefined() {
                return Ok(None);
            }
            let text = js_sys::Reflect::get(&v, &wasm_bindgen::JsValue::from_str("text"))
                .ok()
                .and_then(|v| v.as_string())
                .ok_or("Theme file has no text")?;
            let name = js_sys::Reflect::get(&v, &wasm_bindgen::JsValue::from_str("name"))
                .ok()
                .and_then(|v| v.as_string())
                .unwrap_or_default();
            Ok(Some((text, name)))
        })
}
#[cfg(target_arch = "wasm32")]
pub(super) async fn save_json(json: String, name: &str, _title: &str) -> Result<(), String> {
    browser::exportJson(&json, name).map_err(browser::error)
}
