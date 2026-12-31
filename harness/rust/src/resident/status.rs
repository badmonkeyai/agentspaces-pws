// Copyright 2026 Bad Monkey, Inc.
// Author: Al Baker
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     https://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Status (srad/developer-tools/pws-sfs-planner.md §3.3, PSP-ST-02 and PSP-ST-03): the resident writes one `Status`
//! per live session into the `status` space, as that session's agent, replacing the one before, under a 15-minute
//! lease. It writes at the session's prompts, stops, claims, progress reports and finishes, and on the ticker once
//! half the lease is gone or the derived state changed. A session says more with `status_put`.
//!
//! The state: `working` while the session holds a live claim and was active in the last ten minutes, `waiting` when it
//! holds one and stopped or went quiet, `idle` with no claim, `done` after it finished a task and at its end, and
//! `blocked` after a failed task. A state the session set itself wins until its next prompt.

use std::collections::HashMap;
use std::time::Duration;

use agentspaces::space::EntryId;
use agentspaces::wire::cbor::{Map, Value as Cbor};
use serde_json::{Value, json};

use super::support::{iso_instant, now_millis};
use super::{Fail, Resident, Snapshot, lease};
use crate::records::{Record as _, Status};

/// How long a `Status` entry lives unless written again.
pub const LEASE: Duration = Duration::from_secs(15 * 60);
/// How recent the session's last call must be for a claim holder to count as working.
pub const RECENT: Duration = Duration::from_secs(10 * 60);
/// The longest note, next and blocker line written.
const LINE: usize = 280;

/// What moved a session's status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moment {
    Prompt,
    Stop,
    Claim,
    Progress,
    /// A task finished: its id and title, whether it failed, and the session's note.
    Finish { task: String, title: String, failed: bool, note: Option<String> },
    Tick,
    Put,
    End,
}

/// One session's `Status` entry and what it said itself.
#[derive(Debug, Clone, Default)]
pub struct Held {
    pub id: Option<EntryId>,
    pub written: i64,
    pub last: Option<Status>,
    /// The state the session set with `status_put`, until its next prompt.
    pub said: Option<String>,
    pub note: Option<String>,
    pub next: Option<String>,
    pub blockers: Vec<String>,
    /// The task it finished last (id, title, failed, note), until its next prompt or claim.
    pub finished: Option<(String, String, bool, Option<String>)>,
    /// Its turn ended (a `Stop`), until its next prompt or claim.
    pub stopped: bool,
}

fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LINE).collect()
}

/// The `Status` the session's evidence gives now.
fn derive(held: &Held, session: &Snapshot, claim: Option<&super::coord::Claim>, ended: bool, now: i64) -> Status {
    let finished = held.finished.as_ref();
    let state = if ended {
        Status::DONE.to_string()
    } else if let Some(said) = &held.said {
        said.clone()
    } else if claim.is_none() && let Some((_, _, failed, _)) = finished {
        if *failed { Status::BLOCKED } else { Status::DONE }.to_string()
    } else if claim.is_some() {
        if !held.stopped && now - session.last_heartbeat < RECENT.as_millis() as i64 { Status::WORKING } else { Status::WAITING }
            .to_string()
    } else {
        Status::IDLE.to_string()
    };
    let auto_note = match (claim, finished) {
        (Some(c), _) => Some(line(&format!("task: {}", c.title))),
        (None, Some((_, title, true, _))) => Some(line(&format!("failed: {title}"))),
        (None, Some((_, title, false, _))) => Some(line(&format!("finished: {title}"))),
        (None, None) => None,
    };
    let blockers = if !held.blockers.is_empty() {
        held.blockers.clone()
    } else if claim.is_none() && let Some((_, _, true, Some(note))) = finished {
        vec![line(note)]
    } else {
        Vec::new()
    };
    Status {
        agent: session.agent_id.clone(),
        harness: session.harness.clone(),
        session: Some(session.session_id.clone()),
        mission: claim.and_then(|c| c.mission.clone()),
        task: claim.map(|c| c.id.clone()).or_else(|| finished.map(|(id, _, _, _)| id.clone())),
        step: claim.map_or(0, |c| c.step),
        state,
        note: held.note.clone().or(auto_note),
        next: held.next.clone(),
        blockers,
    }
}

/// Writes `session_id`'s status for `moment`, replacing its entry when the state changed or half its lease is gone.
/// Never fails the caller: a status that cannot be written is logged.
pub async fn write(resident: &Resident, session_id: &str, moment: Moment) {
    let mut all = resident.statuses.lock().await;
    if let Err(e) = write_locked(resident, &mut all, session_id, moment).await {
        tracing::debug!(session = %session_id, error = %e.message, "status not written");
    }
}

async fn write_locked(resident: &Resident, all: &mut HashMap<String, Held>, session_id: &str, moment: Moment)
                      -> Result<Option<Status>, Fail> {
    let Some(session) = resident.find(session_id).await else { return Ok(None) };
    let held = all.entry(session_id.to_string()).or_default();
    match &moment {
        Moment::Prompt => {
            held.said = None;
            held.finished = None;
            held.stopped = false;
        }
        Moment::Stop => held.stopped = true,
        Moment::Claim => {
            held.finished = None;
            held.stopped = false;
        }
        Moment::Progress => held.stopped = false,
        Moment::Finish { task, title, failed, note } => {
            held.finished = Some((task.clone(), title.clone(), *failed, note.clone()));
        }
        Moment::Tick | Moment::Put | Moment::End => {}
    }
    let now = now_millis();
    let claim = resident.claims_of(session_id).await.into_iter().filter(|c| c.expires > now).last();
    let status = derive(held, &session, claim.as_ref(), moment == Moment::End, now);
    status.check().map_err(|e| Fail::bad(e.0))?;
    let half = (LEASE.as_millis() / 2) as i64;
    if moment != Moment::Put && held.last.as_ref() == Some(&status) && now - held.written < half {
        return Ok(Some(status));
    }
    let space = resident.session_space(session_id, &resident.settings().spaces.status).await?;
    let mut tags = Map::new();
    tags.insert(Cbor::Text("harness".into()), Cbor::Text(session.harness.clone()));
    if moment != Moment::Put {
        // Written by the resident, not the model: the usage report counts it as the hooks'.
        tags.insert(Cbor::Text(super::coord::AUTO.into()), Cbor::Text("1".into()));
    }
    let id = space.write(&status, lease(LEASE), tags).await?;
    if let Some(old) = held.id.replace(id) {
        let _ = space.cancel(&old).await; // already lapsed is fine
    }
    held.written = now;
    held.last = Some(status.clone());
    if moment == Moment::End {
        all.remove(session_id);
    }
    Ok(Some(status))
}

