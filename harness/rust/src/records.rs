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

//! The harness records (agentspaces-harness.md D4 and D12), byte for byte as the Java
//! `agentspaces-harness-records` module writes them: each is a map of its fields in the order the Java
//! record declares its components, under the schema name `aspace:harness/<Name>@1`.
//! `vectors/harness-golden.json` pins every record's bytes, and this crate's tests read every vector.
//!
//! A list the Java record holds as null is written as an empty list, so the Rust fields are `Vec`s and a
//! null or missing list reads as empty. [`Record::check`] holds a value to the bounds the Java record's
//! constructor holds it to.

use std::collections::BTreeMap;

use agentspaces::Entry;
use serde::{Deserialize, Deserializer, Serialize};

/// The prefix of every harness schema name.
pub const NAMESPACE: &str = "aspace:harness/";

/// The longest short text (an id, a path, a name), in UTF-16 units as Java counts them.
pub const MAX_SHORT: usize = 1_024;
/// The longest text (a body, a summary).
pub const MAX_TEXT: usize = 16_384;
/// The most items a list holds.
pub const MAX_ITEMS: usize = 256;

/// Why a record is out of bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordError(pub String);

impl std::fmt::Display for RecordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RecordError {}

/// A harness record: an entry with the Java record's bounds.
pub trait Record: Entry {
    /// The record's simple name, such as `Note`.
    const NAME: &'static str;

    /// Whether the value is within the bounds the Java record's constructor checks.
    fn check(&self) -> std::result::Result<(), RecordError>;
}

fn bounded(value: Option<&str>, field: &str, max: usize) -> std::result::Result<(), RecordError> {
    match value {
        Some(v) if v.encode_utf16().count() > max => {
            Err(RecordError(format!("{field} is longer than {max} characters")))
        }
        _ => Ok(()),
    }
}

fn short(value: Option<&str>, field: &str) -> std::result::Result<(), RecordError> {
    bounded(value, field, MAX_SHORT)
}

fn text(value: Option<&str>, field: &str) -> std::result::Result<(), RecordError> {
    bounded(value, field, MAX_TEXT)
}

fn required(value: &str, field: &str) -> std::result::Result<(), RecordError> {
    if value.trim().is_empty() {
        return Err(RecordError(format!("{field} must not be blank")));
    }
    short(Some(value), field)
}

fn list(values: &[String], field: &str) -> std::result::Result<(), RecordError> {
    if values.len() > MAX_ITEMS {
        return Err(RecordError(format!("{field} holds more than {MAX_ITEMS} items")));
    }
    values.iter().try_for_each(|v| short(Some(v), &format!("{field} item")))
}

/// A null or missing list reads as empty, as the Java record's constructor makes it.
fn null_as_empty<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<String>, D::Error> {
    Ok(Option::<Vec<String>>::deserialize(d)?.unwrap_or_default())
}

macro_rules! schema {
    ($name:literal) => {
        concat!("aspace:harness/", $name, "@1")
    };
}

/// A decision or discovery shared across harnesses (D5).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Note@1")]
pub struct Note {
    pub key: Option<String>,
    pub title: String,
    pub text: Option<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub tags: Vec<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub refs: Vec<String>,
    pub repo: Option<String>,
    pub path: Option<String>,
    pub session: Option<String>,
    pub harness: Option<String>,
}

impl Record for Note {
    const NAME: &'static str = "Note";

    fn check(&self) -> std::result::Result<(), RecordError> {
        short(self.key.as_deref(), "key")?;
        required(&self.title, "title")?;
        text(self.text.as_deref(), "text")?;
        list(&self.tags, "tags")?;
        list(&self.refs, "refs")?;
        short(self.repo.as_deref(), "repo")?;
        short(self.path.as_deref(), "path")?;
        short(self.session.as_deref(), "session")?;
        short(self.harness.as_deref(), "harness")
    }
}

/// A unit of work a session offers to another (D6).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Task@1")]
pub struct Task {
    pub title: String,
    pub brief: Option<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub requires: Vec<String>,
    pub harness: Option<String>,
    pub repo: Option<String>,
    #[serde(rename = "ref")]
    pub reference: Option<String>,
    pub acceptance: Option<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub inputs: Vec<String>,
    pub parent: Option<String>,
}

