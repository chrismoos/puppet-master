use pm_protocol::domain::{self as d, Event, Snapshot};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Data {
    pub workers: BTreeMap<u64, d::Worker>,
    pub forwards: BTreeMap<u64, d::SessionForward>,
    pub contexts: BTreeMap<u64, d::SessionContext>,
    pub models: BTreeMap<u64, d::ModelProfile>,
    pub agent_dialects: Vec<d::AgentDialects>,
    pub reviews: BTreeMap<u64, d::Review>,
    pub review_seen: BTreeMap<u64, BTreeMap<u64, u64>>,
    pub pending_review_seen: BTreeMap<u64, (u64, u64, u64)>,
    pub instructions: BTreeMap<u64, d::InstructionLayer>,
    pub layouts: BTreeMap<u64, d::SessionLayout>,
    pub preferences: BTreeMap<String, String>,
    pub build: serde_json::Value,
}
impl Data {
    pub fn replace(&mut self, s: &Snapshot) {
        self.workers = s.workers.iter().map(|v| (v.id, v.clone())).collect();
        self.forwards = s.forwards.iter().map(|v| (v.id, v.clone())).collect();
        self.contexts = s
            .contexts
            .iter()
            .map(|v| (v.session_id, v.clone()))
            .collect();
        self.agent_dialects = s.agent_dialects.clone();
        self.models = s.model_profiles.iter().map(|v| (v.id, v.clone())).collect();
        self.reviews = s.reviews.iter().map(|v| (v.id, v.clone())).collect();
        self.review_seen = s
            .review_viewer_states
            .iter()
            .map(|viewer| (viewer.review_id, viewer.seen.clone()))
            .collect();
        self.instructions = s
            .instruction_layers
            .iter()
            .map(|v| (v.id, v.clone()))
            .collect();
        self.layouts = s
            .session_layouts
            .iter()
            .map(|v| (v.session_id, v.clone()))
            .collect();
        self.preferences = s
            .user_settings
            .iter()
            .map(|v| (v.key.clone(), v.value_json.clone()))
            .collect();
    }
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::WorkerChanged(v) => {
                self.workers.insert(v.id, v.clone());
            }
            Event::WorkerRemoved(id) => {
                self.workers.remove(id);
            }
            Event::ForwardChanged(v) => {
                self.forwards.insert(v.id, v.clone());
            }
            Event::ForwardRemoved(id) => {
                self.forwards.remove(id);
            }
            Event::ContextChanged(v) => {
                self.contexts.insert(v.session_id, v.clone());
            }
            Event::ModelProfileChanged(v) => {
                self.models.insert(v.id, v.clone());
            }
            Event::ModelProfileRemoved(id) => {
                self.models.remove(id);
            }
            Event::ReviewChanged(v) => {
                self.reviews.insert(v.id, v.clone());
            }
            Event::ReviewRemoved(id) => {
                self.reviews.remove(id);
                self.review_seen.remove(id);
                self.pending_review_seen
                    .retain(|_, (review, _, _)| review != id);
            }
            Event::InstructionLayerChanged(v) => {
                self.instructions.insert(v.id, v.clone());
            }
            Event::SessionLayoutChanged(v) => {
                self.layouts.insert(v.session_id, v.clone());
            }
            Event::UserSettingChanged(v) => {
                if let Some(value) = &v.value_json {
                    self.preferences.insert(v.key.clone(), value.clone());
                } else {
                    self.preferences.remove(&v.key);
                }
            }
            _ => {}
        }
    }
    pub fn string(&self, key: &str) -> Option<String> {
        self.preferences
            .get(key)
            .and_then(|value| serde_json::from_str(value).ok())
    }
}
