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

//! Checkpoints (D7): each session's latest state, written by the hooks without the model's help. The
//! `Stop` hook's turn and the `PreCompact` hook each write the session's `Checkpoint` (its last turn as the
//! summary, the tasks it holds, the files it edited) in `harness-checkpoints`, replacing the one before. A
//! session resumed or compacted gets its own back in its opening context, and a new session in the same
//! repository sees the latest ones of the others there.

use std::collections::BTreeSet;
use std::time::Duration;

use agentspaces::space::{EntryId, Template, TypedView};
use agentspaces::wire::cbor::{Map, Value as Cbor};

use super::support::{cap_chars, iso_instant, local_name, now_millis, stamp_order};
use super::{Fail, Resident, Snapshot, lease};
use crate::records::{Checkpoint, Record as _};

/// How long a checkpoint lasts.
pub const CHECKPOINT_TTL: Duration = Duration::from_secs(14 * 24 * 3600);
/// The most files a checkpoint names.
pub const MAX_FILES: usize = 50;
/// The most characters of the last turn a checkpoint keeps.
pub const MAX_SUMMARY: usize = 2_000;

/// What a session worked on, as its checkpoint says.
#[derive(Debug, Clone, Default)]
pub struct Work {
    /// Last native context delivered; local-only, never part of a fleet checkpoint.
    pub delivered_context: Option<String>,
    pub last_turn: Option<String>,
    pub touched: BTreeSet<String>,
    pub checkpoint: Option<EntryId>,
    /// Files edited since the session last left something for the group (a note, a task, a result).
    pub edits_since_shared: usize,
    /// The count at which the `Stop` gate last blocked, so it blocks once per batch of edits.
    pub blocked_at: Option<usize>,
    /// Whether the session was already asked, at an edit, to work through a task.
    pub task_nudged: bool,
    /// When the session last asked for a review (epoch millis), so a `changes` verdict after it stays open.
    pub review_requested: i64,
    /// The `changes` verdict the `Stop` gate last held the session back for, so it does so once per verdict.
    pub review_blocked: Option<String>,
}

/// The reason the `Stop` hook gives when it holds a session back to leave a note (D7).
pub fn stop_reason(session_id: &str, work: &Work, claimed: &[String]) -> String {
    let tasks = if claimed.is_empty() {
        String::new()
    } else {
        format!(" You also hold task(s) {}: report on them with task_update (progress, or completed with the evidence: \
artifacts, commits, tests) so the group knows where they stand.", claimed.join(", "))
    };
    let shown: Vec<&str> = work.touched.iter().rev().take(4).map(String::as_str).collect();
    format!("AgentSpaces: you changed {} file(s) this session ({}{}) and left nothing for the other agents in your \
group. Before stopping, put one short note with space_put: what changed, why, and what is left (tag it decision or \
howto if it will last; set path when it is about one file). If nothing here is worth keeping for others, say so in one \
line instead.{tasks} Then stop. If the agentspaces tools are not available in this session, put the note with the \
command instead: agentspaces note put --session {session_id} --title \"...\" --text \"...\" --tags decision",
        work.edits_since_shared, shown.join(", "), if work.touched.len() > shown.len() { ", ..." } else { "" },
        tasks = tasks)
}

/// Writes `session`'s checkpoint from its work so far, replacing the one before; nothing when the session
/// has neither a turn nor an edit yet.
pub async fn write(resident: &Resident, session: &Snapshot, work: &Work) -> Result<Option<EntryId>, Fail> {
    if work.last_turn.is_none() && work.touched.is_empty() {
        return Ok(None);
    }
    let summary = work.last_turn.as_deref().map(|t| cap_chars(t, MAX_SUMMARY));
    let summary = resident.redactor.redact(summary.as_deref()).text;
    let open_tasks: Vec<String> = resident.claims_of(&session.session_id).await.into_iter()
        .filter(|c| c.expires > now_millis()).map(|c| c.id).collect();
    let checkpoint = Checkpoint {
        session: session.session_id.clone(),
        summary,
        open_tasks,
        files: work.touched.iter().cloned().collect(),
        transcript_ref: None,
        tree_ref: None,
    };
    checkpoint.check().map_err(|e| Fail::bad(e.0))?;
    let space = resident.session_space(&session.session_id, &resident.settings().spaces.checkpoints).await?;
    let mut tags = Map::new();
    if let Some(repo) = &session.repo {
        tags.insert(Cbor::Text("repo".into()), Cbor::Text(repo.clone()));
    }
    tags.insert(Cbor::Text("harness".into()), Cbor::Text(session.harness.clone()));
    let id = space.write(&checkpoint, lease(CHECKPOINT_TTL), tags).await?;
    if let Some(old) = resident.swap_checkpoint(&session.session_id, Some(id.clone())).await {
        let _ = space.cancel(&old).await; // already gone is fine
    }
    Ok(Some(id))
}

async fn all(resident: &Resident) -> Vec<TypedView<Checkpoint>> {
    let space = resident.fleet().space(&resident.settings().spaces.checkpoints);
    let mut found = space.read_all_typed::<Checkpoint>(&Template::of::<Checkpoint>(), 500).await.unwrap_or_default();
    found.sort_by_key(|v| std::cmp::Reverse(stamp_order(v.view().issued())));
    found
}

fn line(v: &TypedView<Checkpoint>) -> String {
    let c = v.value();
    let mut out = format!("- {} ({}, {})", local_name(v.view().issuer()), c.session, iso_instant(stamp_order(v.view().issued()).0));
    if let Some(s) = &c.summary {
        let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect();
        out.push_str(&format!(": {one}"));
    }
    if !c.files.is_empty() {
        let shown: Vec<&str> = c.files.iter().take(6).map(String::as_str).collect();
        out.push_str(&format!(" | files: {}", shown.join(", ")));
    }
    if !c.open_tasks.is_empty() {
        out.push_str(&format!(" | holds tasks: {}", c.open_tasks.join(", ")));
    }
    out
}

/// The checkpoint lines for a session's opening context: its own latest (when it resumes), and the latest
/// of up to `others` other sessions in `repo`.
pub async fn context_lines(resident: &Resident, session_id: Option<&str>, repo: Option<&str>, others: usize)
                           -> (Option<String>, Vec<String>) {
    let found = all(resident).await;
    let own = session_id.and_then(|id| found.iter().find(|v| v.value().session == id)).map(line);
    let mut seen = BTreeSet::new();
    let mut lines = Vec::new();
    for v in &found {
        let session = &v.value().session;
        if Some(session.as_str()) == session_id || !seen.insert(session.clone()) {
            continue;
        }
        if repo.is_some() && v.view().tag("repo") != repo {
            continue;
        }
        if lines.len() < others {
            lines.push(line(v));
        }
    }
    (own, lines)
}
