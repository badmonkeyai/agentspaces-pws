// Copyright 2026 Bad Monkey, Inc.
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

//! Biddable tasks (srad/developer-tools/harness-task-bidding.md). A biddable task is a `Task` in
//! `inbox` (`harness-bids` before 2026-12-30, srad/developer-tools/pws-inbox.md), tagged with when its bid window closes. While it is open, sessions bid with a `Bid` (minutes
//! of work, a confidence, one line on how). When the window closes, every resident that holds a bid of one of its
//! sessions takes the task for that session with the bid's score (`(100 - confidence) * 1000 + estimate`), an
//! `AUCTION` take (SPEC §7.4, AS-037) under one settle window: the claim lattice gives it to the lowest score, and
//! the winner holds it as a `task_claim` holds a task. A winner that lets its claim lapse loses the task to the
//! next bid. Finishing a bid task writes its review request, which the winner's session never takes and its harness
//! takes only after the bid review grace; a `reject` verdict returns the task to bidding for one more window.

use std::sync::Arc;
use std::time::Duration;

use agentspaces::space::{EntryId, Template};
use agentspaces::wire::cbor::{Map, Value as Cbor};
use serde_json::{Value, json};

use super::coord::{self, Publish, TASK_KEY, redact, task_view, text_tag};
use super::support::{iso_instant, now_millis};
use super::{Fail, Resident, Snapshot, lease};
use crate::records::{Bid, Record as _, Task};

/// When the bid window closes, epoch milliseconds (a text tag).
pub const CLOSES: &str = "bids.closes";
/// The bidding round: 1, or 2 after a reject returned the task to bidding.
pub const ROUND: &str = "bids.round";
/// The review request of a bid task names the task's key here, so the gate knows it.
pub const REVIEW_BID: &str = "review.bid";
/// The bid task's title and round on its review request, for a reject that returns it to bidding.
pub const REVIEW_TITLE: &str = "review.bid.title";
pub const REVIEW_ROUND: &str = "review.bid.round";
/// What a request asks for: `answer` (a written answer or report) or `change` (work in a repository).
pub const KIND: &str = "request.kind";
/// Who asked: a person's name at the PWS, a tool's name, or an agent id.
pub const FROM: &str = "request.from";
/// The peer that wrote the request; headless workers take only this machine's (srad/developer-tools/pws-inbox.md D5).
pub const ORIGIN: &str = "request.origin";
/// The kinds of request.
pub const KINDS: [&str; 2] = ["answer", "change"];

/// Who asked for a request, and what kind it is.
#[derive(Debug, Clone)]
pub struct Request {
    pub kind: String,
    pub from: String,
}

impl Request {
    /// A request from `session`'s agent; `kind` defaults to `change` when the session is in a repository.
    pub fn of(session: &Snapshot, kind: Option<String>, from: Option<String>) -> Result<Request, Fail> {
        let kind = kind.unwrap_or_else(|| if session.repo.is_some() { "change" } else { "answer" }.into());
        if !KINDS.contains(&kind.as_str()) {
            return Err(Fail::bad(format!("kind is answer or change, not {kind}")));
        }
        let from = from.filter(|f| !f.trim().is_empty()).unwrap_or_else(|| session.agent.clone());
        if from.chars().count() > 200 || from.chars().any(char::is_control) {
            return Err(Fail::bad("from is one line of at most 200 characters"));
        }
        Ok(Request { kind, from })
    }

    /// The request's tags as a finished request carries them on to its review, and back to bidding after a reject.
    pub fn tags_of(tags: &Map) -> Vec<(String, String)> {
        [KIND, FROM, ORIGIN].iter().filter_map(|k| text_tag(tags, k).map(|v| (k.to_string(), v))).collect()
    }
}
/// The default bid window, and its bounds.
pub const DEFAULT_WINDOW: Duration = Duration::from_secs(10 * 60);
pub const MIN_WINDOW: Duration = Duration::from_secs(60);
pub const MAX_WINDOW: Duration = Duration::from_secs(60 * 60);
/// How long a bid outlives its window: through a second award if the winner lets its claim lapse.
const BID_AFTER_CLOSE: Duration = Duration::from_secs(2 * 3600);
const READ_LIMIT: usize = 1_000;

fn space_name(resident: &Resident) -> String {
    resident.settings().spaces.inbox.clone()
}

fn number_tag(tags: &Map, key: &str) -> Option<i64> {
    text_tag(tags, key).and_then(|t| t.parse().ok())
}

/// When a bid task's window closes, epoch milliseconds (0 when the tag is missing: closed).
pub fn closes(view: &agentspaces::space::EntryView) -> i64 {
    number_tag(view.tags(), CLOSES).unwrap_or(0)
}

