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
/// Data (D14).
pub const SCHEMAS: [&str; 11] = [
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