impl Record for Task {
    const NAME: &'static str = "Task";

    fn check(&self) -> std::result::Result<(), RecordError> {
        required(&self.title, "title")?;
        text(self.brief.as_deref(), "brief")?;
        list(&self.requires, "requires")?;
        short(self.harness.as_deref(), "harness")?;
        short(self.repo.as_deref(), "repo")?;
        short(self.reference.as_deref(), "ref")?;
        text(self.acceptance.as_deref(), "acceptance")?;
        list(&self.inputs, "inputs")?;
        short(self.parent.as_deref(), "parent")
    }
}

/// A task's progress: `percent` from 0 to 100, or -1 when unknown.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Progress@1")]
pub struct Progress {
    pub task: String,
    pub note: Option<String>,
    pub percent: i32,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub artifacts: Vec<String>,
}

impl Record for Progress {
    const NAME: &'static str = "Progress";

    fn check(&self) -> std::result::Result<(), RecordError> {
        required(&self.task, "task")?;
        text(self.note.as_deref(), "note")?;
        if !(-1..=100).contains(&self.percent) {
            return Err(RecordError(format!("percent must be -1 or 0 to 100: {}", self.percent)));
        }
        list(&self.artifacts, "artifacts")
    }
}

/// A task's outcome: `status` is `completed` or `failed`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Result@1")]
pub struct Result {
    pub task: String,
    pub status: String,
    pub summary: Option<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub artifacts: Vec<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub commits: Vec<String>,
    pub tests: Option<String>,
    pub review: Option<String>,
}

impl Record for Result {
    const NAME: &'static str = "Result";

    fn check(&self) -> std::result::Result<(), RecordError> {
        required(&self.task, "task")?;
        if self.status != "completed" && self.status != "failed" {
            return Err(RecordError(format!("status must be completed or failed: {}", self.status)));
        }
        text(self.summary.as_deref(), "summary")?;
        list(&self.artifacts, "artifacts")?;
        list(&self.commits, "commits")?;
        text(self.tests.as_deref(), "tests")?;
        text(self.review.as_deref(), "review")
    }
}

/// A session's bid on a biddable task (srad/harness-task-bidding.md §3.2): minutes of work, how sure the bidder is
/// that it meets the acceptance criteria, and one line on how. `task` is the task's key (`task.key` tag).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Bid@1")]
pub struct Bid {
    pub task: String,
    pub estimate: i32,
    pub confidence: i32,
    pub approach: Option<String>,
    pub harness: Option<String>,
    pub session: String,
}

impl Bid {
    /// The longest estimate, in minutes.
    pub const MAX_ESTIMATE: i32 = 480;
    /// The longest approach, in characters.
    pub const MAX_APPROACH: usize = 280;

    /// The bid of the `AUCTION` take this bid becomes: confidence first, then the estimate; lower wins.
    pub fn score(&self) -> f64 {
        f64::from(100 - self.confidence) * 1000.0 + f64::from(self.estimate)
    }
}

impl Record for Bid {
    const NAME: &'static str = "Bid";

    fn check(&self) -> std::result::Result<(), RecordError> {
        required(&self.task, "task")?;
        if !(1..=Self::MAX_ESTIMATE).contains(&self.estimate) {
            return Err(RecordError(format!("estimate must be 1 to {} minutes: {}", Self::MAX_ESTIMATE, self.estimate)));
        }
        if !(0..=100).contains(&self.confidence) {
            return Err(RecordError(format!("confidence must be 0 to 100: {}", self.confidence)));
        }
        if self.approach.as_deref().is_some_and(|a| a.chars().count() > Self::MAX_APPROACH) {
            return Err(RecordError(format!("approach holds more than {} characters", Self::MAX_APPROACH)));
        }
        short(self.harness.as_deref(), "harness")?;
        required(&self.session, "session")?;
        short(Some(&self.session), "session")
    }
}

/// One count a tool posts to the group's `metrics` space (srad/harness-task-bidding.md §3.5): what it counts, whose
/// count it is, the day (`YYYY-MM-DD`, UTC), and the count so far that day. A poster writes the newest count and
/// cancels the one before it, so a reader keeps the newest entry for each name, source and day.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Metric@1")]
pub struct Metric {
    pub name: String,
    pub source: String,
    pub day: String,
    pub value: i64,
    pub unit: Option<String>,
}

