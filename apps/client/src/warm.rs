use crate::{ui::state::Request, App};
use base64::Engine;
use pm_native_terminal::stream::HistoryCursor;
use pm_protocol::domain::{SessionState, TerminalKind};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

const WARM_BYTES: usize = 64 * 1024 * 1024;
const PRELOAD_CONCURRENCY: usize = 2;
const RECENT_PREVIEW_BYTES: usize = 64 * 1024;
const RECENT_HISTORY_ROWS: usize = 120;
const RETRY_MS: i64 = 30_000;
const MAX_RECENT: usize = 1000;
const HTTP_GONE: u16 = 410;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub id: u64,
    pub generation: u64,
    pub session: u64,
    pub activity: i64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Work {
    pub terminal: u64,
    pub generation: u64,
    pub previous: Option<HistoryCursor>,
}
#[derive(Clone)]
pub struct Preview {
    pub data: Arc<[u8]>,
    pub history: HistoryCursor,
}
struct Entry {
    preview: Preview,
    generation: u64,
    enriched: bool,
}
pub struct Cache {
    targets: HashMap<u64, Target>,
    entries: HashMap<u64, Entry>,
    running: HashMap<u64, Work>,
    overridden: HashSet<u64>,
    failed: HashMap<u64, Option<i64>>,
    recent: Vec<u64>,
    selected: Option<u64>,
    bytes: usize,
    budget: usize,
}
impl Default for Cache {
    fn default() -> Self {
        Self::new(WARM_BYTES)
    }
}
impl Cache {
    fn new(budget: usize) -> Self {
        Self {
            targets: HashMap::new(),
            entries: HashMap::new(),
            running: HashMap::new(),
            overridden: HashSet::new(),
            failed: HashMap::new(),
            recent: Vec::new(),
            selected: None,
            bytes: 0,
            budget,
        }
    }
    pub fn update(&mut self, targets: Vec<Target>, selected: Option<u64>) {
        let targets: HashMap<_, _> = targets
            .into_iter()
            .map(|target| (target.id, target))
            .collect();
        self.failed.retain(|id, _| {
            targets
                .get(id)
                .zip(self.targets.get(id))
                .is_some_and(|(a, b)| a.generation == b.generation)
        });
        let obsolete: Vec<_> = self
            .entries
            .iter()
            .filter(|(id, entry)| {
                targets
                    .get(id)
                    .is_none_or(|target| target.generation != entry.generation)
            })
            .map(|(id, _)| *id)
            .collect();
        if !obsolete.is_empty() {
            self.failed.retain(|_, until| until.is_some());
            for id in obsolete {
                self.remove(id);
            }
        }
        self.targets = targets;
        if self.selected != selected {
            self.selected = selected;
            if let Some(session) = selected {
                self.recent.retain(|id| *id != session);
                self.recent.insert(0, session);
                self.recent.truncate(MAX_RECENT);
                self.failed.retain(|id, _| {
                    self.targets
                        .get(id)
                        .is_none_or(|target| target.session != session)
                });
            }
        }
    }
    fn ordered(&self) -> Vec<&Target> {
        let mut targets: Vec<_> = self.targets.values().collect();
        let ranks: HashMap<_, _> = self
            .recent
            .iter()
            .enumerate()
            .map(|(rank, id)| (*id, rank))
            .collect();
        targets.sort_by_key(|target| {
            (
                Some(target.session) != self.selected,
                ranks.get(&target.session).copied().unwrap_or(MAX_RECENT),
                std::cmp::Reverse(target.activity),
                target.id,
            )
        });
        targets
    }
    pub fn next(&mut self, now: i64) -> Option<Work> {
        if self.running.len() >= PRELOAD_CONCURRENCY {
            return None;
        }
        let available: Vec<_> = self
            .ordered()
            .into_iter()
            .filter(|target| {
                !self.running.contains_key(&target.id)
                    && self
                        .failed
                        .get(&target.id)
                        .is_none_or(|until| until.is_some_and(|until| until <= now))
            })
            .collect();
        let target = available
            .iter()
            .copied()
            .find(|target| !self.entries.contains_key(&target.id))
            .or_else(|| {
                available.iter().copied().find(|target| {
                    self.entries
                        .get(&target.id)
                        .is_some_and(|entry| !entry.enriched)
                })
            })?;
        let work = Work {
            terminal: target.id,
            generation: target.generation,
            previous: self
                .entries
                .get(&target.id)
                .map(|entry| entry.preview.history.clone()),
        };
        self.running.insert(work.terminal, work.clone());
        Some(work)
    }
    fn remove(&mut self, id: u64) {
        if let Some(entry) = self.entries.remove(&id) {
            self.bytes -= entry.preview.data.len();
        }
    }
    pub fn finish(
        &mut self,
        work: Work,
        result: Result<(Vec<u8>, HistoryCursor), crate::http_error::Failure>,
        now: i64,
    ) {
        if self.running.get(&work.terminal) != Some(&work) {
            return;
        }
        self.running.remove(&work.terminal);
        if self.overridden.remove(&work.terminal) {
            return;
        }
        if self
            .targets
            .get(&work.terminal)
            .is_none_or(|target| target.generation != work.generation)
        {
            return;
        }
        if self
            .entries
            .get(&work.terminal)
            .map(|entry| &entry.preview.history)
            != work.previous.as_ref()
        {
            return;
        }
        let result = result.and_then(|(page, mut history)| {
            if let Some(previous) = &work.previous {
                if !history.follows(previous) {
                    return Err("Invalid warm history cursor".into());
                }
                history.steps = previous
                    .steps
                    .checked_add(history.steps)
                    .ok_or("Warm history record count overflow")?;
            } else if history.steps != history.cursor {
                return Err("Invalid warm snapshot cursor".into());
            }
            let previous = self
                .entries
                .get(&work.terminal)
                .map(|entry| entry.preview.data.as_ref())
                .unwrap_or_default();
            let size = previous
                .len()
                .checked_add(page.len())
                .ok_or("Warm preview exceeds its memory budget")?;
            if size > self.budget {
                self.failed.insert(work.terminal, None);
                return Ok(None);
            }
            let mut data = Vec::with_capacity(size);
            data.extend_from_slice(previous);
            data.extend_from_slice(&page);
            Ok(Some((data, history)))
        });
        match result {
            Ok(Some((data, history))) => {
                let enriched = work.previous.is_some()
                    || !history.has_more
                    || data.len() >= RECENT_PREVIEW_BYTES;
                self.store(
                    work.terminal,
                    work.generation,
                    Preview {
                        data: data.into(),
                        history,
                    },
                    enriched,
                    work.previous.is_some(),
                );
            }
            Ok(None) => {}
            Err(error) => {
                if error.status == Some(HTTP_GONE) {
                    self.remove(work.terminal);
                }
                self.failed
                    .insert(work.terminal, Some(now.saturating_add(RETRY_MS)));
            }
        }
    }
    fn store(
        &mut self,
        id: u64,
        generation: u64,
        preview: Preview,
        enriched: bool,
        enrichment: bool,
    ) -> bool {
        let current_bytes = self
            .entries
            .get(&id)
            .map_or(0, |entry| entry.preview.data.len());
        let bytes = self.bytes - current_bytes + preview.data.len();
        if bytes > self.budget {
            if enrichment {
                if let Some(entry) = self.entries.get_mut(&id) {
                    entry.enriched = true;
                }
                return false;
            }
            if preview.data.len() > self.budget {
                self.remove(id);
                self.failed.insert(id, None);
                return false;
            }
            let excess = bytes - self.budget;
            let mut candidates: Vec<_> = self
                .ordered()
                .into_iter()
                .rev()
                .take_while(|target| target.id != id)
                .filter_map(|target| {
                    self.entries
                        .get(&target.id)
                        .map(|entry| (target.id, entry.preview.data.len()))
                })
                .collect();
            let mut freed = 0;
            candidates.retain(|(_, size)| {
                if freed >= excess {
                    return false;
                }
                freed += size;
                true
            });
            if freed < excess {
                self.failed.insert(id, None);
                return false;
            }
            for (terminal, _) in candidates {
                self.remove(terminal);
                self.failed.insert(terminal, None);
            }
        }
        self.remove(id);
        self.bytes += preview.data.len();
        self.failed.remove(&id);
        self.entries.insert(
            id,
            Entry {
                preview,
                generation,
                enriched,
            },
        );
        true
    }
    pub fn remember(&mut self, id: u64, generation: u64, preview: Preview) -> bool {
        if self
            .targets
            .get(&id)
            .is_none_or(|target| target.generation != generation)
        {
            return false;
        }
        if self.running.contains_key(&id) {
            self.overridden.insert(id);
        }
        self.store(id, generation, preview, true, false)
    }
    pub fn get(&self, id: u64, generation: u64) -> Option<Preview> {
        let entry = self
            .entries
            .get(&id)
            .filter(|entry| entry.generation == generation)?;
        Some(entry.preview.clone())
    }
    fn stats(&self) -> serde_json::Value {
        serde_json::json!({"event":"warm-cache","warmed":self.entries.len(),"active":self.targets.len(),"bytes":self.bytes,"pending":self.running.len()})
    }
}
impl Work {
    fn path(&self) -> String {
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        query
            .append_pair("generation", &self.generation.to_string())
            .append_pair(
                "ghostty",
                pm_protocol::GHOSTTY_SNAPSHOT_COMPATIBILITY.trim(),
            );
        if let Some(previous) = &self.previous {
            query
                .append_pair("snapshot", &previous.snapshot_id)
                .append_pair("cursor", &previous.cursor.to_string())
                .append_pair("rows", &RECENT_HISTORY_ROWS.to_string());
        }
        format!("api/terminals/{}/history?{}", self.terminal, query.finish())
    }
}
impl App {
    pub fn restore_visible_previews(&mut self) {
        let theme = crate::ui::terminal_theme::native(self.shown_terminal_theme());
        for slot in self
            .slots
            .values()
            .filter(|slot| slot.active.load(std::sync::atomic::Ordering::Relaxed))
        {
            if slot.frame.lock().unwrap().is_some()
                || slot
                    .preview_loading
                    .load(std::sync::atomic::Ordering::Relaxed)
            {
                continue;
            }
            if let Some(preview) = self.warm.get(slot.id, slot.generation) {
                slot.preview_loading
                    .store(true, std::sync::atomic::Ordering::Relaxed);
                self.backend.preview(slot.clone(), preview, theme.clone());
            }
        }
    }
    pub fn pump_warm_previews(&mut self) {
        if !self.online {
            return;
        }
        let targets = self
            .terminals
            .values()
            .filter(|terminal| matches!(terminal.kind, TerminalKind::Agent))
            .filter_map(|terminal| {
                let session = self.sessions.get(&terminal.session_id).filter(|session| {
                    !matches!(session.state, SessionState::Exited | SessionState::Failed)
                })?;
                Some(Target {
                    id: terminal.id,
                    generation: terminal.generation,
                    session: session.id,
                    activity: if session.last_user_interaction_at_unix_ms != 0 {
                        session.last_user_interaction_at_unix_ms
                    } else {
                        session.last_activity_at_unix_ms
                    },
                })
            })
            .collect();
        self.warm.update(targets, self.session);
        while let Some(work) = self.warm.next(crate::ui::state::now()) {
            let path = work.path();
            self.api(Request::WarmPreview(work), "GET", &path, None);
        }
    }
    pub fn warm_preview_result(
        &mut self,
        work: Work,
        result: Result<Arc<serde_json::Value>, crate::http_error::Failure>,
    ) {
        let result = result.and_then(|value| {
            let history: HistoryCursor = serde_json::from_value(value["history"].clone())
                .map_err(|_| "Invalid warm history metadata".to_string())?;
            let encoded = value["data"].as_str().ok_or("Missing warm snapshot")?;
            if encoded.len() > (WARM_BYTES / 3 + 1) * 4 {
                return Err("Warm snapshot exceeds its memory budget".into());
            }
            let data = base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .map_err(|_| "Invalid warm snapshot".to_string())?;
            Ok((data, history))
        });
        self.warm.finish(work, result, crate::ui::state::now());
        self.pump_warm_previews();
        self.restore_visible_previews();
        if self.options.diagnostics {
            println!("{}", self.warm.stats());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn target(id: u64, activity: i64) -> Target {
        Target {
            id,
            generation: 1,
            session: id,
            activity,
        }
    }
    fn cursor(id: &str, position: usize, steps: usize, has_more: bool) -> HistoryCursor {
        HistoryCursor {
            snapshot_id: id.into(),
            cursor: position,
            steps,
            has_more,
        }
    }
    #[test]
    fn live_replays_supersede_background_results_without_freeing_running_request_slots() {
        let mut cache = Cache::new(6);
        cache.update(vec![target(1, 1), target(2, 2)], Some(1));
        let old = cache.next(0).unwrap();
        let other = cache.next(0).unwrap();
        assert!(cache.remember(
            1,
            1,
            Preview {
                data: vec![1, 2, 3, 4].into(),
                history: cursor("live", 1, 1, false)
            }
        ));
        assert!(cache.next(0).is_none());
        cache.finish(
            old,
            Err(crate::http_error::Failure::response(
                HTTP_GONE,
                &serde_json::json!({}),
            )),
            0,
        );
        assert_eq!(cache.get(1, 1).unwrap().data.as_ref(), &[1, 2, 3, 4]);
        let mut replacement = target(1, 1);
        replacement.generation = 2;
        cache.update(vec![replacement, target(2, 2)], Some(1));
        let obsolete_prefix = cache.next(0).unwrap();
        assert!(!cache.remember(
            1,
            2,
            Preview {
                data: vec![0; 7].into(),
                history: cursor("oversized", 1, 1, false)
            }
        ));
        cache.finish(
            obsolete_prefix,
            Ok((vec![9], cursor("old-prefix", 0, 0, false))),
            0,
        );
        assert!(cache.get(1, 2).is_none());
        cache.finish(other, Ok((vec![5], cursor("second", 0, 0, false))), 0);
        assert_eq!(cache.bytes, 1);
        assert!(cache.next(i64::MAX).is_none());
    }
    #[test]
    fn preload_prioritizes_selected_then_recent_sessions_and_limits_concurrency() {
        let mut cache = Cache::new(100);
        let targets = vec![target(1, 100), target(2, 200), target(3, 300)];
        cache.update(targets.clone(), Some(1));
        let selected = cache.next(0).unwrap();
        assert_eq!(selected.terminal, 1);
        let newest = cache.next(0).unwrap();
        assert_eq!(newest.terminal, 3);
        assert!(cache.next(0).is_none());
        cache.finish(selected, Ok((vec![1], cursor("first", 0, 0, false))), 0);
        cache.finish(newest, Ok((vec![3], cursor("third", 0, 0, false))), 0);
        cache.update(targets, Some(2));
        assert_eq!(
            cache
                .ordered()
                .iter()
                .map(|target| target.id)
                .collect::<Vec<_>>(),
            vec![2, 1, 3]
        );
        assert_eq!(cache.next(0).unwrap().terminal, 2);
    }
    #[test]
    fn previews_combine_history_records_and_budget_eviction_does_not_churn() {
        let mut cache = Cache::new(6);
        cache.update(vec![target(1, 1)], Some(1));
        let work = cache.next(0).unwrap();
        cache.finish(work, Ok((vec![1, 2], cursor("one", 0, 0, true))), 0);
        let enrichment = cache.next(0).unwrap();
        assert_eq!(enrichment.previous.as_ref().unwrap().cursor, 0);
        cache.finish(enrichment, Ok((vec![3, 4], cursor("one", 2, 2, false))), 0);
        let preview = cache.get(1, 1).unwrap();
        assert_eq!(preview.data.as_ref(), &[1, 2, 3, 4]);
        assert_eq!(preview.history.steps, 2);
        cache.update(vec![target(1, 1), target(2, 2)], Some(1));
        let second = cache.next(0).unwrap();
        cache.finish(second, Ok((vec![5, 6, 7], cursor("two", 0, 0, false))), 0);
        assert!(cache.get(1, 1).is_some());
        assert!(cache.get(2, 1).is_none());
        assert_eq!(cache.bytes, 4);
        assert!(cache.next(i64::MAX).is_none());
        assert_eq!(cache.stats()["warmed"], 1);
        cache.update(vec![target(1, 1), target(2, 2)], Some(2));
        let retry = cache.next(0).unwrap();
        cache.finish(retry, Ok((vec![5, 6, 7], cursor("two", 0, 0, false))), 0);
        assert!(cache.get(1, 1).is_none());
        assert!(cache.get(2, 1).is_some());
        cache.update(vec![target(1, 1)], Some(2));
        assert_eq!(cache.next(0).unwrap().terminal, 1);
    }
    #[test]
    fn history_enrichment_keeps_other_session_prefixes_under_pressure() {
        let mut cache = Cache::new(6);
        cache.update(vec![target(1, 3), target(2, 2)], Some(1));
        let first = cache.next(0).unwrap();
        let second = cache.next(0).unwrap();
        cache.finish(first, Ok((vec![1, 2], cursor("first", 0, 0, true))), 0);
        cache.finish(second, Ok((vec![3, 4], cursor("second", 0, 0, false))), 0);
        let enrichment = cache.next(0).unwrap();
        cache.finish(
            enrichment,
            Ok((vec![5, 6, 7], cursor("first", 1, 1, false))),
            0,
        );
        assert_eq!(cache.get(1, 1).unwrap().data.as_ref(), &[1, 2]);
        assert_eq!(cache.get(2, 1).unwrap().data.as_ref(), &[3, 4]);
        assert!(cache.next(i64::MAX).is_none());
    }
    #[test]
    fn obsolete_generation_and_expired_history_retry_without_accepting_old_results() {
        let mut cache = Cache::new(100);
        cache.update(vec![target(1, 1)], Some(1));
        let obsolete = cache.next(0).unwrap();
        let mut replacement = target(1, 1);
        replacement.generation = 2;
        cache.update(vec![replacement], Some(1));
        cache.finish(obsolete, Ok((vec![9], cursor("obsolete", 0, 0, false))), 0);
        assert!(cache.get(1, 1).is_none());
        let current = cache.next(0).unwrap();
        assert_eq!(current.generation, 2);
        cache.finish(current, Ok((vec![1], cursor("current", 0, 0, true))), 0);
        let enrichment = cache.next(0).unwrap();
        cache.finish(
            enrichment,
            Err(crate::http_error::Failure::response(
                HTTP_GONE,
                &serde_json::json!({}),
            )),
            0,
        );
        assert!(cache.get(1, 2).is_none());
        assert!(cache.next(RETRY_MS - 1).is_none());
        assert!(cache.next(RETRY_MS).unwrap().previous.is_none());
    }
}
