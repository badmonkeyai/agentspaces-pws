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

//! Review requests: one agent asks for its work to be reviewed, and another takes the review. A request
//! is a `Task` in `harness-reviews` (what to check, the criteria, artifact roots, commits), tagged with the
//! requesting harness and session; a reviewer claims it by taking it, so one agent reviews it; the verdict
//! is the `Result` the take completes with, its `review` field `approve`, `changes`, or `comment`, which
//! reaches the requester's inbox.
//!
//! Harnesses review each other's work first: for `review_grace` (a minute) after a request, only a session
//! of another harness may take it; then any session, the one that asked included, so a request no other
//! harness takes still gets a review (marked a self-review).

use std::time::Duration;

use agentspaces::space::{EntryId, Template};
use agentspaces::wire::cbor::{Map, Value as Cbor};
use serde_json::{Value, json};

use super::coord::{TASK_KEY, PUBLISHER, redact, result_view, task_view, text_tag, random_key};
use super::support::{iso_instant, now_millis, stamp_order};
use super::{Fail, Resident, Snapshot, lease};
use crate::records::{Record as _, Result as TaskResult, Task};

/// The tag naming the harness that asked for the review.
pub const BY_HARNESS: &str = "review.harness";
/// The tag naming the session that asked.
pub const BY_SESSION: &str = "review.session";
/// The verdicts a review gives.
pub const VERDICTS: [&str; 3] = ["approve", "changes", "comment"];
/// The verdict that fails a bid task's work and returns the task to bidding (srad/harness-task-bidding.md §3.4).
pub const REJECT: &str = "reject";
/// The tag on a verdict naming the task the review was for (the request's `parent`), when it names one.
pub const REVIEWED_TASK: &str = "review.task";
const REQUEST_TTL: Duration = Duration::from_secs(3 * 24 * 3600);
const CLAIM_LEASE: Duration = Duration::from_secs(30 * 60);
const RESULT_TTL: Duration = super::coord::RESULT_TTL;

/// What `review_request` asks for.
#[derive(Debug, Default)]
pub struct Request {
    pub title: String,
    pub brief: String,
    pub criteria: Option<String>,
    pub artifacts: Vec<String>,
    pub commits: Vec<String>,
    pub reference: Option<String>,
    pub task: Option<String>,
}

fn space(resident: &Resident) -> &str {
    &resident.settings().spaces.reviews
}

fn own(view: &agentspaces::space::EntryView, session: &Snapshot) -> bool {
    text_tag(view.tags(), BY_SESSION).as_deref() == Some(session.session_id.as_str())
}

/// Whether a request is a bid task's review (srad/harness-task-bidding.md §3.4).
fn bid_review(view: &agentspaces::space::EntryView) -> bool {
    text_tag(view.tags(), super::bids::REVIEW_BID).is_some()
}

/// When `session` may take a request: at once for a session of another harness; when the grace ends for
/// the requesting harness's sessions, the requester included. A bid task's review is never the winner's, and its
/// harness waits the longer bid review grace.
fn claimable_from(resident: &Resident, view: &agentspaces::space::EntryView, session: &Snapshot) -> i64 {
    let asked = stamp_order(view.issued()).0;
    let bid = bid_review(view);
    if bid && own(view, session) {
        return i64::MAX;
    }
    let same_harness = text_tag(view.tags(), BY_HARNESS).as_deref() == Some(session.harness.as_str());
    let grace = if bid { resident.settings().bid_review_grace } else { resident.settings().review_grace };
    if same_harness || own(view, session) { asked + grace.as_millis() as i64 } else { asked }
}

fn request_view(resident: &Resident, view: &agentspaces::space::EntryView, task: &Task, session: &Snapshot) -> Value {
    let mut out = task_view(resident, view, task);
    out["requestedBy"] = json!(text_tag(view.tags(), BY_HARNESS));
    out["requestedBySession"] = json!(text_tag(view.tags(), BY_SESSION));
    if own(view, session) {
        out["yours"] = json!(true);
    }
    let at = claimable_from(resident, view, session);
    out["claimable"] = if at == i64::MAX { json!("never: the winner does not review its own bid task") }
        else if at <= now_millis() { json!("now") }
        else { json!(format!("after {} (left to another harness first)", iso_instant(at))) };
    if bid_review(view) {
        out["bidTask"] = json!(true);
    }
    out
}

