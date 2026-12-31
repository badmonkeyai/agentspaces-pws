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

//! The owner's actions on a request (srad/developer-tools/pws-inbox.md §3.8). Only an entry's writer cancels it and
//! the wire has no un-claim (SPEC §7.4), so the PWS, the dev dashboard and the command line write an `Order` into
//! `inbox`, and a resident carries it out on its ticker: any resident while no bid holds the request, and only the
//! holder's resident once one does. A resident takes the order for a minute before it acts and completes it after, so
//! one resident acts on each.

use std::sync::Arc;
use std::time::Duration;

use agentspaces::space::{EntryId, EntryView, Template};
use agentspaces::wire::cbor::{Map, Value as Cbor};
use agentspaces::wire::filters::Matcher;
use serde_json::{Value, json};

use super::coord::{self, PARENT, PUBLISHER, TASK_KEY, text_tag};
use super::support::{iso_instant, now_millis};
use super::{Fail, Resident, Snapshot, lease};
use crate::records::{Bid, Order, Record as _, Reservation, Response, Result as TaskResult, Task};

/// How long an order waits for a resident to carry it out.
pub const TTL: Duration = Duration::from_secs(24 * 3600);
/// How long a resident holds an order while it acts on it.
const HOLD: Duration = Duration::from_secs(60);
/// The tag a reopened request carries: the request it reopens.
pub const REOPENS: &str = "request.reopens";
/// The window `extend` and `reopen` set when the order names none, in minutes.
pub const DEFAULT_MINUTES: i32 = 10;
const READ_LIMIT: usize = 1_000;
const HELD_WAIT: Duration = Duration::from_secs(2);

fn inbox(resident: &Resident) -> String {
    resident.settings().spaces.inbox.clone()
}

/// A request as the actions see it.
pub enum Found {
    /// No bid holds it; `bidding` while its window is open.
    Open { view: EntryView, task: Task, key: String, bidding: bool },
    /// A bid holds it.
    Held { view: EntryView, task: Task, key: String },
    /// It finished: its answer's state, and the request itself while the space still keeps it.
    Finished { state: String, request: Option<(EntryView, Task)> },
    /// No such request (or one an `extend` wrote again under a new id).
    Missing,
}

impl Found {
    /// The state's name, as the PWS shows it.
    pub fn label(&self) -> &str {
        match self {
            Found::Open { bidding: true, .. } => "bidding",
            Found::Open { .. } => "awarding",
            Found::Held { .. } => "awarded",
            Found::Finished { state, .. } => state,
            Found::Missing => "missing",
        }
    }
}

/// The actions a request in `state` allows (§3.8's table; one order at a time).
pub fn allowed(state: &str) -> &'static [&'static str] {
    match state {
        "bidding" | "awarding" => &[Order::EXTEND, Order::CANCEL],
        "awarded" => &[Order::RELEASE, Order::CANCEL],
        Response::UNVERIFIED => &[Order::ACCEPT, Order::REJECT],
        Response::CHANGES => &[Order::ACCEPT, Order::REJECT, Order::REOPEN],
        Response::REJECTED => &[Order::ACCEPT, Order::REOPEN],
        Response::VERIFIED => &[Order::REJECT, Order::REOPEN],
        Response::FAILED | Response::CANCELLED => &[Order::REOPEN],
        _ => &[],
    }
}

/// Finds the request `id`: open, held, finished (by its answer in the outbox), or missing.
pub async fn find(resident: &Resident, id: &str) -> Result<Found, Fail> {
    let space = resident.fleet().space(&inbox(resident));
    let entry = space.get_typed::<Task>(&EntryId::new(id)).await?;
    if let Some(e) = entry.as_ref().filter(|e| !e.view().completed() && e.view().expires_at_millis() > now_millis())
        && let Some(key) = text_tag(e.view().tags(), TASK_KEY)
    {
        // A read lists only the entries no claim holds.
        let open = space.read_all_typed::<Task>(&Template::of::<Task>().tag_eq(TASK_KEY, key.clone()), READ_LIMIT).await?
            .iter().any(|v| v.view().entry_id().as_str() == id);
        let (view, task) = (e.view().clone(), e.value().clone());
        return Ok(if open {
            let bidding = now_millis() < super::bids::closes(&view);
            Found::Open { view, task, key, bidding }
        } else {
            Found::Held { view, task, key }
        });
    }
    let request = entry.map(|e| (e.view().clone(), e.value().clone()));
    Ok(match super::outbox::newest(resident, id).await? {
        Some(answer) => Found::Finished { state: answer.state, request },
        None => Found::Missing,
    })
}

