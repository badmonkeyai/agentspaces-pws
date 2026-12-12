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

//! Shared memory (Java `NoteService` and `NoteIndex`, harness D5): a note is written as its session's
//! agent with secrets redacted, an `operationId` makes a write idempotent, and a search ranks the
//! notes by meaning with the hashing embedder over each note's title, text, tags, and path, compound
//! tokens expanded.

use std::time::{Duration, Instant};

use agentspaces::space::{EntryId, Template, TypedView};
use agentspaces::wire::cbor::{Map, Value as Cbor};
use serde_json::{Value, json};

use super::support::{cosine, embed, expand, iso_instant, local_name, stamp_order};
use super::{lease, Fail, Resident, Snapshot};
use crate::records::{Note, Record as _};

/// The most notes the index reads.
pub const MAX_ENTRIES: usize = 10_000;

/// What a write asks.
#[derive(Debug, Clone, Default)]
pub struct Put {
    pub title: Option<String>,
    pub text: Option<String>,
    pub tags: Vec<String>,
    pub refs: Vec<String>,
    pub path: Option<String>,
    pub key: Option<String>,
    pub ttl: Option<Duration>,
    pub operation_id: Option<String>,
    /// A created space (D13) to write it in instead of the notes space.
    pub space: Option<String>,
}

/// A write's outcome: the note as read back, and how many secrets were redacted.
#[derive(Debug, Clone, PartialEq)]
pub struct Written {
    pub note: Value,
    pub redactions: usize,
}

/// The JSON of one note with its provenance (Java `NoteService.View.toMap`).
pub fn view(entry: &TypedView<Note>, score: f64) -> Value {
    let n = entry.value();
    let v = entry.view();
    let mut map = json!({
        "id": v.entry_id().as_str(),
        "title": n.title,
        "text": n.text,
        "tags": n.tags,
        "refs": n.refs,
        "repo": n.repo,
        "path": n.path,
        "key": n.key,
        "harness": n.harness,
        "session": n.session,
        "agent": local_name(v.issuer()),
        "agentId": v.issuer(),
        "issued": iso_instant(stamp_order(v.issued()).0),
        "attestation": v.attestation().as_str(),
    });
    if score > 0.0 {
        map["score"] = json!((score * 1_000.0).round() / 1_000.0);
    }
    map
}

/// Writes a note as `session`'s agent; answers the note, its redaction count, and whether it repeats an
/// earlier write of the same operation id.
/// How long a note tagged `decision` or `howto` lasts when no ttl is given.
pub const LASTING_TTL: Duration = Duration::from_secs(180 * 86_400);