/// `review_request`: asks the group to review this session's work.
pub async fn request(resident: &Resident, session: &Snapshot, r: Request) -> Result<Value, Fail> {
    request_tagged(resident, session, r, Map::new()).await
}

/// [`request`] with `extra` tags besides the request's own (a bid task's review names its task).
pub async fn request_tagged(resident: &Resident, session: &Snapshot, r: Request, extra: Map) -> Result<Value, Fail> {
    let mut redactions = 0;
    let task = Task {
        title: redact(resident, Some(&r.title), &mut redactions).unwrap_or_default(),
        brief: redact(resident, Some(&r.brief), &mut redactions),
        requires: vec!["review".into()],
        harness: None,
        repo: session.repo.clone(),
        reference: r.reference,
        acceptance: redact(resident, r.criteria.as_deref(), &mut redactions),
        inputs: r.artifacts.into_iter().chain(r.commits).collect(),
        parent: r.task,
    };
    task.check().map_err(|e| Fail::bad(e.0))?;
    let review_space = resident.session_space(&session.session_id, space(resident)).await?;
    let mut tags = extra;
    tags.insert(Cbor::Text(TASK_KEY.into()), Cbor::Text(random_key()));
    tags.insert(Cbor::Text(BY_HARNESS.into()), Cbor::Text(session.harness.clone()));
    tags.insert(Cbor::Text(BY_SESSION.into()), Cbor::Text(session.session_id.clone()));
    if let Some(repo) = &session.repo {
        tags.insert(Cbor::Text("repo".into()), Cbor::Text(repo.clone()));
    }
    let id = review_space.write(&task, lease(REQUEST_TTL), tags).await?;
    let written = review_space.get_typed::<Task>(&id).await?.ok_or_else(|| Fail::internal("the request is not readable"))?;
    resident.shared_something(&session.session_id).await;
    resident.note_review_request(&session.session_id).await;
    let mut out = request_view(resident, written.view(), written.value(), session);
    out["redactions"] = json!(redactions);
    out["next"] = json!(format!("another harness's session may take it now; after {} s any session may, this one \
included: carry on with other work, and if review_list shows it still open then, claim it and review the work yourself \
with fresh eyes. The verdict reaches task_inbox", resident.settings().review_grace.as_secs()));
    Ok(out)
}

/// `review_list`: the open review requests, newest first, each saying whether this session may take it.
pub async fn list(resident: &Resident, session: &Snapshot, repo: Option<&str>) -> Result<Value, Fail> {
    let mut found = resident.fleet().space(space(resident)).read_all_typed::<Task>(&Template::of::<Task>(), 500).await?;
    found.retain(|v| repo.is_none() || v.value().repo.as_deref() == repo);
    found.sort_by_key(|v| std::cmp::Reverse(stamp_order(v.view().issued())));
    let requests: Vec<Value> = found.iter().map(|v| request_view(resident, v.view(), v.value(), session)).collect();
    Ok(json!({"requests": requests}))
}

/// The requests this session may take now, its own last: what each prompt mentions.
pub async fn claimable(resident: &Resident, session: &Snapshot) -> Vec<Value> {
    let mut now: Vec<Value> = match list(resident, session, session.repo.as_deref()).await {
        Ok(all) => all["requests"].as_array().cloned().unwrap_or_default().into_iter()
            .filter(|r| r["claimable"] == "now").collect(),
        Err(_) => Vec::new(),
    };
    now.sort_by_key(|r| r["yours"] == true);
    now
}