/// `task_publish` with `bidding`, `agentspaces ask`, or the PWS Inbox page: a request in the group's inbox, open to
/// bids for `window`. It must carry acceptance criteria, which the reviewer judges the finished work against.
pub async fn publish(resident: &Resident, session: &Snapshot, p: Publish, window: Duration, round: i64, request: Request)
                     -> Result<Value, Fail> {
    if p.acceptance.as_deref().is_none_or(|a| a.trim().is_empty()) {
        return Err(Fail::bad("a biddable task needs acceptance criteria: its reviewer judges the work against them"));
    }
    let closes = now_millis().saturating_add(i64::try_from(window.as_millis()).unwrap_or(i64::MAX));
    let mut tags = Map::new();
    tags.insert(Cbor::Text(CLOSES.into()), Cbor::Text(closes.to_string()));
    tags.insert(Cbor::Text(ROUND.into()), Cbor::Text(round.to_string()));
    tags.insert(Cbor::Text(KIND.into()), Cbor::Text(request.kind.clone()));
    tags.insert(Cbor::Text(FROM.into()), Cbor::Text(request.from.clone()));
    tags.insert(Cbor::Text(ORIGIN.into()), Cbor::Text(resident.fleet().peer().peer_id().to_string()));
    let mut out = coord::publish_in(resident, session, p, &space_name(resident), tags).await?;
    out["bidding"] = json!({"closes": iso_instant(closes), "windowSeconds": window.as_secs(), "round": round});
    out["request"] = json!({"kind": request.kind, "from": request.from});
    out["next"] = json!(format!("sessions bid with task_bid until {}; the task then goes to the best bid (the highest \
confidence, then the lowest estimate), and its finished work goes to a reviewer of another harness", iso_instant(closes)));
    Ok(out)
}

/// What `task_bid` offers.
#[derive(Debug, Default)]
pub struct Offer {
    pub estimate: i32,
    pub confidence: i32,
    pub approach: Option<String>,
    pub withdraw: bool,
}

/// `task_bid`: bids on the open biddable task `id` for `session`, once; or withdraws its bid.
pub async fn bid(resident: &Resident, session: &Snapshot, id: &str, offer: Offer) -> Result<Value, Fail> {
    let name = space_name(resident);
    let task = resident.fleet().space(&name).get_typed::<Task>(&EntryId::new(id)).await?
        .filter(|v| !v.view().completed() && v.view().expires_at_millis() > now_millis())
        .ok_or_else(|| Fail::not_found(format!("no open biddable task {id}: it was awarded, finished, or is not a bid task \
(task_list shows them under biddable)")))?;
    let key = text_tag(task.view().tags(), TASK_KEY).ok_or_else(|| Fail::internal("a bid task without its key"))?;
    let closes = closes(task.view());
    let space = resident.session_space(&session.session_id, &name).await?;
    let mine: Vec<_> = space.read_all_typed::<Bid>(&Template::of::<Bid>().tag_eq(TASK_KEY, key.clone()), READ_LIMIT).await?
        .into_iter().filter(|b| b.value().session == session.session_id).collect();
    if offer.withdraw {
        for b in &mine {
            space.cancel(b.view().entry_id()).await?;
        }
        return Ok(json!({"id": id, "withdrawn": mine.len()}));
    }
    if !mine.is_empty() {
        return Err(Fail::conflict(format!("this session already bid on {id}; withdraw that bid first (task_bid with withdraw) to bid again")));
    }
    let mut redactions = 0;
    let b = Bid {
        task: key.clone(),
        estimate: offer.estimate,
        confidence: offer.confidence,
        approach: redact(resident, offer.approach.as_deref(), &mut redactions),
        harness: Some(session.harness.clone()),
        session: session.session_id.clone(),
    };
    b.check().map_err(|e| Fail::bad(e.0))?;
    let left = u64::try_from(closes.saturating_sub(now_millis())).unwrap_or(0);
    let mut tags = Map::new();
    tags.insert(Cbor::Text(TASK_KEY.into()), Cbor::Text(key));
    let written = space.write(&b, lease(Duration::from_millis(left) + BID_AFTER_CLOSE), tags).await?;
    resident.shared_something(&session.session_id).await;
    let when = if closes > now_millis() { format!("when the window closes at {}", iso_instant(closes)) }
        else { "within a few seconds (the window has closed)".to_string() };
    Ok(json!({"id": id, "bid": written.as_str(), "score": b.score(), "closes": iso_instant(closes),
              "redactions": redactions,
              "next": format!("the award comes {when}; your next prompt says if you won, and the task is then claimed for you")}))
}