/// The orders on `id` that no resident has carried out yet (the owner's actions on the request, not on a session).
pub async fn pending(resident: &Resident, id: &str) -> Vec<Value> {
    let space = resident.fleet().space(&inbox(resident));
    let template = request_orders(id);
    space.read_all_typed::<Order>(&template, READ_LIMIT).await.unwrap_or_default().iter().map(|o| json!({
        "id": o.view().entry_id().as_str(), "action": o.value().action, "from": o.value().from,
        "reason": o.value().reason, "minutes": o.value().minutes,
        "at": iso_instant(super::support::stamp_order(o.view().issued()).0),
    })).collect()
}

/// What an order asks.
pub struct Ask {
    pub action: String,
    pub from: String,
    pub reason: Option<String>,
    pub minutes: i32,
}

/// Writes an order on request `id` as `session`, after checking that the request's state allows the action and that no
/// other order on it waits.
pub async fn issue(resident: &Resident, session: &Snapshot, id: &str, ask: Ask) -> Result<Value, Fail> {
    let mut redactions = 0;
    let order = Order {
        request: id.to_string(),
        action: ask.action,
        from: ask.from,
        reason: coord::redact(resident, ask.reason.as_deref(), &mut redactions),
        minutes: ask.minutes,
        session: None,
    };
    order.check().map_err(|e| Fail::bad(e.0))?;
    if !pending(resident, id).await.is_empty() {
        return Err(Fail::conflict(format!("an order on request {id} already waits for a resident")));
    }
    let found = find(resident, id).await?;
    if matches!(found, Found::Missing) {
        return Err(Fail::not_found(format!("no request {id} in the inbox or the outbox")));
    }
    let state = found.label().to_string();
    let actions = allowed(&state);
    if !actions.contains(&order.action.as_str()) {
        return Err(Fail::conflict(format!("a request that is {state} allows {}, not {}",
            if actions.is_empty() { "no action".to_string() } else { actions.join(", ") }, order.action)));
    }
    let mut tags = Map::new();
    if let Found::Open { key, .. } | Found::Held { key, .. } = &found {
        tags.insert(Cbor::Text(TASK_KEY.into()), Cbor::Text(key.clone()));
    }
    let space = resident.session_space(&session.session_id, &inbox(resident)).await?;
    let written = space.write(&order, lease(TTL), tags).await?;
    resident.shared_something(&session.session_id).await;
    Ok(json!({"order": written.as_str(), "request": id, "action": order.action, "state": state,
              "redactions": redactions,
              "next": "a resident carries the order out within a few seconds; the inbox shows the outcome"}))
}

/// The orders on request `id`: those that name no session.
fn request_orders(id: &str) -> Template {
    Template::of::<Order>().where_("request", Matcher::Eq(Cbor::Text(id.to_string()))).where_("session", Matcher::IsNull)
}

/// On the resident's ticker: carries out the orders this resident may act on. An order on a session goes to the
/// resident hosting that session, before any request is looked up (srad/developer-tools/pws-sfs-planner.md §3.11).
pub async fn carry_out(resident: &Arc<Resident>) {
    let space = resident.fleet().space(&inbox(resident));
    let Ok(orders) = space.read_all_typed::<Order>(&Template::of::<Order>(), READ_LIMIT).await else { return };
    for o in orders {
        if let Some(session) = o.value().session.clone() {
            carry_out_session(resident, &space, o.value(), &session).await;
            continue;
        }
        let id = o.value().request.clone();
        let Ok(found) = find(resident, &id).await else { continue };
        // Once a bid holds the request, only the holder's resident can end or release the claim.
        let holder = match &found {
            Found::Held { .. } => match resident.claim_holder(&id).await {
                Some(session) => Some(session),
                None => continue,
            },
            _ => None,
        };
        let template = request_orders(&id);
        let Ok(Some(taken)) = space.take_typed::<Order>(&template, lease(HOLD), Duration::ZERO).await else { continue };
        let order = taken.value().clone();
        let order_id = taken.entry_id().as_str().to_string();
        match act(resident, &order, &order_id, found, holder).await {
            Ok(Some(outcome)) => {
                tracing::info!(request = %id, action = %order.action, %outcome, "an owner's order was carried out");
                if let Err(e) = taken.complete(None, lease(HOLD), Map::new()).await {
                    tracing::warn!(request = %id, error = %e, "the carried-out order could not be completed");
                }
            }
            // Not now (the request changed hands in the moment): the hold lapses and the order is tried again.
            Ok(None) => taken.release(),
            Err(e) => {
                tracing::warn!(request = %id, action = %order.action, error = %e.message, "an owner's order failed");
                taken.release();
            }
        }
    }
}

