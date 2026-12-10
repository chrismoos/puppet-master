use crate::backend::controller_origin;
use serde::{Deserialize, Serialize};

const FILE: &str = "client-controller-profile.json";

#[derive(Default, Deserialize, PartialEq, Serialize)]
pub struct Profile {
    controller: String,
    username: String,
}

impl Profile {
    fn from_connection(controller: &str, username: &str) -> Option<Self> {
        let origin = controller_origin(controller).ok()?;
        let username = username.trim();
        if username.is_empty() {
            return None;
        }
        Some(Self {
            controller: origin.as_str().trim_end_matches('/').to_owned(),
            username: username.to_owned(),
        })
    }

    pub fn load() -> Self {
        super::local_preferences::read(FILE, "")
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .and_then(|profile| Self::from_connection(&profile.controller, &profile.username))
            .unwrap_or_default()
    }

    pub fn prefill(&self, controller: &str, username: &str) -> (String, String) {
        let address = if controller.is_empty() {
            self.controller.clone()
        } else {
            controller.to_owned()
        };
        let name = if username.is_empty()
            && controller_origin(&address)
                .is_ok_and(|origin| origin.as_str().trim_end_matches('/') == self.controller)
        {
            self.username.clone()
        } else {
            username.to_owned()
        };
        (address, name)
    }

    pub fn save(controller: &str, username: &str) {
        let Some(profile) = Self::from_connection(controller, username) else {
            return;
        };
        if profile != Self::load() {
            if let Ok(raw) = serde_json::to_string(&profile) {
                super::local_preferences::write(FILE, "", &raw);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reuses_the_saved_username_for_the_same_controller() {
        let profile = Profile::from_connection("https://EXAMPLE.test/", " alice ").unwrap();
        assert_eq!(
            profile.prefill("", ""),
            ("https://example.test".into(), "alice".into())
        );
        assert_eq!(
            profile.prefill("https://example.test/", ""),
            ("https://example.test/".into(), "alice".into())
        );
        assert_eq!(
            profile.prefill("https://other.test", ""),
            ("https://other.test".into(), "".into())
        );
        assert_eq!(
            profile.prefill("", "bob"),
            ("https://example.test".into(), "bob".into())
        );
        assert_eq!(
            serde_json::to_value(&profile).unwrap(),
            serde_json::json!({
                "controller": "https://example.test", "username": "alice"
            })
        );
        assert!(Profile::from_connection("https://alice:secret@example.test", "alice").is_none());
    }
}