/// The open biddable tasks, soonest to close first, each with its bids and its state: `bidding` while the window is
/// open, `awarding` once it has closed and no bid holds it yet. An awarded task is claimed, so reads no longer list it.
pub async fn list(resident: &Resident, session: &Snapshot, repo: Option<&str>) -> Vec<Value> {
    let name = space_name(resident);
    let space = resident.fleet().space(&name);
    let Ok(mut tasks) = space.read_all_typed::<Task>(&Template::of::<Task>(), READ_LIMIT).await else { return Vec::new() };
    tasks.retain(|v| repo.is_none() || v.value().repo.as_deref() == repo);
    tasks.sort_by_key(|v| closes(v.view()));
    let bids = space.read_all_typed::<Bid>(&Template::of::<Bid>(), READ_LIMIT).await.unwrap_or_default();
    let now = now_millis();
    tasks.iter().map(|t| {
        let key = text_tag(t.view().tags(), TASK_KEY).unwrap_or_default();
        let closes = closes(t.view());
        let shown: Vec<Value> = bids.iter().filter(|b| b.value().task == key).map(|b| json!({
            "harness": b.value().harness, "estimate": b.value().estimate, "confidence": b.value().confidence,
            "approach": b.value().approach, "score": b.value().score(),
            "by": super::support::local_name(b.view().issuer()), "yours": b.value().session == session.session_id,
        })).collect();
        let mut out = task_view(resident, t.view(), t.value());
        out["closes"] = json!(iso_instant(closes));
        out["state"] = json!(if now < closes { "bidding" } else { "awarding" });
        out["round"] = json!(number_tag(t.view().tags(), ROUND).unwrap_or(1));
        out["kind"] = json!(text_tag(t.view().tags(), KIND));
        out["from"] = json!(text_tag(t.view().tags(), FROM));
        out["origin"] = json!(text_tag(t.view().tags(), ORIGIN));
        out["reopens"] = json!(text_tag(t.view().tags(), super::orders::REOPENS));
        out["yourBid"] = json!(shown.iter().any(|b| b["yours"] == true));
        out["bids"] = Value::Array(shown);
        out
    }).collect()
}

/// The award, on the resident's ticker: for every biddable task whose window has closed and that no bid holds, each
/// bid of one of this resident's sessions takes it with its score, once per bid. Every resident does the same for its
/// own sessions, so the claim lattice judges every bid that was made.
pub async fn award_due(resident: &Arc<Resident>) {
    let name = space_name(resident);
    let space = resident.fleet().space(&name);
    let now = now_millis();
    let Ok(tasks) = space.read_all_typed::<Task>(&Template::of::<Task>(), READ_LIMIT).await else { return };
    let due: Vec<_> = tasks.into_iter().filter(|t| closes(t.view()) <= now).collect();
    if due.is_empty() {
        return;
    }
    let Ok(bids) = space.read_all_typed::<Bid>(&Template::of::<Bid>(), READ_LIMIT).await else { return };
    let local: std::collections::HashSet<String> = resident.sessions().await.into_iter().map(|s| s.session_id).collect();
    let peer = resident.fleet().peer().peer_id().to_string();
    for t in due {
        let Some(key) = text_tag(t.view().tags(), TASK_KEY) else { continue };
        let id = t.view().entry_id().as_str().to_string();
        for b in bids.iter().filter(|b| b.value().task == key) {
            let session = b.value().session.clone();
            if !local.contains(&session) || !b.view().issuer().starts_with(&peer) {
                continue; // another resident awards its own sessions' bids
            }
            // A task listed here is free: never awarded, or its winner let its claim lapse (TB-07).
            if !resident.bid_attempt_begin(&id, &session, resident.settings().bid_settle).await {
                continue;
            }
            let (resident, id, key, title, score) =
                (resident.clone(), id.clone(), key.clone(), t.value().title.clone(), b.value().score());
            tokio::spawn(async move {
                let won = award(&resident, &session, &key, &title, score).await;
                resident.bid_attempt_end(&id, &session, won).await;
            });
        }
    }
}

/// One bid's take of a free biddable task; answers whether it won.
async fn award(resident: &Resident, session: &str, key: &str, title: &str, score: f64) -> bool {
    let settings = resident.settings();
    let Ok(space) = resident.session_space(session, &settings.spaces.inbox).await else { return false };
    let space = space.with_settle(settings.bid_settle).with_bid(score);
    let template = Template::of::<Task>().tag_eq(TASK_KEY, key.to_string());
    match space.take_typed::<Task>(&template, lease(settings.bid_claim_lease), Duration::ZERO).await {
        Ok(Some(taken)) => {
            let id = taken.entry_id().as_str().to_string();
            let expires = taken.taken().expires_at_millis();
            let (mission, step) = coord::mission_of(taken.entry().tags());
            resident.remember_claim(coord::Claim { session: session.to_string(), id: id.clone(), title: title.to_string(), expires,
                space: settings.spaces.inbox.clone(), mission, step, ..Default::default() }).await;
            super::status::write(resident, session, super::status::Moment::Claim).await;
            resident.note_bid_won(session, &id, title).await;
            tracing::info!(task = %id, session = %session, score, "bid task awarded");
            taken.release();
            true
        }
        Ok(None) => {
            tracing::info!(task = %key, session = %session, score, "a better bid took the bid task");
            false
        }
        Err(e) => {
            tracing::warn!(task = %key, error = %e, "the bid task's award failed");
            false
        }
    }
}