impl Record for Metric {
    const NAME: &'static str = "Metric";

    fn check(&self) -> std::result::Result<(), RecordError> {
        required(&self.name, "name")?;
        required(&self.source, "source")?;
        required(&self.day, "day")?;
        let b = self.day.as_bytes();
        let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
        if b.len() != 10 || b[4] != b'-' || b[7] != b'-' || !digits(0..4) || !digits(5..7) || !digits(8..10) {
            return Err(RecordError(format!("day must be YYYY-MM-DD: {}", self.day)));
        }
        short(self.unit.as_deref(), "unit")
    }
}

/// The group's answer to one request from its inbox (srad/developer-tools/pws-inbox.md §3.5), in the `outbox` space.
/// The resident writes it when the request completes or fails, and replaces it when the reviewer's verdict arrives.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Response@1")]
pub struct Response {
    pub request: String,
    pub title: String,
    pub state: String,
    pub answer: Option<String>,
    pub artifacts: Vec<String>,
    pub commits: Vec<String>,
    pub by: String,
    pub harness: Option<String>,
    pub reviewer: Option<String>,
    pub verdict: Option<String>,
    /// The [`Order`] that decided it (an owner's cancel, accept or reject, pws-inbox.md §3.8): such an answer is final.
    pub order: Option<String>,
}

impl Response {
    /// Done, and no reviewer has confirmed it yet.
    pub const UNVERIFIED: &'static str = "unverified";
    /// A reviewer of another harness approved it.
    pub const VERIFIED: &'static str = "verified";
    /// A reviewer asked for changes.
    pub const CHANGES: &'static str = "changes";
    /// A reviewer rejected it; the request went back for another round.
    pub const REJECTED: &'static str = "rejected";
    /// The work failed, or the run that took it ended without finishing.
    pub const FAILED: &'static str = "failed";
    /// An owner's order cancelled the request before it finished.
    pub const CANCELLED: &'static str = "cancelled";
    /// Every state.
    pub const STATES: [&'static str; 6] =
        [Self::UNVERIFIED, Self::VERIFIED, Self::CHANGES, Self::REJECTED, Self::FAILED, Self::CANCELLED];
}

impl Record for Response {
    const NAME: &'static str = "Response";