/// `review_claim`: takes the review request `id` for this session; refused for its own request, and, while
/// the grace lasts, for a session of the requesting harness.
pub async fn claim(resident: &Resident, session: &Snapshot, id: &str) -> Result<Value, Fail> {
    let review_space = resident.session_space(&session.session_id, space(resident)).await?;
    let entry = review_space.get_typed::<Task>(&EntryId::new(id)).await?
        .filter(|v| !v.view().completed() && v.view().expires_at_millis() > now_millis())
        .ok_or_else(|| Fail::not_found(format!("no open review request {id}")))?;
    let at = claimable_from(resident, entry.view(), session);
    if at == i64::MAX {
        return Err(Fail::conflict("this is the review of your own bid task: a reviewer of another harness confirms it"));
    }
    if at > now_millis() {
        return Err(Fail::conflict(format!(
            "left to another harness's session first; this session may take it after {}", iso_instant(at))));
    }
    let self_review = own(entry.view(), session);
    let key = text_tag(entry.view().tags(), TASK_KEY).ok_or_else(|| Fail::internal("a review request without its key"))?;
    let taken = review_space
        .take_typed::<Task>(&Template::of::<Task>().tag_eq(TASK_KEY, key), lease(CLAIM_LEASE), Duration::from_secs(5))
        .await?
        .ok_or_else(|| Fail::conflict(format!("review {id} was taken by another agent")))?;
    let mut out = request_view(resident, taken.entry(), taken.value(), session);
    out["claimed"] = json!(true);
    if self_review {
        out["selfReview"] = json!(true);
    }
    out["claimExpires"] = json!(iso_instant(taken.taken().expires_at_millis()));
    out["next"] = json!("check the work against the criteria (fetch the artifacts, read the commits, run the tests), then \
review_complete with a verdict: approve, changes, or comment");
    taken.release();
    Ok(out)
}

/// `review_complete`: gives the verdict on a review this session took; it reaches the requester's inbox.
pub async fn complete(resident: &Resident, session: &Snapshot, id: &str, verdict: &str, summary: &str,
                      findings: Vec<String>) -> Result<Value, Fail> {
    // An owner's order released the review from this session (an `unclaim`): its claim is left to lapse.
    if let Some(why) = resident.released_from(id, &session.session_id).await {
        return Err(Fail::conflict(why));
    }
    let review_space = resident.session_space(&session.session_id, space(resident)).await?;
    let taken = review_space.held(&EntryId::new(id), Duration::from_secs(2)).await?
        .ok_or_else(|| Fail::conflict(format!("this session does not hold review {id}: claim it first, or its claim lapsed")))?;
    let bid = bid_review(taken.entry());
    if !VERDICTS.contains(&verdict) && !(bid && verdict == REJECT) {
        return Err(Fail::bad(format!("verdict is one of {}{}", VERDICTS.join(", "),
            if bid { ", or reject (a bid task: back to bidding)" } else { "" })));
    }
    // The request's own fields, read before the take completes it: the task it was for names the verdict (so a
    // reader ties a verdict to a bid task), and a reject returns a bid task to bidding.
    let request = review_space.get_typed::<Task>(&EntryId::new(id)).await.ok().flatten()
        .map(|v| (v.view().clone(), v.value().clone()));
    let for_task = request.as_ref().and_then(|(_, t)| t.parent.clone());
    // An owner's order already decided the request's answer (pws-inbox.md §3.8): a reject returns nothing to bidding.
    let decided = match &for_task {
        Some(task) => super::outbox::newest(resident, task).await?.is_some_and(|r| r.order.is_some()),
        None => false,
    };
    let request_task = if bid && verdict == REJECT && !decided { request } else { None };
    let publisher = taken.entry().issuer().to_string();
    let mut redactions = 0;
    let result = TaskResult {
        task: id.to_string(),
        status: "completed".into(),
        summary: redact(resident, Some(summary), &mut redactions),
        artifacts: findings,
        commits: Vec::new(),
        tests: None,
        review: Some(verdict.to_string()),
    };
    result.check().map_err(|e| Fail::bad(e.0))?;
    let mut tags = Map::new();
    tags.insert(Cbor::Text(PUBLISHER.into()), Cbor::Text(publisher));
    if let Some(task) = &for_task {
        tags.insert(Cbor::Text(REVIEWED_TASK.into()), Cbor::Text(task.clone()));
    }
    let written = taken.complete_with(&result, lease(RESULT_TTL), tags).await?;
    resident.shared_something(&session.session_id).await;
    super::keep::finished(resident, &session.session_id).await;
    let mut out = json!({"id": id, "verdict": verdict, "result": written.as_str(), "redactions": redactions});
    // A verdict on a request's work goes into its answer in the outbox (srad/developer-tools/pws-inbox.md §3.5).
    if let Some(task) = &for_task
        && let Some(state) = super::outbox::verdict(resident, session, task, verdict, summary).await?
    {
        out["answer"] = json!(state);
    }
    if let Some((view, request)) = request_task {
        out["returnedToBidding"] = match super::bids::return_to_bidding(resident, session, &view, &request, summary).await {
            Some(task) => task["id"].clone(),
            None => json!("no: it failed in its second round; its publisher decides what next"),
        };
    }
    Ok(out)
}

