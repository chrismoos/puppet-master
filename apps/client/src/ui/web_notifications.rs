use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = pmClientNotifications)]
    pub fn permission() -> String;
    #[wasm_bindgen(js_namespace = pmClientNotifications, catch)]
    async fn request() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pmClientNotifications)]
    pub fn show(key: &str, title: &str, body: &str, destination: &str) -> bool;
    #[wasm_bindgen(js_namespace = pmClientNotifications, js_name = takeTarget)]
    fn take_target() -> String;
    #[wasm_bindgen(js_namespace = pmClientNotifications)]
    pub fn clear();
    #[wasm_bindgen(js_namespace = pmClientNotifications)]
    fn close(key: &str);
    #[wasm_bindgen(js_namespace = pmClientNotifications)]
    pub fn chime();
    #[wasm_bindgen(js_namespace = pmClientNotifications, js_name = soundEnabled)]
    pub fn sound_enabled() -> bool;
    #[wasm_bindgen(js_namespace = pmClientNotifications, js_name = setSound)]
    pub fn set_sound(enabled: bool);
}

pub async fn request_permission() {
    let _ = request().await;
}

pub enum Target {
    Session(u64),
    Approval(String),
}

pub fn selected_target() -> Option<Target> {
    let destination = take_target();
    if let Some(id) = destination
        .strip_prefix("approval:")
        .filter(|id| !id.is_empty())
    {
        Some(Target::Approval(id.to_owned()))
    } else {
        destination.parse().ok().map(Target::Session)
    }
}

pub fn show_approval(approval: &super::alerts::Approval) {
    if backgrounded() {
        let key = format!("approval:{}", approval.id);
        show(&key, &approval.title, &approval.body, &key);
    }
    chime();
}

pub fn close_approval(id: &str) {
    close(&format!("approval:{id}"));
}

pub fn backgrounded() -> bool {
    web_sys::window()
        .and_then(|window| window.document())
        .is_some_and(|document| document.hidden() || !document.has_focus().unwrap_or(false))
}