/// After a bid task's `task_update completed`: its review request, written as the winner's session, with the task's
/// acceptance criteria and the result's evidence, tagged so the gate keeps the winner off it.
#[allow(clippy::too_many_arguments)]
pub async fn request_review(resident: &Resident, session: &Snapshot, task_id: &str, task: &Task, key: &str, round: i64,
                            request: Vec<(String, String)>, summary: Option<&str>, artifacts: Vec<String>,
                            commits: Vec<String>, tests: Option<&str>) -> Result<Value, Fail> {
    let brief = format!("Confirm that the winner of bid task {task_id} did the work, against its acceptance criteria.\n\n\
The task: {}\n\nThe winner's report: {}\nTests: {}",
        task.brief.as_deref().unwrap_or(&task.title), summary.unwrap_or("(none)"), tests.unwrap_or("(none)"));
    let mut tags = Map::new();
    tags.insert(Cbor::Text(REVIEW_BID.into()), Cbor::Text(key.to_string()));
    tags.insert(Cbor::Text(REVIEW_TITLE.into()), Cbor::Text(task.title.chars().take(200).collect()));
    tags.insert(Cbor::Text(REVIEW_ROUND.into()), Cbor::Text(round.to_string()));
    for (k, v) in request {
        tags.insert(Cbor::Text(k), Cbor::Text(v));
    }
    super::reviews::request_tagged(resident, session, super::reviews::Request {
        title: format!("Review bid task: {}", task.title),
        brief,
        criteria: task.acceptance.clone(),
        artifacts,
        commits,
        reference: task.reference.clone(),
        task: Some(task_id.to_string()),
    }, tags).await
}

/// After a `reject` verdict on a bid task's review: the task returns to bidding for one more window, unless it was
/// already in its second round; then the publisher decides. Answers the new task, or `None`.
pub async fn return_to_bidding(resident: &Resident, reviewer: &Snapshot, request: &agentspaces::space::EntryView,
                               request_task: &Task, verdict_summary: &str) -> Option<Value> {
    let round = number_tag(request.tags(), REVIEW_ROUND).unwrap_or(1);
    if round >= 2 {
        return None;
    }
    let title = text_tag(request.tags(), REVIEW_TITLE).unwrap_or_else(|| request_task.title.clone());
    let p = Publish {
        title,
        brief: Some(format!("Returned to bidding after a review rejected the first winner's work: {verdict_summary}\n\n{}",
            request_task.brief.as_deref().unwrap_or(""))),
        requires: vec!["implement".into()],
        acceptance: request_task.acceptance.clone(),
        inputs: Vec::new(),
        reference: request_task.reference.clone(),
        parent: request_task.parent.clone(),
        ttl: None,
        space: None,
    };
    let request = Request {
        kind: text_tag(request.tags(), KIND).unwrap_or_else(|| "change".into()),
        from: text_tag(request.tags(), FROM).unwrap_or_else(|| reviewer.agent.clone()),
    };
    publish(resident, reviewer, p, DEFAULT_WINDOW, round + 1, request).await.ok()
}

/// The prompt lines about bidding: bids this session won since its last prompt, and open biddable tasks of its
/// repository it has not bid on.
pub async fn prompt_lines(resident: &Resident, session: &Snapshot) -> Vec<String> {
    let mut out = Vec::new();
    for (id, title) in resident.take_bids_won(&session.session_id).await {
        out.push(format!("- You won the bid on \"{title}\" (id {id}): it is claimed for you. Work it to its acceptance \
criteria and report with task_update; completing it asks a reviewer of another harness to confirm the work."));
    }
    let open: Vec<Value> = list(resident, session, session.repo.as_deref()).await.into_iter()
        .filter(|t| t["state"] == "bidding" && t["yourBid"] != true).take(2).collect();
    if !open.is_empty() {
        let shown: Vec<String> = open.iter().map(|t| format!("\"{}\" (id {}, closes {}, {} bid(s))",
            t["title"].as_str().unwrap_or(""), t["id"].as_str().unwrap_or(""),
            t["closes"].as_str().unwrap_or("").get(11..16).unwrap_or(""),
            t["bids"].as_array().map_or(0, Vec::len))).collect();
        out.push(format!("- Biddable tasks open: {}. If one fits what you are working on, task_bid it with an honest \
estimate (minutes) and confidence (0 to 100), and say how in one line.", shown.join("; ")));
    }
    out
}