/// Carries out an owner's order on `session` when this resident hosts it: the session is registered here, or (for
/// `unclaim`) this resident keeps its claim, or (for `unlock`) an agent of this peer wrote the reservation. Orders on
/// sessions another resident hosts are left for it.
async fn carry_out_session(resident: &Resident, space: &agentspaces::space::Space, order: &Order, session: &str) {
    let hosted = resident.find(session).await.is_some();
    let ours = hosted || match order.action.as_str() {
        Order::UNCLAIM => resident.claims_of(session).await.iter().any(|c| c.id == order.request),
        Order::UNLOCK => {
            let peer = resident.fleet().peer().peer_id().to_string();
            resident.fleet().space(&resident.settings().spaces.reservations).get_typed::<Reservation>(&EntryId::new(&order.request))
                .await.ok().flatten().is_some_and(|v| v.view().issuer().split('/').next() == Some(peer.as_str()))
        }
        _ => false,
    };
    if !ours {
        return;
    }
    let template = Template::of::<Order>().where_("request", Matcher::Eq(Cbor::Text(order.request.clone())))
        .where_("session", Matcher::Eq(Cbor::Text(session.to_string())));
    let Ok(Some(taken)) = space.take_typed::<Order>(&template, lease(HOLD), Duration::ZERO).await else { return };
    let order = taken.value().clone();
    let outcome = match order.action.as_str() {
        Order::NUDGE | Order::OFFER | Order::STOP => {
            let item = (order.action == Order::OFFER).then_some(order.request.as_str());
            super::keep::owner(resident, session, &order.action, item).await;
            Ok(Some(match order.action.as_str() {
                Order::NUDGE => format!("{session}'s next stop or prompt says to keep going"),
                Order::OFFER => format!("{session}'s next stop offers {}", order.request),
                _ => format!("keep going off for {session} until its next prompt"),
            }))
        }
        Order::UNLOCK => unlock(resident, &order, session).await,
        Order::UNCLAIM => unclaim(resident, &order, session).await,
        other => Ok(Some(format!("nothing done: {other} is not an action on a session"))),
    };
    match outcome {
        Ok(Some(outcome)) => {
            tracing::info!(session = %session, action = %order.action, %outcome, "an owner's order was carried out");
            if let Err(e) = taken.complete(None, lease(HOLD), Map::new()).await {
                tracing::warn!(session = %session, error = %e, "the carried-out order could not be completed");
            }
        }
        Ok(None) => taken.release(),
        Err(e) => {
            tracing::warn!(session = %session, action = %order.action, error = %e.message, "an owner's order failed");
            taken.release();
        }
    }
}

/// `unlock`: withdraws the session's reservation `request`, an automatic one included, as the agent that wrote it.
async fn unlock(resident: &Resident, order: &Order, session: &str) -> Result<Option<String>, Fail> {
    let name = resident.settings().spaces.reservations.clone();
    let id = EntryId::new(&order.request);
    let Some(entry) = resident.fleet().space(&name).get_typed::<Reservation>(&id).await? else {
        return Ok(Some(format!("nothing done: no reservation {}", order.request)));
    };
    if entry.value().session != session {
        return Ok(Some(format!("nothing done: reservation {} is session {}'s", order.request, entry.value().session)));
    }
    let local = super::support::local_name(entry.view().issuer()).to_string();
    resident.cancel_as(&local, &name, &id).await?;
    Ok(Some(format!("withdrew {} ({}) from {session}", entry.value().resource, order.request)))
}