pub async fn put(resident: &Resident, session: &Snapshot, put: Put) -> Result<(Written, bool), Fail> {
    let op_key = put.operation_id.as_ref().map(|op| format!("{}|{op}", session.session_id));
    // One lock across the check, the write, and the remembering, as the Java OperationLog.once is
    // synchronized: a retry of an operation in flight waits for it and answers its note.
    let mut state = resident.state.lock().await;
    if let Some(key) = &op_key
        && let Some(seen) = state.operations.as_mut().and_then(|log| log.seen(key, Instant::now()))
    {
        return Ok((seen, true));
    }
    let settings = resident.settings();
    // Decisions and how-tos stay useful for months; the rest keeps the default (30 days).
    let lasting = put.tags.iter().any(|t| t == "decision" || t == "howto");
    let ttl = put.ttl.unwrap_or(if lasting { LASTING_TTL.min(settings.note_max_ttl) } else { settings.note_ttl });
    if ttl < Duration::from_secs(60) || ttl > settings.note_max_ttl {
        return Err(Fail::bad(format!("ttl must be between 1 minute and {}",
                                     super::support::java_duration(settings.note_max_ttl))));
    }
    let title = put.title.ok_or_else(|| Fail::bad("title"))?;
    let redactor = &resident.redactor;
    let title = redactor.redact(Some(&title));
    let text = redactor.redact(put.text.as_deref());
    let mut redactions = title.count + text.count;
    let mut refs = Vec::new();
    for r in &put.refs {
        let redacted = redactor.redact(Some(r));
        redactions += redacted.count;
        refs.push(redacted.text.unwrap_or_default());
    }
    let note = Note {
        key: put.key,
        title: title.text.unwrap_or_default(),
        text: text.text,
        tags: put.tags,
        refs,
        repo: session.repo.clone(),
        path: put.path,
        session: Some(session.session_id.clone()),
        harness: Some(session.harness.clone()),
    };
    note.check().map_err(|e| Fail::bad(e.0))?;
    let at = state.find(&session.session_id)
        .ok_or_else(|| Fail::internal(format!("session {} is not registered", session.session_id)))?;
    let space_name = put.space.clone().unwrap_or_else(|| settings.spaces.notes.clone());
    let space = resident.space(&space_name).as_agent(state.sessions[at].bound.identity().clone());
    let mut tags = Map::new();
    tags.insert(Cbor::Text("harness".into()), Cbor::Text(session.harness.clone()));
    if let Some(repo) = &session.repo {
        tags.insert(Cbor::Text("repo".into()), Cbor::Text(repo.clone()));
    }
    let id = space.write(&note, lease(ttl), tags).await?;
    let written = get_in(resident, &space_name, id.as_str()).await.ok_or_else(|| Fail::internal("the note just written is not readable"))?;
    let written = Written { note: written, redactions };
    if let Some(key) = op_key
        && let Some(log) = state.operations.as_mut()
    {
        log.remember(key, written.clone(), Instant::now());
    }
    drop(state);
    resident.shared_something(&session.session_id).await;
    Ok((written, false))
}

async fn current(resident: &Resident, space: &str) -> Vec<TypedView<Note>> {
    let space = resident.fleet().space(space);
    space.read_all_typed::<Note>(&Template::of::<Note>(), MAX_ENTRIES).await.unwrap_or_default()
}

/// The text a note is ranked by (Java `NoteRanking.textOf`): its title, text, tags, and path, expanded.
pub fn text_of(note: &Note) -> String {
    expand(&format!("{}\n{}\n{}\n{}", note.title, note.text.as_deref().unwrap_or(""), note.tags.join(" "),
                    note.path.as_deref().unwrap_or("")))
}

/// Ranks `vectors` (each note's embedding of [`text_of`], newest first) against `query` (Java
/// `NoteRanking.rank`): the indices and scores of the notes scoring above 0, best first, ties in the
/// order given. `vectors/harness-behaviour.json` pins the outcome.
pub fn rank(query: &str, vectors: &[&[f64]]) -> Vec<(usize, f64)> {
    let q = embed(&expand(query));
    let mut hits: Vec<(usize, f64)> =
        vectors.iter().enumerate().map(|(i, v)| (i, cosine(&q, v))).filter(|(_, score)| *score > 0.0).collect();
    // A stable sort, as Java's List.sort: equal scores keep the newest-first order.
    hits.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    hits
}

/// The notes ranked by meaning against `query` (newest first without one), with every tag of `tags`
/// and of `repo` when given, at most `limit` (10 by default, the configured most at most).
pub async fn search(resident: &Resident, query: Option<&str>, tags: &[String], repo: Option<&str>,
                    limit: i64) -> Vec<Value> {
    search_in(resident, &resident.settings().spaces.notes, query, tags, repo, limit).await
}