    fn check(&self) -> std::result::Result<(), RecordError> {
        required(&self.request, "request")?;
        required(&self.title, "title")?;
        required(&self.state, "state")?;
        if !Self::STATES.contains(&self.state.as_str()) {
            return Err(RecordError(format!(
                "state must be unverified, verified, changes, rejected, failed or cancelled: {}", self.state)));
        }
        text(self.answer.as_deref(), "answer")?;
        list(&self.artifacts, "artifacts")?;
        list(&self.commits, "commits")?;
        required(&self.by, "by")?;
        short(self.harness.as_deref(), "harness")?;
        short(self.reviewer.as_deref(), "reviewer")?;
        text(self.verdict.as_deref(), "verdict")?;
        short(self.order.as_deref(), "order")
    }
}

/// An owner's action on one request in the group's `inbox` (srad/developer-tools/pws-inbox.md §3.8). Only an entry's
/// writer cancels it and the wire has no un-claim, so the PWS, the dev dashboard and the command line write an order
/// and a resident carries it out: one resident, the holder's once a bid holds the request.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Order@1")]
pub struct Order {
    /// The request's entry id in `inbox`.
    pub request: String,
    /// One of [`Order::ACTIONS`].
    pub action: String,
    /// Who asked, as `request.from` names a requester.
    pub from: String,
    pub reason: Option<String>,
    /// For `extend` and `reopen`: the new bidding window in minutes (1 to 60); 0 for the default.
    pub minutes: i32,
    /// For the session actions (srad/developer-tools/pws-sfs-planner.md §3.11): the session the resident hosting it
    /// acts for. `request` then names what the order acts on: the session itself for `nudge` and `stop`, the offered
    /// item for `offer`, the reservation for `unlock`, the claimed task or review for `unclaim`.
    #[serde(default)]
    pub session: Option<String>,
}

impl Order {
    pub const CANCEL: &'static str = "cancel";
    pub const EXTEND: &'static str = "extend";
    pub const RELEASE: &'static str = "release";
    pub const REOPEN: &'static str = "reopen";
    pub const ACCEPT: &'static str = "accept";
    pub const REJECT: &'static str = "reject";
    pub const NUDGE: &'static str = "nudge";
    pub const OFFER: &'static str = "offer";
    pub const STOP: &'static str = "stop";
    pub const UNLOCK: &'static str = "unlock";
    pub const UNCLAIM: &'static str = "unclaim";
    /// The actions on a request in `inbox`.
    pub const REQUEST_ACTIONS: [&'static str; 6] =
        [Self::CANCEL, Self::EXTEND, Self::RELEASE, Self::REOPEN, Self::ACCEPT, Self::REJECT];
    /// The actions on a session, carried out by the resident hosting it.
    pub const SESSION_ACTIONS: [&'static str; 5] =
        [Self::NUDGE, Self::OFFER, Self::STOP, Self::UNLOCK, Self::UNCLAIM];
    /// Every action.
    pub const ACTIONS: [&'static str; 11] = [Self::CANCEL, Self::EXTEND, Self::RELEASE, Self::REOPEN, Self::ACCEPT,
        Self::REJECT, Self::NUDGE, Self::OFFER, Self::STOP, Self::UNLOCK, Self::UNCLAIM];

    /// Whether the resident hosting a session carries this order out, not the request's holder.
    pub fn for_session(&self) -> bool {
        Self::SESSION_ACTIONS.contains(&self.action.as_str())
    }
    /// The longest window an order sets, in minutes.
    pub const MAX_MINUTES: i32 = 60;
}

impl Record for Order {
    const NAME: &'static str = "Order";

    fn check(&self) -> std::result::Result<(), RecordError> {
        required(&self.request, "request")?;
        required(&self.action, "action")?;
        if !Self::ACTIONS.contains(&self.action.as_str()) {
            return Err(RecordError(format!("action must be one of {}: {}", Self::ACTIONS.join(", "), self.action)));
        }
        short(self.session.as_deref(), "session")?;
        let named = self.session.as_deref().is_some_and(|s| !s.trim().is_empty());
        if self.for_session() && !named {
            return Err(RecordError(format!("a {} order names its session", self.action)));
        }
        if !self.for_session() && self.session.is_some() {
            return Err(RecordError(format!("a {} order acts on a request and names no session", self.action)));
        }
        required(&self.from, "from")?;
        text(self.reason.as_deref(), "reason")?;
        if !(0..=Self::MAX_MINUTES).contains(&self.minutes) {
            return Err(RecordError(format!("minutes must be between 0 and {}: {}", Self::MAX_MINUTES, self.minutes)));
        }
        Ok(())
    }
}

/// One member's position on the group's active mission, in the PWS's `status` space
/// (srad/developer-tools/pws-sfs-planner.md §3.3): one per member, replaced on each write, under a 15-minute lease.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Status@1")]
pub struct Status {
    pub agent: String,
    /// The harness, or `sfs` for the planner and the SME.
    pub harness: String,
    pub session: Option<String>,
    /// The [`Mission`]'s entry id.
    pub mission: Option<String>,
    pub task: Option<String>,
    /// The plan step the task is, or 0.
    pub step: i32,
    /// One of [`Status::STATES`].
    pub state: String,
    pub note: Option<String>,
    pub next: Option<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub blockers: Vec<String>,
}

impl Status {
    pub const WORKING: &'static str = "working";
    pub const BLOCKED: &'static str = "blocked";
    pub const WAITING: &'static str = "waiting";
    pub const IDLE: &'static str = "idle";
    pub const DONE: &'static str = "done";
    /// Every state.
    pub const STATES: [&'static str; 5] = [Self::WORKING, Self::BLOCKED, Self::WAITING, Self::IDLE, Self::DONE];
}

impl Record for Status {
    const NAME: &'static str = "Status";

    fn check(&self) -> std::result::Result<(), RecordError> {
        required(&self.agent, "agent")?;
        required(&self.harness, "harness")?;
        short(self.session.as_deref(), "session")?;
        short(self.mission.as_deref(), "mission")?;
        short(self.task.as_deref(), "task")?;
        if self.step < 0 {
            return Err(RecordError(format!("step must not be negative: {}", self.step)));
        }
        required(&self.state, "state")?;
        if !Self::STATES.contains(&self.state.as_str()) {
            return Err(RecordError(format!("state must be working, blocked, waiting, idle or done: {}", self.state)));
        }
        short(self.note.as_deref(), "note")?;
        short(self.next.as_deref(), "next")?;
        list(&self.blockers, "blockers")
    }
}

/// The execution of one SRAD by the group, in the `plans` space (srad/developer-tools/pws-sfs-planner.md §3.1).
/// The plan's steps are core `PlanStep` entries tagged `plan.mission` with this entry's id.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Mission@1")]
#[serde(rename_all = "camelCase")]
pub struct Mission {
    pub title: String,
    /// Repository-relative path of the SRAD.
    pub srad: String,
    /// SHA-256 of the SRAD's text when the plan was made.
    pub digest: Option<String>,
    /// The plan's revision, from 1 (0 while drafting).
    pub revision: i32,
    /// One of [`Mission::STATES`].
    pub state: String,
    pub request: Option<String>,
    pub owner: String,
    pub keep_going: bool,
    /// The most steps open at once, 1 to [`Mission::MAX_WIDTH`]; 0 for [`Mission::DEFAULT_WIDTH`].
    pub width: i32,
    pub summary: Option<String>,
}

impl Mission {
    pub const DRAFTING: &'static str = "drafting";
    pub const PROPOSED: &'static str = "proposed";
    pub const APPROVED: &'static str = "approved";
    pub const RUNNING: &'static str = "running";
    pub const PAUSED: &'static str = "paused";
    pub const DONE: &'static str = "done";
    pub const STOPPED: &'static str = "stopped";
    pub const FAILED: &'static str = "failed";
    /// Every state, in the order a mission moves through them.
    pub const STATES: [&'static str; 8] = [Self::DRAFTING, Self::PROPOSED, Self::APPROVED, Self::RUNNING, Self::PAUSED,
        Self::DONE, Self::STOPPED, Self::FAILED];
    pub const DEFAULT_WIDTH: i32 = 4;
    pub const MAX_WIDTH: i32 = 16;

    /// The steps open at once, with the default applied.
    pub fn effective_width(&self) -> i32 {
        if self.width == 0 { Self::DEFAULT_WIDTH } else { self.width }
    }
}

impl Record for Mission {
    const NAME: &'static str = "Mission";

    fn check(&self) -> std::result::Result<(), RecordError> {
        required(&self.title, "title")?;
        required(&self.srad, "srad")?;
        short(self.digest.as_deref(), "digest")?;
        if self.revision < 0 {
            return Err(RecordError(format!("revision must not be negative: {}", self.revision)));
        }
        required(&self.state, "state")?;
        if !Self::STATES.contains(&self.state.as_str()) {
            return Err(RecordError(format!("state must be one of {:?}: {}", Self::STATES, self.state)));
        }
        short(self.request.as_deref(), "request")?;
        required(&self.owner, "owner")?;
        if !(0..=Self::MAX_WIDTH).contains(&self.width) {
            return Err(RecordError(format!("width must be between 0 and {}: {}", Self::MAX_WIDTH, self.width)));
        }
        text(self.summary.as_deref(), "summary")
    }
}

/// Something a mission step's work found that the plan did not expect, in the `plans` space
/// (srad/developer-tools/pws-sfs-planner.md §3.9).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Deviation@1")]
pub struct Deviation {
    /// The [`Mission`]'s entry id.
    pub mission: String,
    /// The step it was found on, or 0 for the mission as a whole.
    pub step: i32,
    pub task: Option<String>,
    /// One of [`Deviation::KINDS`].
    pub kind: String,
    pub note: String,
    pub proposal: Option<String>,
    pub by: String,
    /// One of [`Deviation::STATES`].
    pub state: String,
    /// The revision that answers it once planned, else 0.
    pub revision: i32,
    pub reason: Option<String>,
}

impl Deviation {
    pub const NEW_WORK: &'static str = "new-work";
    pub const BLOCKER: &'static str = "blocker";
    pub const DESIGN_CHANGE: &'static str = "design-change";
    pub const DEFECT: &'static str = "defect";
    pub const SCOPE_CUT: &'static str = "scope-cut";
    /// Every kind.
    pub const KINDS: [&'static str; 5] = [Self::NEW_WORK, Self::BLOCKER, Self::DESIGN_CHANGE, Self::DEFECT, Self::SCOPE_CUT];
    pub const OPEN: &'static str = "open";
    pub const NOTED: &'static str = "noted";
    pub const PLANNED: &'static str = "planned";
    pub const DECLINED: &'static str = "declined";
    /// Every state.
    pub const STATES: [&'static str; 4] = [Self::OPEN, Self::NOTED, Self::PLANNED, Self::DECLINED];
}

impl Record for Deviation {
    const NAME: &'static str = "Deviation";

    fn check(&self) -> std::result::Result<(), RecordError> {
        required(&self.mission, "mission")?;
        if self.step < 0 {
            return Err(RecordError(format!("step must not be negative: {}", self.step)));
        }
        short(self.task.as_deref(), "task")?;
        required(&self.kind, "kind")?;
        if !Self::KINDS.contains(&self.kind.as_str()) {
            return Err(RecordError(format!("kind must be one of {:?}: {}", Self::KINDS, self.kind)));
        }
        if self.note.trim().is_empty() {
            return Err(RecordError("note must not be blank".into()));
        }
        text(Some(&self.note), "note")?;
        text(self.proposal.as_deref(), "proposal")?;
        required(&self.by, "by")?;
        required(&self.state, "state")?;
        if !Self::STATES.contains(&self.state.as_str()) {
            return Err(RecordError(format!("state must be one of {:?}: {}", Self::STATES, self.state)));
        }
        if self.revision < 0 {
            return Err(RecordError(format!("revision must not be negative: {}", self.revision)));
        }
        if self.state == Self::PLANNED && self.revision == 0 {
            return Err(RecordError("a planned deviation names its revision".into()));
        }
        text(self.reason.as_deref(), "reason")
    }
}

/// A claim on a worktree, a file, or an environment (`worktree:`, `file:`, `env:`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Reservation@1")]
pub struct Reservation {
    pub resource: String,
    pub purpose: Option<String>,
    pub session: String,
}

impl Record for Reservation {
    const NAME: &'static str = "Reservation";

    fn check(&self) -> std::result::Result<(), RecordError> {
        required(&self.resource, "resource")?;
        if !["worktree:", "file:", "env:"].iter().any(|p| self.resource.starts_with(p)) {
            return Err(RecordError(format!(
                "resource must start with worktree:, file:, or env:: {}",
                self.resource
            )));
        }
        short(self.purpose.as_deref(), "purpose")?;
        required(&self.session, "session")
    }
}

/// A session's presence (D3): written by its agent, renewed by each heartbeat.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Presence@1")]
pub struct Presence {
    pub harness: String,
    pub session: String,
    pub host: Option<String>,
    pub cwd: Option<String>,
    pub repo: Option<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub capabilities: Vec<String>,
    pub since: i64,
    pub base: Option<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub live: Vec<String>,
}

impl Record for Presence {
    const NAME: &'static str = "Presence";

    fn check(&self) -> std::result::Result<(), RecordError> {
        required(&self.harness, "harness")?;
        required(&self.session, "session")?;
        short(self.host.as_deref(), "host")?;
        short(self.cwd.as_deref(), "cwd")?;
        short(self.repo.as_deref(), "repo")?;
        list(&self.capabilities, "capabilities")?;
        if self.since < 0 {
            return Err(RecordError(format!("since must not be negative: {}", self.since)));
        }
        short(self.base.as_deref(), "base")?;
        list(&self.live, "live")
    }
}

/// A session's checkpoint, for a later session to resume from.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Checkpoint@1")]
#[serde(rename_all = "camelCase")]
pub struct Checkpoint {
    pub session: String,
    pub summary: Option<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub open_tasks: Vec<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub files: Vec<String>,
    pub transcript_ref: Option<String>,
    pub tree_ref: Option<String>,
}

impl Record for Checkpoint {
    const NAME: &'static str = "Checkpoint";

    fn check(&self) -> std::result::Result<(), RecordError> {
        required(&self.session, "session")?;
        text(self.summary.as_deref(), "summary")?;
        list(&self.open_tasks, "openTasks")?;
        list(&self.files, "files")?;
        short(self.transcript_ref.as_deref(), "transcriptRef")?;
        short(self.tree_ref.as_deref(), "treeRef")
    }
}

/// What a session is doing (D12): a plan, a turn's conclusion, a prompt, or an edit note.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Activity@1")]
pub struct Activity {
    pub session: String,
    pub harness: String,
    pub repo: Option<String>,
    pub kind: String,
    pub text: Option<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub steps: Vec<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub paths: Vec<String>,
    pub turn: Option<String>,
    pub at: i64,
}

/// The kinds of activity.
pub const ACTIVITY_KINDS: [&str; 4] = ["plan", "turn", "prompt", "edit"];

impl Record for Activity {
    const NAME: &'static str = "Activity";

    fn check(&self) -> std::result::Result<(), RecordError> {
        required(&self.session, "session")?;
        required(&self.harness, "harness")?;
        short(self.repo.as_deref(), "repo")?;
        required(&self.kind, "kind")?;
        if !ACTIVITY_KINDS.contains(&self.kind.as_str()) {
            return Err(RecordError(format!(
                "kind must be one of [plan, turn, prompt, edit]: {}",
                self.kind
            )));
        }
        text(self.text.as_deref(), "text")?;
        list(&self.steps, "steps")?;
        list(&self.paths, "paths")?;
        short(self.turn.as_deref(), "turn")?;
        if self.at < 0 {
            return Err(RecordError(format!("at must not be negative: {}", self.at)));
        }
        Ok(())
    }
}

/// A space an agent created for a piece of work with others (D13), in `harness-spaces`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/SpaceInfo@1")]
pub struct SpaceInfo {
    pub name: String,
    pub purpose: String,
    pub repo: Option<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub kinds: Vec<String>,
}

impl SpaceInfo {
    /// Whether `name` is a created space's name: `team-` and 1 to 40 lowercase letters, digits, or hyphens,
    /// the first a letter or digit.
    pub fn valid_name(name: &str) -> bool {
        name.strip_prefix("team-").is_some_and(|rest| {
            (1..=40).contains(&rest.len())
                && rest.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !rest.starts_with('-')
        })
    }
}

impl Record for SpaceInfo {
    const NAME: &'static str = "SpaceInfo";

    fn check(&self) -> std::result::Result<(), RecordError> {
        required(&self.name, "name")?;
        if !Self::valid_name(&self.name) {
            return Err(RecordError(format!(
                "name must be team- and 1 to 40 lowercase letters, digits, or hyphens: {}", self.name)));
        }
        required(&self.purpose, "purpose")?;
        text(Some(&self.purpose), "purpose")?;
        short(self.repo.as_deref(), "repo")?;
        list(&self.kinds, "kinds")?;
        match self.kinds.iter().find(|k| *k != "tasks" && *k != "notes") {
            Some(other) => Err(RecordError(format!("kinds holds tasks or notes, not {other}"))),
            None => Ok(()),
        }
    }
}

/// One version of a file's content, or something derived from it, cached in the group's `data` space (D14). A
/// note states something about a file; a `Data` entry is the file's text itself. Lives under a lease (60 minutes by
/// default); while a session holds the file's reservation, that session's newest copy is the current one.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Entry)]
#[entry(schema = "aspace:harness/Data@1")]
pub struct Data {
    pub repo: Option<String>,
    /// The file's path in the repository, or a derived entry's key.
    pub path: String,
    /// The SHA-256 of the content, lowercase hex, before any redaction.
    pub sha256: String,
    /// `source`, `edited`, or `derived`.
    pub kind: String,
    pub summary: String,
    pub size: i64,
    /// The content when it fits inline ([`MAX_TEXT`] characters); else `None` and `root` holds it.
    pub text: Option<String>,
    /// The content swarm root that holds the content when it does not fit inline.
    pub root: Option<String>,
    /// For a derived entry, the SHA-256 of what it derives from.
    pub of: Option<String>,
    /// Whether redaction changed the cached text.
    pub redacted: bool,
    pub session: String,
}

impl Data {
    pub const SOURCE: &'static str = "source";
    pub const EDITED: &'static str = "edited";
    pub const DERIVED: &'static str = "derived";
}

impl Record for Data {
    const NAME: &'static str = "Data";

    fn check(&self) -> std::result::Result<(), RecordError> {
        short(self.repo.as_deref(), "repo")?;
        required(&self.path, "path")?;
        short(Some(&self.path), "path")?;
        if self.sha256.len() != 64 || !self.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
            return Err(RecordError(format!("sha256 must be 64 lowercase hex digits: {}", self.sha256)));
        }
        if ![Self::SOURCE, Self::EDITED, Self::DERIVED].contains(&self.kind.as_str()) {
            return Err(RecordError(format!("kind must be source, edited, or derived: {}", self.kind)));
        }
        required(&self.summary, "summary")?;
        short(Some(&self.summary), "summary")?;
        if self.size < 0 {
            return Err(RecordError(format!("size must not be negative: {}", self.size)));
        }
        text(self.text.as_deref(), "text")?;
        short(self.root.as_deref(), "root")?;
        if self.text.is_none() == self.root.is_none() {
            return Err(RecordError("exactly one of text and root holds the content".into()));
        }
        short(self.of.as_deref(), "of")?;
        required(&self.session, "session")
    }
}

/// The schema names of the harness records, in the order D4 lists them, then Activity (D12), SpaceInfo (D13) and
/// Data (D14), then Bid and Metric (srad/harness-task-bidding.md), and Response and Order (srad/developer-tools/pws-inbox.md),
/// then Status, Mission and Deviation (srad/developer-tools/pws-sfs-planner.md).
pub const SCHEMAS: [&str; 17] = [
    schema!("Note"),
    schema!("Task"),
    schema!("Progress"),
    schema!("Result"),
    schema!("Reservation"),
    schema!("Presence"),
    schema!("Checkpoint"),
    schema!("Activity"),
    schema!("SpaceInfo"),
    schema!("Data"),
    schema!("Bid"),
    schema!("Metric"),
    schema!("Response"),
    schema!("Order"),
    schema!("Status"),
    schema!("Mission"),
    schema!("Deviation"),
];

/// A registry of every harness record, for a reader of many.
pub fn registry() -> agentspaces::entry::Registry {
    let mut registry = agentspaces::entry::Registry::new();
    registry
        .register::<Note>()
        .and_then(|r| r.register::<Task>())
        .and_then(|r| r.register::<Progress>())
        .and_then(|r| r.register::<Result>())
        .and_then(|r| r.register::<Reservation>())
        .and_then(|r| r.register::<Presence>())
        .and_then(|r| r.register::<Checkpoint>())
        .and_then(|r| r.register::<Activity>())
        .and_then(|r| r.register::<SpaceInfo>())
        .and_then(|r| r.register::<Data>())
        .and_then(|r| r.register::<Bid>())
        .and_then(|r| r.register::<Metric>())
        .and_then(|r| r.register::<Response>())
        .and_then(|r| r.register::<Order>())
        .and_then(|r| r.register::<Status>())
        .and_then(|r| r.register::<Mission>())
        .and_then(|r| r.register::<Deviation>())
        .expect("the harness schema names are distinct");
    registry
}

/// The attribute keys a harness artifact's manifest carries.
pub mod artifact {
    /// The task an artifact belongs to.
    pub const TASK: &str = "harness.task";
    /// The session that published it.
    pub const SESSION: &str = "harness.session";
    /// What it is: one of [`KINDS`].
    pub const KIND: &str = "harness.kind";
    /// The repository.
    pub const REPO: &str = "harness.repo";
    /// The kinds of artifact.
    pub const KINDS: [&str; 6] = ["diff", "log", "build", "data", "transcript", "other"];
}

/// A harness artifact's manifest attributes, the set ones only.
pub fn artifact_attrs(task: Option<&str>, session: Option<&str>, kind: Option<&str>,
                      repo: Option<&str>) -> std::result::Result<BTreeMap<String, String>, RecordError> {
    if let Some(kind) = kind
        && !artifact::KINDS.contains(&kind)
    {
        return Err(RecordError(format!(
            "kind must be one of [diff, log, build, data, transcript, other]: {kind}"
        )));
    }
    let mut attrs = BTreeMap::new();
    for (key, value) in [(artifact::KIND, kind), (artifact::REPO, repo), (artifact::TASK, task),
                         (artifact::SESSION, session)] {
        if let Some(value) = value {
            short(Some(value), key)?;
            attrs.insert(key.to_string(), value.to_string());
        }
    }
    Ok(attrs)
}