/// `unclaim`: the session lets its take on the task, request or review `request` lapse, as an owner's `release` does
/// for a request: its bid is withdrawn, its claim forgotten, its renewals and finish refused, its worker run stopped.
async fn unclaim(resident: &Resident, order: &Order, session: &str) -> Result<Option<String>, Fail> {
    let id = order.request.clone();
    let settings = resident.settings();
    let kept = resident.claims_of(session).await.into_iter().find(|c| c.id == id);
    let mut names: Vec<String> = kept.iter().map(|c| c.space.clone()).filter(|s| !s.is_empty()).collect();
    for name in [&settings.spaces.tasks, &settings.spaces.inbox, &settings.spaces.reviews] {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    for name in names {
        let space = match resident.session_space(session, &name).await {
            Ok(space) => space,
            Err(_) => {
                let Some(agent) = kept.as_ref().map(|c| c.agent.clone()).filter(|a| !a.is_empty()) else { continue };
                let identity = resident.fleet().peer().agent_identity(&agent, "PT24H").await
                    .map_err(|e| Fail::internal(format!("cannot act as {agent}: {e}")))?;
                resident.fleet().space(&name).as_agent(identity)
            }
        };
        let Some(taken) = space.held(&EntryId::new(&id), HELD_WAIT).await? else { continue };
        let lapses = taken.expires_at_millis();
        let key = text_tag(taken.entry().tags(), TASK_KEY);
        taken.release();
        if name == settings.spaces.inbox
            && let Some(key) = key
        {
            let bids = space.read_all_typed::<Bid>(&Template::of::<Bid>().tag_eq(TASK_KEY, key), READ_LIMIT).await?;
            for b in bids.iter().filter(|b| b.value().session == session) {
                let _ = space.cancel(b.view().entry_id()).await;
            }
        }
        resident.release_claim(session, &id, lapses, &said(order, "Released")).await;
        resident.stop_worker(&id).await;
        return Ok(Some(format!("released {id} from {session}; the claim lapses at {}", iso_instant(lapses))));
    }
    Ok(Some(format!("nothing done: session {session} holds no {id} here")))
}

fn said(order: &Order, done: &str) -> String {
    match order.reason.as_deref().filter(|r| !r.trim().is_empty()) {
        Some(reason) => format!("{done} by {}: {reason}", order.from),
        None => format!("{done} by {}.", order.from),
    }
}

/// Carries out one order; answers what it did, or `None` to try again later.
async fn act(resident: &Resident, order: &Order, order_id: &str, found: Found, holder: Option<String>)
             -> Result<Option<String>, Fail> {
    let action = order.action.as_str();
    let label = found.label().to_string();
    if !allowed(&label).contains(&action) {
        return Ok(Some(format!("nothing done: a request that is {label} does not allow {action}")));
    }
    match (action, found) {
        (Order::CANCEL, Found::Held { view, task, .. }) => {
            let Some(session) = holder else { return Ok(None) };
            cancel_held(resident, order, order_id, &session, &view, &task).await
        }
        (Order::RELEASE, Found::Held { key, .. }) => {
            let Some(session) = holder else { return Ok(None) };
            release_held(resident, order, &session, &key).await
        }
        (Order::CANCEL, Found::Open { view, task, key, .. }) => cancel_open(resident, order, order_id, &view, &task, &key).await,
        (Order::EXTEND, Found::Open { view, task, key, .. }) => extend(resident, order, &view, &task, &key).await,
        (Order::REOPEN, Found::Finished { request: Some((view, task)), .. }) => reopen(resident, order, &view, &task).await,
        (Order::REOPEN, Found::Finished { request: None, .. }) =>
            Ok(Some("nothing done: the space no longer keeps the request's text; issue a new request".into())),
        (Order::ACCEPT | Order::REJECT, Found::Finished { request, .. }) => decide(resident, order, order_id, request).await,
        _ => Ok(Some(format!("nothing done: {action} does not apply to a request that is {label}"))),
    }
}

/// The tags a finished request's `Result` carries, as `task_update` writes them.
fn result_tags(view: &EntryView, task: &Task) -> Map {
    let mut tags = Map::new();
    tags.insert(Cbor::Text(PUBLISHER.into()), Cbor::Text(view.issuer().to_string()));
    if let Some(parent) = &task.parent {
        tags.insert(Cbor::Text(PARENT.into()), Cbor::Text(parent.clone()));
    }
    if let Some(key) = text_tag(view.tags(), TASK_KEY) {
        tags.insert(Cbor::Text(TASK_KEY.into()), Cbor::Text(key));
    }
    tags.insert(Cbor::Text("task.title".into()), Cbor::Text(task.title.chars().take(200).collect()));
    for (k, v) in super::bids::Request::tags_of(view.tags()) {
        tags.insert(Cbor::Text(k), Cbor::Text(v));
    }
    tags
}

fn cancelled_result(id: &str, order: &Order) -> TaskResult {
    TaskResult {
        task: id.to_string(),
        status: "failed".into(),
        summary: Some(said(order, "Cancelled")),
        artifacts: Vec::new(),
        commits: Vec::new(),
        tests: None,
        review: None,
    }
}

async fn cancelled_answer(resident: &Resident, order: &Order, order_id: &str, id: &str, title: &str, by: &str,
                          harness: Option<String>) -> Result<(), Fail> {
    super::outbox::replace(resident, Response {
        request: id.to_string(),
        title: title.chars().take(200).collect(),
        state: Response::CANCELLED.into(),
        answer: Some(said(order, "Cancelled")),
        artifacts: Vec::new(),
        commits: Vec::new(),
        by: by.to_string(),
        harness,
        reviewer: Some(order.from.chars().take(200).collect()),
        verdict: order.reason.clone(),
        order: Some(order_id.to_string()),
    }).await.map(|_| ())
}

async fn cancel_held(resident: &Resident, order: &Order, order_id: &str, session: &str, view: &EntryView, task: &Task)
                     -> Result<Option<String>, Fail> {
    let id = view.entry_id().as_str().to_string();
    let space = resident.session_space(session, &inbox(resident)).await?;
    let Some(taken) = space.held(&EntryId::new(&id), HELD_WAIT).await? else { return Ok(None) };
    taken.complete_with(&cancelled_result(&id, order), lease(coord::RESULT_TTL), result_tags(view, task)).await?;
    resident.forget_claim(session, &id).await;
    resident.stop_worker(&id).await;
    let holder = resident.find(session).await;
    cancelled_answer(resident, order, order_id, &id, &task.title,
        &holder.as_ref().map_or_else(|| session.to_string(), |h| h.agent.clone()),
        holder.map(|h| h.harness)).await?;
    Ok(Some(format!("cancelled while {session} held it")))
}

async fn cancel_open(resident: &Resident, order: &Order, order_id: &str, view: &EntryView, task: &Task, key: &str)
                     -> Result<Option<String>, Fail> {
    let id = view.entry_id().as_str().to_string();
    let space = resident.fleet().space(&inbox(resident));
    let template = Template::of::<Task>().tag_eq(TASK_KEY, key.to_string());
    let Some(taken) = space.take_typed::<Task>(&template, lease(HOLD), Duration::ZERO).await? else { return Ok(None) };
    taken.complete_with(&cancelled_result(&id, order), lease(coord::RESULT_TTL), result_tags(view, task)).await?;
    cancelled_answer(resident, order, order_id, &id, &task.title, &order.from, None).await?;
    Ok(Some("cancelled before any bid held it".into()))
}

/// The holder's resident lets the claim lapse: it withdraws the winner's bid, forgets the claim, refuses the winner's
/// renewals and finish, and stops a worker run. The request goes to the next bid when the claim lapses (TB-07).
async fn release_held(resident: &Resident, order: &Order, session: &str, key: &str) -> Result<Option<String>, Fail> {
    let id = order.request.clone();
    let space = resident.session_space(session, &inbox(resident)).await?;
    let Some(taken) = space.held(&EntryId::new(&id), HELD_WAIT).await? else { return Ok(None) };
    let lapses = taken.expires_at_millis();
    taken.release();
    let bids = space.read_all_typed::<Bid>(&Template::of::<Bid>().tag_eq(TASK_KEY, key.to_string()), READ_LIMIT).await?;
    for b in bids.iter().filter(|b| b.value().session == session) {
        let _ = space.cancel(b.view().entry_id()).await;
    }
    resident.release_claim(session, &id, lapses, &said(order, "Released")).await;
    resident.stop_worker(&id).await;
    Ok(Some(format!("released from {session}; the claim lapses at {}", iso_instant(lapses))))
}

/// Writes `task` again with `tags`, under a new id, as the resident.
async fn write_again(resident: &Resident, task: &Task, tags: Map) -> Result<String, Fail> {
    let space = resident.fleet().space(&inbox(resident));
    Ok(space.write(task, lease(coord::TASK_TTL), tags).await?.as_str().to_string())
}

fn window(order: &Order) -> i64 {
    let minutes = if order.minutes > 0 { order.minutes } else { DEFAULT_MINUTES };
    now_millis().saturating_add(i64::from(minutes) * 60_000)
}

fn with(mut tags: Map, key: &str, value: String) -> Map {
    tags.insert(Cbor::Text(key.into()), Cbor::Text(value));
    tags
}

/// The request written again with a new window: its key, round, kind, `from` and `origin` kept, so its bids count.
async fn extend(resident: &Resident, order: &Order, view: &EntryView, task: &Task, key: &str)
                -> Result<Option<String>, Fail> {
    let space = resident.fleet().space(&inbox(resident));
    let template = Template::of::<Task>().tag_eq(TASK_KEY, key.to_string());
    let Some(taken) = space.take_typed::<Task>(&template, lease(HOLD), Duration::ZERO).await? else { return Ok(None) };
    let closes = window(order);
    let tags = with(view.tags().clone(), super::bids::CLOSES, closes.to_string());
    let written = write_again(resident, task, tags).await?;
    taken.complete(None, lease(HOLD), Map::new()).await?;
    Ok(Some(format!("bidding again until {} as request {written}", iso_instant(closes))))
}

/// A new round of a finished request: its text, kind and `from`, a new key, and the request it reopens.
async fn reopen(resident: &Resident, order: &Order, view: &EntryView, task: &Task) -> Result<Option<String>, Fail> {
    let old = view.entry_id().as_str().to_string();
    let round = text_tag(view.tags(), super::bids::ROUND).and_then(|r| r.parse::<i64>().ok()).unwrap_or(1) + 1;
    let closes = window(order);
    let mut tags = with(view.tags().clone(), TASK_KEY, coord::random_key());
    tags = with(tags, super::bids::CLOSES, closes.to_string());
    tags = with(tags, super::bids::ROUND, round.to_string());
    tags = with(tags, REOPENS, old);
    let mut again = task.clone();
    again.brief = Some(format!("{}\n\n{}", said(order, "Reopened"), task.brief.as_deref().unwrap_or(&task.title)));
    let written = write_again(resident, &again, tags).await?;
    Ok(Some(format!("reopened as request {written}, round {round}, bidding until {}", iso_instant(closes))))
}

/// The owner's verdict on a finished request's answer, which is final; a review still open for it closes with it.
async fn decide(resident: &Resident, order: &Order, order_id: &str, request: Option<(EntryView, Task)>)
                -> Result<Option<String>, Fail> {
    let Some(mut answer) = super::outbox::newest(resident, &order.request).await? else { return Ok(None) };
    let (state, verdict, done) = if order.action == Order::ACCEPT {
        (Response::VERIFIED, "approve", "Accepted")
    } else {
        (Response::REJECTED, "reject", "Rejected")
    };
    answer.state = state.into();
    answer.reviewer = Some(order.from.chars().take(200).collect());
    answer.verdict = Some(said(order, done));
    answer.order = Some(order_id.to_string());
    super::outbox::replace(resident, answer).await?;
    let key = request.as_ref().and_then(|(view, _)| text_tag(view.tags(), TASK_KEY));
    let mut closed = 0;
    if let Some(key) = key {
        let reviews = resident.fleet().space(&resident.settings().spaces.reviews);
        let template = Template::of::<Task>().tag_eq(super::bids::REVIEW_BID, key);
        while let Some(taken) = reviews.take_typed::<Task>(&template, lease(HOLD), Duration::ZERO).await? {
            let result = TaskResult {
                task: taken.entry_id().as_str().to_string(),
                status: "completed".into(),
                summary: Some(said(order, done)),
                artifacts: Vec::new(),
                commits: Vec::new(),
                tests: None,
                review: Some(verdict.into()),
            };
            let mut tags = Map::new();
            tags.insert(Cbor::Text(PUBLISHER.into()), Cbor::Text(taken.entry().issuer().to_string()));
            tags.insert(Cbor::Text(super::reviews::REVIEWED_TASK.into()), Cbor::Text(order.request.clone()));
            taken.complete_with(&result, lease(coord::RESULT_TTL), tags).await?;
            closed += 1;
        }
    }
    Ok(Some(format!("{} by the owner; {closed} open review(s) closed", state)))
}
