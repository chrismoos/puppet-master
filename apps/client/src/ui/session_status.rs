use pm_protocol::domain::{
    ConnectMode, Session, SessionRole, SessionState, Worker, LOCAL_WORKER_ID,
};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Tally {
    pub live: usize,
    pub needs: usize,
    pub unseen_needs: usize,
    pub finished: usize,
    pub working: usize,
}
#[derive(Default)]
pub struct Index {
    pub display: HashMap<u64, SessionState>,
    pub awaits_user: HashSet<u64>,
    pub buckets: HashMap<u64, Tally>,
}
pub fn ended(state: SessionState) -> bool {
    matches!(state, SessionState::Exited | SessionState::Failed)
}
fn running(state: SessionState) -> bool {
    matches!(
        state,
        SessionState::Starting | SessionState::Working | SessionState::AwaitingWorker
    )
}
impl Index {
    pub fn build(
        sessions: &BTreeMap<u64, Session>,
        bucket_of: impl Fn(u64) -> Option<u64>,
    ) -> Self {
        let mut children: HashMap<u64, (usize, usize)> = HashMap::new();
        for session in sessions.values().filter(|s| running(s.state)) {
            if let Some(parent) = session.spawned_by_session_id {
                let counts = children.entry(parent).or_default();
                counts.0 += 1;
                counts.1 += usize::from(session.state == SessionState::AwaitingWorker);
            }
        }
        let mut index = Self::default();
        for session in sessions.values() {
            let mut display = session.state;
            if session.role == SessionRole::Supervisor && display == SessionState::Idle {
                if let Some(&(running, awaiting)) = children.get(&session.id) {
                    display = if running == awaiting {
                        SessionState::AwaitingWorker
                    } else {
                        SessionState::Working
                    };
                }
            }
            index.display.insert(session.id, display);
            let supervisor_live = session
                .spawned_by_session_id
                .and_then(|id| sessions.get(&id))
                .is_some_and(|s| s.role == SessionRole::Supervisor && !ended(s.state));
            let needs = session.state == SessionState::NeedsInput && !supervisor_live;
            if needs {
                index.awaits_user.insert(session.id);
            }
            if ended(session.state) {
                continue;
            }
            let Some(bucket) = bucket_of(session.project_id) else {
                continue;
            };
            let tally = index.buckets.entry(bucket).or_default();
            tally.live += 1;
            tally.needs += usize::from(needs);
            tally.unseen_needs += usize::from(needs && session.needs_input_unseen);
            if supervisor_live {
                continue;
            }
            tally.finished +=
                usize::from(session.state == SessionState::Idle && session.idle_unseen);
            tally.working += usize::from(session.state == SessionState::Working);
        }
        index
    }
}

#[derive(Default)]
pub struct Seen {
    last: Option<(u64, bool, bool)>,
}
impl Seen {
    pub fn request(&mut self, observation: Option<(u64, bool, bool)>) -> Option<u64> {
        if observation == self.last {
            return None;
        }
        self.last = observation;
        observation
            .filter(|(_, needs, idle)| *needs || *idle)
            .map(|(id, _, _)| id)
    }
}

pub fn worker_unavailable(workers: &BTreeMap<u64, Worker>, id: u64) -> Option<String> {
    match workers.get(&id) {
        Some(worker) if worker.online => None,
        Some(_) if id == LOCAL_WORKER_ID => Some("local worker is offline".into()),
        None if id == LOCAL_WORKER_ID && workers.is_empty() => {
            Some("no workers registered; local worker is disabled for this daemon".into())
        }
        None if id == LOCAL_WORKER_ID => Some("local worker is disabled for this daemon".into()),
        None => Some(format!("worker {id} is not registered")),
        Some(worker) if worker.connect_mode == ConnectMode::Accept => {
            if worker.endpoint.is_empty() {
                Some(format!("worker {id} cannot be reached"))
            } else {
                Some(format!(
                    "worker {id} cannot be reached at {}",
                    worker.endpoint
                ))
            }
        }
        Some(_) => Some(format!("worker {id} has not connected")),
    }
}

pub fn recovery_label(session: &Session) -> Option<&'static str> {
    if !ended(session.state) {
        return None;
    }
    if session.resumable {
        Some("resume conversation")
    } else if session.task_prompt.is_empty() {
        Some("restart session")
    } else {
        None
    }
}