/// On the ticker: rewrites each session's status whose derived state changed (a claim holder gone quiet) or whose
/// entry is half way through its lease.
pub async fn tick(resident: &Resident) {
    let ids: Vec<String> = resident.statuses.lock().await.keys().cloned().collect();
    for id in ids {
        if resident.find(&id).await.is_none() {
            resident.statuses.lock().await.remove(&id);
            continue;
        }
        write(resident, &id, Moment::Tick).await;
    }
}

/// `status_put`: the session says its state, what it is doing, what it does next, and what stops it. A state it sets
/// holds until its next prompt; the note, next and blockers until it says otherwise (an empty value clears one).
pub async fn put(resident: &Resident, session: &Snapshot, state: Option<String>, note: Option<String>,
                 next: Option<String>, blockers: Option<Vec<String>>) -> Result<Value, Fail> {
    if let Some(s) = &state
        && !Status::STATES.contains(&s.as_str())
    {
        return Err(Fail::bad(format!("state is working, blocked, waiting, idle or done, not {s}")));
    }
    let mut redactions = 0;
    let mut clean = |text: Option<String>| text.map(|t| line(&t)).filter(|t| !t.is_empty())
        .and_then(|t| super::coord::redact(resident, Some(&t), &mut redactions));
    // Given (even empty, which clears it) or kept: `Some(cleaned)` replaces what the session said before.
    let (note, next) = (note.map(|n| clean(Some(n))), next.map(|n| clean(Some(n))));
    let blockers = blockers.map(|all| all.into_iter().take(16).filter_map(|b| clean(Some(b))).collect::<Vec<_>>());
    let mut all = resident.statuses.lock().await;
    {
        let held = all.entry(session.session_id.clone()).or_default();
        if state.is_some() {
            held.said = state;
        }
        if let Some(note) = note {
            held.note = note;
        }
        if let Some(next) = next {
            held.next = next;
        }
        if let Some(blockers) = blockers {
            held.blockers = blockers;
        }
    }
    let status = write_locked(resident, &mut all, &session.session_id, Moment::Put).await?
        .ok_or_else(|| Fail::internal("the session went away"))?;
    let held = all.get(&session.session_id);
    Ok(json!({"id": held.and_then(|h| h.id.as_ref()).map(EntryId::as_str), "state": status.state, "task": status.task,
              "note": status.note, "next": status.next, "blockers": status.blockers,
              "expires": iso_instant(now_millis() + LEASE.as_millis() as i64), "redactions": redactions}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(beat: i64) -> Snapshot {
        Snapshot { session_id: "s1".into(), harness: "codex".into(), agent: "harness-codex-s1".into(),
                   agent_id: "peer/harness-codex-s1".into(), card: String::new(), repo: None, cwd: None, registered: 0,
                   last_heartbeat: beat, capabilities: Vec::new() }
    }

    fn claim() -> super::super::coord::Claim {
        super::super::coord::Claim { session: "s1".into(), id: "t1".into(), title: "Fix the retry".into(),
            expires: i64::MAX, mission: Some("m1".into()), step: 2, ..Default::default() }
    }

    #[test]
    fn the_state_follows_the_evidence() {
        let now = 10 * 60 * 60_000;
        let mut held = Held::default();
        let fresh = session(now - 1_000);
        assert_eq!(derive(&held, &fresh, None, false, now).state, "idle");
        let working = derive(&held, &fresh, Some(&claim()), false, now);
        assert_eq!((working.state.as_str(), working.task.as_deref(), working.mission.as_deref(), working.step),
                   ("working", Some("t1"), Some("m1"), 2));
        assert_eq!(working.note.as_deref(), Some("task: Fix the retry"));
        assert_eq!(working.agent, "peer/harness-codex-s1", "the member's own agent id");
        assert_eq!(derive(&held, &session(now - RECENT.as_millis() as i64 - 1), Some(&claim()), false, now).state, "waiting",
                   "a quiet holder waits");
        held.stopped = true;
        assert_eq!(derive(&held, &fresh, Some(&claim()), false, now).state, "waiting", "a stopped holder waits");
        held.stopped = false;
        held.finished = Some(("t1".into(), "Fix the retry".into(), false, None));
        assert_eq!(derive(&held, &fresh, None, false, now).state, "done");
        held.finished = Some(("t1".into(), "Fix the retry".into(), true, Some("the build is red".into())));
        let failed = derive(&held, &fresh, None, false, now);
        assert_eq!((failed.state.as_str(), failed.blockers.clone()), ("blocked", vec!["the build is red".to_string()]));
        held.said = Some("waiting".into());
        assert_eq!(derive(&held, &fresh, None, false, now).state, "waiting", "what the session says wins");
        assert_eq!(derive(&held, &fresh, None, true, now).state, "done", "the end is done");
    }
}
