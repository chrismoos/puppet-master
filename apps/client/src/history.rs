use crate::{ui::state::Request, App};
use base64::Engine;
use pm_native_terminal::stream::HistoryCursor;
use std::sync::Arc;

const HISTORY_PAGE_ROWS: usize = 200;

fn page_path(terminal: u64, generation: u64, cursor: &HistoryCursor) -> String {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("generation", &generation.to_string())
        .append_pair(
            "ghostty",
            pm_protocol::GHOSTTY_SNAPSHOT_COMPATIBILITY.trim(),
        )
        .append_pair("snapshot", &cursor.snapshot_id)
        .append_pair("cursor", &cursor.cursor.to_string())
        .append_pair("rows", &HISTORY_PAGE_ROWS.to_string())
        .finish();
    format!("api/terminals/{terminal}/history?{query}")
}

impl App {
    pub fn load_terminal_history(&mut self, terminal: u64) {
        let Some(slot) = self.slots.get(&terminal) else {
            return;
        };
        if self.ui.requests.values().any(|request| matches!(request, Request::TerminalHistory { terminal: id, .. } if *id == terminal)) { return; }
        let stream = slot.stream.lock().unwrap().clone();
        let Some(cursor) = stream
            .and_then(|stream| stream.history())
            .filter(|cursor| cursor.has_more)
        else {
            return;
        };
        if slot.history_failed.lock().unwrap().as_ref() == Some(&cursor) {
            return;
        }
        let generation = slot.generation;
        let path = page_path(terminal, generation, &cursor);
        self.api(
            Request::TerminalHistory {
                terminal,
                generation,
                cursor,
            },
            "GET",
            &path,
            None,
        );
    }

    pub fn terminal_history_result(
        &mut self,
        terminal: u64,
        generation: u64,
        cursor: HistoryCursor,
        result: Result<Arc<serde_json::Value>, crate::http_error::Failure>,
    ) {
        let Some(slot) = self
            .slots
            .get(&terminal)
            .filter(|slot| slot.generation == generation)
        else {
            return;
        };
        let stream = slot.stream.lock().unwrap().clone();
        let Some(stream) = stream.filter(|stream| stream.history().as_ref() == Some(&cursor))
        else {
            return;
        };
        let result = result.map_err(|error| error.message).and_then(|value| {
            let next: HistoryCursor = serde_json::from_value(value["history"].clone())
                .map_err(|_| "Invalid history cursor".to_string())?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(value["data"].as_str().ok_or("Missing history page")?)
                .map_err(|_| "Invalid history page".to_string())?;
            let applied = stream.append_history(&cursor, next.clone(), &bytes)?;
            if self.options.diagnostics {
                println!("{}", serde_json::json!({"event":"history-page","terminal":terminal,"cursor":next.cursor,"steps":next.steps,"bytes":bytes.len(),"has_more":next.has_more,"applied":applied}));
            }
            Ok(applied)
        });
        if let Err(error) = result {
            *slot.history_failed.lock().unwrap() = Some(cursor);
            slot.revision
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.states
                .insert(terminal, format!("Older history unavailable: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_requests_preserve_snapshot_identity_and_bound_the_page_size() {
        let cursor = HistoryCursor {
            snapshot_id: "id with/+symbols".into(),
            cursor: 17,
            steps: 2,
            has_more: true,
        };
        let path = page_path(6, 3, &cursor);
        let query: std::collections::HashMap<_, _> =
            url::form_urlencoded::parse(path.split_once('?').unwrap().1.as_bytes())
                .into_owned()
                .collect();
        assert_eq!(query["snapshot"], cursor.snapshot_id);
        assert_eq!(query["cursor"], "17");
        assert_eq!(query["rows"], HISTORY_PAGE_ROWS.to_string());
        assert_eq!(query["generation"], "3");
        assert_eq!(
            query["ghostty"],
            pm_protocol::GHOSTTY_SNAPSHOT_COMPATIBILITY.trim()
        );
    }
}
