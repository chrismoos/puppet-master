//! Hangs each listed session off the listed Supervisor that spawned it.

use super::state::rollup;
use pm_protocol::domain::{Session, SessionRole, SessionState};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Session(usize),
    Group {
        supervisor: usize,
        workers: Vec<usize>,
    },
}

impl Entry {
    pub fn members(&self) -> Vec<usize> {
        match self {
            Entry::Session(index) => vec![*index],
            Entry::Group {
                supervisor,
                workers,
            } => std::iter::once(*supervisor)
                .chain(workers.iter().copied())
                .collect(),
        }
    }
}

/// Groups `rows`, which arrive in display order, into Supervisor groups and
/// loose sessions. A group sits where its earliest member does, so a quiet
/// Supervisor rises with a busy worker.
pub fn entries(rows: &[&Session]) -> Vec<Entry> {
    let supervisors: HashMap<u64, usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, session)| session.role == SessionRole::Supervisor)
        .map(|(index, session)| (session.id, index))
        .collect();
    let mut entries: Vec<Entry> = Vec::new();
    let mut group_at: HashMap<usize, usize> = HashMap::new();
    for (index, session) in rows.iter().enumerate() {
        let parent = session
            .spawned_by_session_id
            .and_then(|id| supervisors.get(&id).copied())
            .filter(|&parent| parent != index);
        let owner = match (session.role, parent) {
            (SessionRole::Supervisor, _) => index,
            (_, Some(parent)) => parent,
            (_, None) => {
                entries.push(Entry::Session(index));
                continue;
            }
        };
        let slot = *group_at.entry(owner).or_insert_with(|| {
            entries.push(Entry::Group {
                supervisor: owner,
                workers: Vec::new(),
            });
            entries.len() - 1
        });
        if owner != index {
            if let Entry::Group { workers, .. } = &mut entries[slot] {
                workers.push(index);
            }
        }
    }
    entries
}

/// The order a Supervisor's tally lists worker states in.
pub const ROLLUP_STATES: [SessionState; 5] = [
    SessionState::Working,
    SessionState::NeedsInput,
    SessionState::Idle,
    SessionState::Failed,
    SessionState::Exited,
];

pub fn rollup_label(state: SessionState) -> &'static str {
    match rollup(state) {
        SessionState::NeedsInput => "blocked",
        SessionState::Idle => "ready",
        SessionState::Failed => "failed",
        SessionState::Exited => "ended",
        _ => "running",
    }
}

pub fn counts<'a>(workers: impl IntoIterator<Item = &'a Session>) -> [usize; 5] {
    let mut counts = [0; 5];
    for worker in workers {
        let state = rollup(worker.state);
        if let Some(slot) = ROLLUP_STATES.iter().position(|s| *s == state) {
            counts[slot] += 1;
        }
    }
    counts
}

/// The state the collapsed summary leads with, the most demanding first.
pub fn lead(counts: &[usize; 5]) -> Option<SessionState> {
    [
        SessionState::NeedsInput,
        SessionState::Failed,
        SessionState::Working,
    ]
    .into_iter()
    .find(|state| {
        ROLLUP_STATES
            .iter()
            .position(|s| s == state)
            .is_some_and(|slot| counts[slot] > 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: u64, role: SessionRole, parent: Option<u64>) -> Session {
        let mut session = super::super::session_status::test_session(id, SessionState::Working);
        session.role = role;
        session.spawned_by_session_id = parent;
        session
    }

    #[test]
    fn workers_hang_off_their_listed_supervisor_at_its_most_salient_position() {
        let worker = session(3, SessionRole::Worker, Some(1));
        let loose = session(2, SessionRole::Worker, None);
        let supervisor = session(1, SessionRole::Supervisor, None);
        let orphan = session(4, SessionRole::Worker, Some(99));
        let rows = [&worker, &loose, &supervisor, &orphan];
        assert_eq!(
            entries(&rows),
            vec![
                Entry::Group {
                    supervisor: 2,
                    workers: vec![0]
                },
                Entry::Session(1),
                Entry::Session(3),
            ]
        );
    }

    #[test]
    fn a_session_spawned_by_a_worker_stays_loose() {
        let parent = session(1, SessionRole::Worker, None);
        let child = session(2, SessionRole::Worker, Some(1));
        assert_eq!(
            entries(&[&parent, &child]),
            vec![Entry::Session(0), Entry::Session(1)]
        );
    }

    #[test]
    fn the_summary_leads_with_the_most_demanding_state() {
        let mut working = session(1, SessionRole::Worker, Some(9));
        working.state = SessionState::AwaitingWorker;
        let mut ready = session(2, SessionRole::Worker, Some(9));
        ready.state = SessionState::Idle;
        let tally = counts([&working, &ready]);
        assert_eq!(tally, [1, 0, 1, 0, 0]);
        assert_eq!(lead(&tally), Some(SessionState::Working));
        let mut blocked = session(3, SessionRole::Worker, Some(9));
        blocked.state = SessionState::NeedsInput;
        assert_eq!(
            lead(&counts([&working, &blocked])),
            Some(SessionState::NeedsInput)
        );
        assert_eq!(lead(&counts([&ready])), None);
    }
}