#[cfg(test)]
pub(crate) fn test_session(id: u64, state: SessionState) -> Session {
    use pm_protocol::domain::{AgentKind, AgentSelectionSource, PermissionMode};
    Session {
        id,
        project_id: 1,
        agent: AgentKind::Codex,
        agent_source: AgentSelectionSource::Fallback,
        state,
        task_title: String::new(),
        task_prompt: String::new(),
        agent_session_id: None,
        created_at_unix_ms: 0,
        ended_at_unix_ms: None,
        exit_code: None,
        state_detail: String::new(),
        activity: String::new(),
        progress_percent: None,
        resumable: false,
        permission_mode: PermissionMode::Default,
        worker_id: 0,
        cwd: String::new(),
        goal: String::new(),
        headline: String::new(),
        summary: String::new(),
        git: None,
        items_api: false,
        supervisor_api: false,
        spawned_by_session_id: None,
        role: SessionRole::Worker,
        last_activity_at_unix_ms: 0,
        last_agent_activity_at_unix_ms: 0,
        last_user_interaction_at_unix_ms: 0,
        needs_input_unseen: false,
        idle_unseen: false,
        model_profile_id: None,
        model_profile_source: None,
        program_status: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::{test_session as session, *};
    #[test]
    fn recovery_reason_distinguishes_offline_dialed_hosts_from_missing_workers() {
        let mut workers = BTreeMap::new();
        assert_eq!(
            worker_unavailable(&workers, 2).as_deref(),
            Some("worker 2 is not registered")
        );
        workers.insert(
            2,
            Worker {
                id: 2,
                name: String::new(),
                hostname: String::new(),
                platform: String::new(),
                online: false,
                default_project_root: String::new(),
                last_seen_at_unix_ms: None,
                pm_version: String::new(),
                runtime: String::new(),
                container: String::new(),
                connect_mode: ConnectMode::Accept,
                endpoint: "host:9090".into(),
            },
        );
        assert_eq!(
            worker_unavailable(&workers, 2).as_deref(),
            Some("worker 2 cannot be reached at host:9090")
        );
        workers.get_mut(&2).unwrap().online = true;
        assert_eq!(worker_unavailable(&workers, 2), None);
    }

    #[test]
    fn ended_sessions_offer_resume_or_restart_when_the_controller_can_recover_them() {
        let mut session = session(1, SessionState::Idle);
        assert_eq!(recovery_label(&session), None);
        session.state = SessionState::Failed;
        assert_eq!(recovery_label(&session), Some("restart session"));
        session.task_prompt = "Continue the work".into();
        assert_eq!(recovery_label(&session), None);
        session.resumable = true;
        assert_eq!(recovery_label(&session), Some("resume conversation"));
    }

    #[test]
    fn rail_attention_obeys_supervision_and_terminal_lifecycle() {
        let mut parent = session(1, SessionState::Idle);
        parent.role = SessionRole::Supervisor;
        let mut child = session(2, SessionState::NeedsInput);
        child.spawned_by_session_id = Some(1);
        child.needs_input_unseen = true;
        let mut idle = session(3, SessionState::Idle);
        idle.idle_unseen = true;
        let mut failed = session(4, SessionState::Failed);
        failed.needs_input_unseen = true;
        let working = session(5, SessionState::Working);
        let mut ready_child = session(6, SessionState::Idle);
        ready_child.spawned_by_session_id = Some(1);
        ready_child.idle_unseen = true;
        let mut busy_child = session(7, SessionState::Working);
        busy_child.spawned_by_session_id = Some(1);
        let mut sessions = [
            parent,
            child,
            idle,
            failed,
            working,
            ready_child,
            busy_child,
        ]
        .into_iter()
        .map(|s| (s.id, s))
        .collect::<BTreeMap<_, _>>();
        let index = Index::build(&sessions, |_| Some(10));
        assert_eq!(
            index.buckets[&10],
            Tally {
                live: 6,
                needs: 0,
                unseen_needs: 0,
                finished: 1,
                working: 1
            }
        );
        sessions.get_mut(&1).unwrap().state = SessionState::Exited;
        let index = Index::build(&sessions, |_| Some(10));
        assert_eq!(index.buckets[&10].needs, 1);
        assert_eq!(index.buckets[&10].unseen_needs, 1);
        assert_eq!(index.buckets[&10].finished, 2);
        assert_eq!(index.buckets[&10].working, 2);
        assert!(index.awaits_user.contains(&2));
        assert!(Index::build(&sessions, |_| None).buckets.is_empty());
    }
    #[test]
    fn parked_supervisors_display_child_progress_without_changing_lifecycle() {
        let mut parent = session(1, SessionState::Idle);
        parent.role = SessionRole::Supervisor;
        let mut child = session(2, SessionState::AwaitingWorker);
        child.spawned_by_session_id = Some(1);
        let mut sessions = [parent, child]
            .into_iter()
            .map(|s| (s.id, s))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(
            Index::build(&sessions, |_| None).display[&1],
            SessionState::AwaitingWorker
        );
        sessions.get_mut(&2).unwrap().state = SessionState::Starting;
        assert_eq!(
            Index::build(&sessions, |_| None).display[&1],
            SessionState::Working
        );
        assert_eq!(sessions[&1].state, SessionState::Idle);
        sessions.get_mut(&1).unwrap().state = SessionState::NeedsInput;
        assert_eq!(
            Index::build(&sessions, |_| None).display[&1],
            SessionState::NeedsInput
        );
    }
    #[test]
    fn seen_requests_follow_selection_and_flag_transitions_without_repeating() {
        let mut seen = Seen::default();
        assert_eq!(seen.request(Some((1, true, false))), Some(1));
        assert_eq!(seen.request(Some((1, true, false))), None);
        assert_eq!(seen.request(Some((1, false, false))), None);
        assert_eq!(seen.request(Some((1, false, true))), Some(1));
        assert_eq!(seen.request(None), None);
        assert_eq!(seen.request(Some((1, false, true))), Some(1));
        assert_eq!(seen.request(Some((2, true, false))), Some(2));
    }
}

/// The dashboard `stateStyle` label for a session state.
pub fn state_label(state: SessionState) -> &'static str {
    match state {
        SessionState::Starting => "starting",
        SessionState::Working => "working",
        SessionState::NeedsInput => "needs input",
        SessionState::Idle => "idle",
        SessionState::Exited => "exited",
        SessionState::Failed => "failed",
        SessionState::AwaitingWorker => "awaiting worker",
    }
}
