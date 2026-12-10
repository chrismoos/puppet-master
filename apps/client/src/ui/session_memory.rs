use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const FILE: &str = "client-bucket-sessions.json";
const KEY: &str = "pm.client.bucketSessions";
const MAX_SCROLL_POSITIONS: usize = 32;
type Profiles = HashMap<String, serde_json::Value>;

#[derive(Default, Deserialize, Serialize)]
pub struct Memory {
    pub buckets: HashMap<u64, u64>,
    pub scope_bucket: Option<u64>,
    #[serde(default)]
    pub needs_scope: bool,
    pub selected: Option<u64>,
    #[serde(default)]
    pub terminal_tabs: HashMap<u64, u64>,
    #[serde(default)]
    terminal_scroll: Vec<TerminalScroll>,
}

#[derive(Deserialize, Serialize)]
struct TerminalScroll {
    terminal: u64,
    generation: u64,
    distance: u64,
}

impl Memory {
    pub fn scroll_distance(&self, terminal: u64, generation: u64) -> Option<u64> {
        self.terminal_scroll
            .iter()
            .find(|entry| entry.terminal == terminal && entry.generation == generation)
            .map(|entry| entry.distance)
    }

    pub fn remember_scroll(&mut self, terminal: u64, generation: u64, distance: u64) -> bool {
        let previous = self
            .terminal_scroll
            .iter()
            .position(|entry| entry.terminal == terminal);
        if let Some(index) = previous {
            let entry = &self.terminal_scroll[index];
            if entry.generation == generation && entry.distance == distance {
                return false;
            }
            self.terminal_scroll.remove(index);
        }
        if distance > 0 {
            self.terminal_scroll.insert(
                0,
                TerminalScroll {
                    terminal,
                    generation,
                    distance,
                },
            );
            self.terminal_scroll.truncate(MAX_SCROLL_POSITIONS);
            true
        } else {
            previous.is_some()
        }
    }
}

fn decode(value: serde_json::Value) -> Memory {
    if value.get("buckets").is_some() {
        serde_json::from_value(value).unwrap_or_default()
    } else {
        Memory {
            buckets: serde_json::from_value(value).unwrap_or_default(),
            ..Memory::default()
        }
    }
}

pub fn scope(address: &str, username: &str) -> Option<String> {
    let parsed = url::Url::parse(address.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || username.is_empty()
    {
        return None;
    }
    Some(serde_json::json!([parsed.as_str().trim_end_matches('/'), username]).to_string())
}

fn profiles() -> Profiles {
    super::local_preferences::read(FILE, KEY)
        .and_then(|value| serde_json::from_str(&value).ok())
        .unwrap_or_default()
}

pub fn load(scope: &str) -> Memory {
    profiles().remove(scope).map(decode).unwrap_or_default()
}

pub fn save(scope: &str, memory: &Memory) {
    let Ok(memory) = serde_json::to_value(memory) else {
        return;
    };
    let mut all = profiles();
    all.insert(scope.to_owned(), memory);
    if let Ok(value) = serde_json::to_string(&all) {
        super::local_preferences::write(FILE, KEY, &value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_scroll_memory_is_bounded_and_rejects_a_restarted_terminal() {
        let mut memory = decode(serde_json::json!({"buckets":{}}));
        assert_eq!(memory.scroll_distance(7, 1), None);
        for terminal in 1..=33 {
            assert!(memory.remember_scroll(terminal, 1, 15));
        }
        let mut restored = decode(serde_json::to_value(&memory).unwrap());
        assert_eq!(restored.scroll_distance(1, 1), None);
        assert_eq!(restored.scroll_distance(7, 1), Some(15));
        assert_eq!(restored.scroll_distance(7, 2), None);
        assert!(restored.remember_scroll(7, 1, 0));
        assert_eq!(restored.scroll_distance(7, 1), None);
    }

    #[test]
    fn needs_scope_round_trips_and_defaults_off_for_older_profiles() {
        let mut memory = decode(serde_json::json!({"buckets":{},"scope_bucket":null,"selected":3}));
        assert!(!memory.needs_scope);
        memory.needs_scope = true;
        let restored = decode(serde_json::to_value(memory).unwrap());
        assert!(restored.needs_scope);
        assert_eq!(restored.selected, Some(3));
    }

    #[test]
    fn saved_terminal_tabs_round_trip_with_older_profiles_still_readable() {
        let mut memory = decode(serde_json::json!({"buckets":{},"scope_bucket":null,"selected":3}));
        assert!(memory.terminal_tabs.is_empty());
        memory.terminal_tabs.insert(3, 9);
        let restored = decode(serde_json::to_value(memory).unwrap());
        assert_eq!(restored.selected, Some(3));
        assert_eq!(restored.terminal_tabs.get(&3), Some(&9));
    }

    #[test]
    fn legacy_bucket_memory_keeps_sessions_and_defaults_to_all_buckets() {
        let memory = decode(serde_json::json!({"1":7,"2":8}));
        assert_eq!(memory.buckets.get(&1), Some(&7));
        assert_eq!(memory.scope_bucket, None);
        assert_eq!(memory.selected, None);
        let current = Memory {
            scope_bucket: Some(2),
            selected: Some(8),
            ..memory
        };
        let stored = serde_json::to_string(&current).unwrap();
        let restored = decode(serde_json::from_str(&stored).unwrap());
        assert_eq!(restored.buckets.get(&1), Some(&7));
        assert_eq!(restored.scope_bucket, Some(2));
        assert_eq!(restored.selected, Some(8));
    }

    #[test]
    fn scope_normalizes_the_controller_and_keeps_account_and_mounts_separate() {
        let alice = scope("http://localhost:9000/", "alice");
        assert_eq!(alice, scope("http://localhost:9000", "alice"));
        assert_ne!(alice, scope("http://localhost:9000", "bob"));
        assert_ne!(alice, scope("http://localhost:9000/preview/", "alice"));
        assert!(scope("http://alice:password@localhost:9000", "alice").is_none());
        assert!(scope("http://localhost:9000/?token=example", "alice").is_none());
    }
}