/// [`search`] over the notes of `space` (the notes space, or a created one).
pub async fn search_in(resident: &Resident, space: &str, query: Option<&str>, tags: &[String], repo: Option<&str>,
                       limit: i64) -> Vec<Value> {
    let bounded = (if limit <= 0 { 10 } else { limit as usize }).min(resident.settings().note_max_results).max(1);
    let mut entries: Vec<TypedView<Note>> = current(resident, space)
        .await
        .into_iter()
        .filter(|e| {
            let n = e.value();
            repo.is_none_or(|r| n.repo.as_deref() == Some(r)) && tags.iter().all(|t| n.tags.contains(t))
        })
        .collect();
    entries.sort_by_key(|e| std::cmp::Reverse(stamp_order(e.view().issued())));
    let Some(query) = query.filter(|q| !q.trim().is_empty()) else {
        return entries.iter().take(bounded).map(|e| view(e, 0.0)).collect();
    };
    let vectors: Vec<Vec<f64>> = {
        let mut state = resident.state.lock().await;
        let all = current_ids(&entries);
        state.vectors.retain(|id, _| all.contains(id));
        entries
            .iter()
            .map(|e| {
                state.vectors.entry(e.entry_id().as_str().to_string()).or_insert_with(|| embed(&text_of(e.value()))).clone()
            })
            .collect()
    };
    let refs: Vec<&[f64]> = vectors.iter().map(Vec::as_slice).collect();
    rank(query, &refs).into_iter().take(bounded).map(|(i, score)| view(&entries[i], score)).collect()
}

fn current_ids(entries: &[TypedView<Note>]) -> std::collections::HashSet<String> {
    entries.iter().map(|e| e.entry_id().as_str().to_string()).collect()
}

/// One note by its id.
pub async fn get(resident: &Resident, id: &str) -> Option<Value> {
    get_in(resident, &resident.settings().spaces.notes, id).await
}

/// Withdraws a note written on this machine (by an agent of this resident's peer), as the agent that wrote
/// it, whether or not its session still runs; a note from another machine is that machine's to withdraw.
pub async fn withdraw(resident: &Resident, id: &str) -> Result<Value, Fail> {
    let entry_id = EntryId::new(id);
    // A note lives in the notes space, or in the open data space.
    let spaces = [resident.settings().spaces.notes.clone(), resident.settings().spaces.data.clone()];
    let mut found = live_in(resident, &spaces, &entry_id).await?;
    if found.is_none() {
        // Just started (or just joined), this replica may not hold it yet: ask the group once.
        for space in &spaces {
            let _ = resident.fleet().space(space).pull().await;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        found = live_in(resident, &spaces, &entry_id).await?;
    }
    let (space, entry) = found.ok_or_else(|| Fail::not_found(format!("no such note: {id}")))?;
    let space = &space;
    let issuer = entry.issuer().to_string();
    let peer = resident.fleet().peer().peer_id().to_string();
    let Some(local) = issuer.strip_prefix(&format!("{peer}/")) else {
        return Err(Fail::conflict(format!("note {id} was written by {issuer}, on another machine; only it can withdraw it")));
    };
    resident.cancel_as(local, space, &entry_id).await?;
    Ok(json!({"id": id, "withdrawn": true, "by": local}))
}

/// The first of `spaces` where `id` is live, with the entry.
async fn live_in(resident: &Resident, spaces: &[String], id: &EntryId)
                 -> Result<Option<(String, agentspaces::space::EntryView)>, Fail> {
    for space in spaces {
        if let Some(entry) = resident.fleet().space(space).get(id).await?
            .filter(|e| !e.completed() && e.expires_at_millis() > super::support::now_millis())
        {
            return Ok(Some((space.clone(), entry)));
        }
    }
    Ok(None)
}

/// [`get`] from `space`.
pub async fn get_in(resident: &Resident, space: &str, id: &str) -> Option<Value> {
    let space = resident.fleet().space(space);
    // Only a note that is still available, as the Java index finds it: `get` answers an entry in any state
    // (withdrawn and lapsed included, until its tombstone is collected), so it is looked for among the
    // available entries.
    let available = space.read_all_typed::<Note>(&Template::of::<Note>(), MAX_ENTRIES).await.ok()?;
    available.iter().find(|e| e.view().entry_id().as_str() == id).map(|e| view(e, 0.0))
}