/// The latest verdict on this session's requests when it asks for changes and the session has not asked for a
/// review since: work that is not reviewed until a verdict approves it, which each prompt says until then.
pub async fn changes_open(resident: &Resident, session: &Snapshot) -> Option<Value> {
    let found = resident.fleet().space(space(resident))
        .read_all_typed::<TaskResult>(&Template::of::<TaskResult>(), 500).await.ok()?;
    let latest = found.iter()
        .filter(|v| text_tag(v.view().tags(), PUBLISHER).as_deref() == Some(session.agent_id.as_str()))
        .max_by_key(|v| stamp_order(v.view().issued()))?;
    // Asked again: through this resident since it started, or a request of the session's still open in the space.
    let open_request = resident.fleet().space(space(resident))
        .read_all_typed::<Task>(&Template::of::<Task>().tag_eq(BY_SESSION, session.session_id.clone()), 100).await
        .ok().and_then(|all| all.iter().map(|v| stamp_order(v.view().issued()).0).max()).unwrap_or(0);
    let asked_again = resident.review_requested(&session.session_id).await.max(open_request);
    (latest.value().review.as_deref() == Some("changes") && stamp_order(latest.view().issued()).0 > asked_again)
        .then(|| result_view(latest.view(), latest.value()))
}

/// The `Stop` gate's reason to hold a session back, once per verdict, while the last review of its work asks for
/// changes and it has not asked for a review of the fix: a prompt line alone was read and passed over in a live
/// run, where the session called the work ready to merge.
pub async fn stop_reason(resident: &Resident, session: &Snapshot) -> Option<String> {
    let open = changes_open(resident, session).await?;
    let verdict = open["id"].as_str()?.to_string();
    if !resident.review_gate_once(&session.session_id, &verdict).await {
        return None;
    }
    let request = open["task"].as_str().unwrap_or("");
    Some(format!("Before you stop: the last review of your work (request {request}, by {}) asked for changes, and no \
review of the fix has been requested. If you fixed what it names, review_request the fix now (name the fix commits and \
request {request}, keep the criteria) and tell the user the work waits on that review. If not, tell the user it still \
needs the changes. Do not call it ready, done, or mergeable until a verdict approves it.",
        open["by"].as_str().unwrap_or("the reviewer")))
}

/// The verdicts on this session's requests, for its inbox.
pub async fn verdicts_for(resident: &Resident, session: &Snapshot) -> Vec<Value> {
    let Ok(found) = resident.fleet().space(space(resident))
        .read_all_typed::<TaskResult>(&Template::of::<TaskResult>(), 500).await else { return Vec::new() };
    found.iter()
        .filter(|v| text_tag(v.view().tags(), PUBLISHER).as_deref() == Some(session.agent_id.as_str()))
        .map(|v| result_view(v.view(), v.value()))
        .collect()
}
