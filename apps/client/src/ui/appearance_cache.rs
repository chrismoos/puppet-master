//! The account's display preferences remembered on this machine, so the
//! window opens in them instead of the default theme until sign-in loads the
//! real ones.

use std::collections::BTreeMap;

const FILE: &str = "client-appearance.json";
const KEY: &str = "pm.client.appearance";
const SYSTEM_FILE: &str = "client-system-dark.json";
const SYSTEM_KEY: &str = "pm.client.system_dark";

/// The preferences that decide how the window looks before sign-in.
pub const KEYS: [&str; 4] = [
    "app.theme",
    "app.appearance",
    "app.sidebar_style",
    super::terminal_theme::USER_TERMINAL_THEME_KEY,
];

pub fn load() -> BTreeMap<String, String> {
    super::local_preferences::read(FILE, KEY)
        .and_then(|value| serde_json::from_str(&value).ok())
        .unwrap_or_default()
}

pub fn save(preferences: &BTreeMap<String, String>) {
    let remembered = remembered(preferences);
    if let Ok(value) = serde_json::to_string(&remembered) {
        super::local_preferences::write(FILE, KEY, &value);
    }
}

fn remembered(preferences: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    preferences
        .iter()
        .filter(|(key, _)| KEYS.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// Whether the system was last dark, which the window assumes until the
/// system reports its appearance.
pub fn load_system_dark() -> Option<bool> {
    super::local_preferences::read(SYSTEM_FILE, SYSTEM_KEY)
        .and_then(|value| serde_json::from_str(&value).ok())
}

pub fn save_system_dark(dark: bool) {
    super::local_preferences::write(SYSTEM_FILE, SYSTEM_KEY, if dark { "true" } else { "false" });
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_display_preferences_are_remembered() {
        let preferences = [
            ("app.theme", "\"paper\""),
            ("app.appearance", "\"light\""),
            ("app.notifications", "true"),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect();
        let remembered = super::remembered(&preferences);
        assert_eq!(
            remembered.keys().map(String::as_str).collect::<Vec<_>>(),
            ["app.appearance", "app.theme"]
        );
    }
}
