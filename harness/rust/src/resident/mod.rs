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

//! The resident (agentspaces-harness.md D1 to D3 and D12, as the Java daemon built them): one fleet
//! member per developer that holds a subordinate agent for each coding session, with a signed card and a
//! leased presence entry, the shared notes and their ranking, the live working state, and the harness
//! API the `agentspaces` command calls, on a 0600 Unix socket and on loopback.
//!
//! | Module | The Java class it ports |
//! |---|---|
//! | this one | `SessionRegistry`, `SessionRequest`, `Attribution`, `HarnessDaemon` |
//! | [`context`] | `ContextService`, `PeerService` |
//! | [`notes`] | `NoteService`, `NoteIndex` |
//! | [`live`] | `LiveService`, `LiveSwitch` |
//! | [`mcp`] | `HarnessMcp` |
//! | [`api`] | `HarnessApi` |
//! | [`join`] | `DaemonConfiguration`, `DefaultConfig`, and the PWS address (PWS-A-01 to A-03) |
//! | [`support`] | `RepoResolver`, `RepoPolicy`, `Durations`, `Redactor`, `OperationLog`, `TokenFile` |

pub mod api;
pub mod cache;
pub mod content;
pub mod context;
pub mod coord;
pub mod created;
pub mod data;
pub mod files;
pub mod bids;
pub mod checkpoint;
pub mod reviews;
pub mod usage;
pub mod join;
pub mod live;
pub mod logfile;
pub mod mcp;
pub mod notes;
pub mod serve;
pub mod store;
pub mod support;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentspaces::agent::Bound;
use agentspaces::space::{EntryId, Fleet, Lease, Space};
use agentspaces::wire::cbor::Map;
use agentspaces::Entry;
use serde_json::{Value, json};
use sha2::Digest as _;
use tokio::sync::Mutex;

use crate::records::Presence;
use support::{now_millis, Redactor};

/// A refusal the API answers with its status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fail {
    pub status: u16,
    pub message: String,
}

impl Fail {
    pub fn bad(message: impl Into<String>) -> Fail {
        Fail { status: 400, message: message.into() }
    }
    pub fn not_found(message: impl Into<String>) -> Fail {
        Fail { status: 404, message: message.into() }
    }
    pub fn conflict(message: impl Into<String>) -> Fail {
        Fail { status: 409, message: message.into() }
    }
    pub fn internal(message: impl Into<String>) -> Fail {
        Fail { status: 500, message: message.into() }
    }
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<agentspaces::space::SpaceError> for Fail {
    fn from(e: agentspaces::space::SpaceError) -> Fail {
        Fail::internal(format!("the fleet refused: {e}"))
    }
}

/// The spaces the harness records live in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spaces {
    pub presence: String,
    pub notes: String,
    pub tasks: String,
    pub reservations: String,
    pub live: String,
    /// What each created space is for (D13).
    pub spaces: String,
    /// Each session's latest checkpoint (D7).
    pub checkpoints: String,
    /// Review requests and their verdicts.
    pub reviews: String,
    /// Biddable tasks and their bids (srad/harness-task-bidding.md).
    pub bids: String,
    /// The open space every client of the group shares data in: the Groovy console's recipes and notebooks,
    /// other clients, and the coding sessions.
    pub data: String,
}

impl Default for Spaces {
    fn default() -> Self {
        Spaces {
            presence: "harness-presence".into(),
            notes: "harness-notes".into(),
            tasks: "harness-tasks".into(),
            reservations: "harness-reservations".into(),
            live: "harness-live".into(),
            spaces: "harness-spaces".into(),
            checkpoints: "harness-checkpoints".into(),
            reviews: "harness-reviews".into(),
            bids: "harness-bids".into(),
            data: "data".into(),
        }
    }
}

impl Spaces {
    /// Every space, in the order the Java daemon's configuration lists them.
    pub fn all(&self) -> Vec<String> {
        vec![self.notes.clone(), self.tasks.clone(), self.reservations.clone(), self.presence.clone(),
             self.live.clone(), self.spaces.clone(), self.checkpoints.clone(), self.reviews.clone(),
             self.data.clone(), self.bids.clone()]
    }
}

/// The resident's settings: the Java daemon's `agentspaces.harness.*` keys and their defaults.
#[derive(Debug, Clone)]
pub struct Settings {
    /// `$AGENTSPACES_HOME`, `~/.agentspaces` by default.
    pub home: PathBuf,
    pub spaces: Spaces,
    pub session_ttl: Duration,
    pub card_ttl: Duration,
    pub card_refresh: Duration,
    pub presence_lease: Duration,
    pub context_max_chars: usize,
    pub context_notes: usize,
    pub context_tasks: usize,
    /// How long a review request is left to other harnesses before the requester's own harness may take it.
    pub review_grace: Duration,
    /// The settle window of a bid task's award: every bidder's resident takes the task with its bid when the
    /// window closes, and the lower bid wins within it (srad/harness-task-bidding.md §3.3).
    pub bid_settle: Duration,
    /// How long a bid task's review is left to other harnesses before a session of the winner's harness may take it.
    pub bid_review_grace: Duration,
    pub tick: Duration,
    pub note_ttl: Duration,
    pub note_max_ttl: Duration,
    pub note_max_results: usize,
    pub redact_patterns: Vec<String>,
    pub dedup_window: Duration,
    /// The live switch before anyone runs `agentspaces live on`; `<home>/live.json` wins after.
    pub live_enabled: bool,
    pub live_share: BTreeSet<String>,
    pub live_ttl: Duration,
    pub edit_lease: Duration,
    /// The loopback port of the API with the token; none for the socket only.
    pub api_port: Option<u16>,
    /// The largest request body.
    pub max_body: usize,
    /// The data cache (D14): on unless `AGENTSPACES_CACHE=0`.
    pub cache_enabled: bool,
    /// How long a cached copy lives (`AGENTSPACES_CACHE_TTL`, minutes): 60 minutes.
    pub cache_ttl: Duration,
    /// The largest file or text cached (`AGENTSPACES_CACHE_MAX`, bytes): 1 MiB.
    pub cache_max: u64,
    /// The durable copy of the spaces (srad/durable-spaces.md section 3.3): on unless `AGENTSPACES_DURABLE=0`.
    pub durable: bool,
}

impl Settings {
    /// The defaults under `home`.
    pub fn new(home: PathBuf) -> Settings {
        Settings {
            home,
            spaces: Spaces::default(),
            session_ttl: Duration::from_secs(24 * 3_600),
            card_ttl: Duration::from_secs(15 * 60),
            card_refresh: Duration::from_secs(5 * 60),
            presence_lease: Duration::from_secs(5 * 60),
            context_max_chars: 4_000,
            context_notes: 5,
            context_tasks: 5,
            review_grace: Duration::from_secs(60),
            bid_settle: Duration::from_secs(30),
            bid_review_grace: Duration::from_secs(30 * 60),
            tick: Duration::from_secs(5),
            note_ttl: Duration::from_secs(30 * 86_400),
            note_max_ttl: Duration::from_secs(365 * 86_400),
            note_max_results: 50,
            redact_patterns: Vec::new(),
            dedup_window: Duration::from_secs(10 * 60),
            live_enabled: false,
            live_share: crate::records::ACTIVITY_KINDS.iter().map(|k| k.to_string()).collect(),
            live_ttl: Duration::from_secs(24 * 3_600),
            edit_lease: Duration::from_secs(30 * 60),
            api_port: Some(7470),
            max_body: 64 * 1024,
            cache_enabled: true,
            cache_ttl: Duration::from_secs(60 * 60),
            cache_max: 1024 * 1024,
            durable: true,
        }
    }

    /// The Unix socket the command calls ([`socket_path`]).
    pub fn socket(&self) -> PathBuf {
        socket_path(&self.home)
    }
}

/// The resident's socket, in its home.
pub const SOCKET_FILE: &str = "resident.sock";

/// The longest socket path used as is: macOS takes 104 bytes, Linux 108.
pub const MAX_SOCKET_PATH: usize = 100;

/// The resident's socket for `home`: `<home>/resident.sock`, or, when that path is too long for a Unix
/// socket, `<per-user dir>/<16 hex of the home's SHA-256>.sock` in `/tmp/agentspaces-<uid>` (created 0700,
/// refused when another user owns it), which the resident and the command both compute from the home.
pub fn socket_path(home: &std::path::Path) -> PathBuf {
    let inside = home.join(SOCKET_FILE);
    if inside.as_os_str().len() <= MAX_SOCKET_PATH {
        return inside;
    }
    #[cfg(unix)]
    let user = rustix::process::getuid().as_raw().to_string();
    #[cfg(not(unix))]
    let user = "user".to_string();
    PathBuf::from(format!("/tmp/agentspaces-{user}")).join(format!("{}.sock", &hex_sha256(&home.to_string_lossy())[..16]))
}

/// Whether `socket` is this user's resident socket: a socket this user owns, in a directory this user owns
/// that no one else can write. The command sends nothing to any other.
pub fn trusted_socket(socket: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _};
        let me = rustix::process::getuid().as_raw();
        let mine = std::fs::symlink_metadata(socket).is_ok_and(|m| m.file_type().is_socket() && m.uid() == me);
        let dir = socket.parent().and_then(|d| std::fs::symlink_metadata(d).ok());
        mine && dir.is_some_and(|d| d.is_dir() && d.uid() == me && d.mode() & 0o022 == 0)
    }
    #[cfg(not(unix))]
    {
        let _ = socket;
        false
    }
}

/// What a registration asks (Java `SessionRequest`), checked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionRequest {
    pub harness: String,
    pub session_id: String,
    pub cwd: Option<String>,
    pub repo: Option<String>,
    pub host: Option<String>,
    pub capabilities: Vec<String>,
    pub source: Option<String>,
    /// The harness's processes above the hook (its parent first), so an MCP call is matched to the session
    /// whose harness launched its bridge, even beside other sessions in the same directory.
    pub pids: Vec<u32>,
}

fn has_control(text: &str) -> bool {
    text.chars().any(char::is_control)
}

/// Whether a harness name is lowercase letters, digits, and dashes, 1 to 32 long.
pub fn valid_harness(harness: &str) -> bool {
    let mut chars = harness.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && harness.len() <= 32
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

impl SessionRequest {
    /// The checks the Java record's constructor makes.
    pub fn check(&self) -> Result<(), Fail> {
        if !valid_harness(&self.harness) {
            return Err(Fail::bad(format!("harness must be lowercase letters, digits, and dashes: {}", self.harness)));
        }
        if self.session_id.trim().is_empty() || self.session_id.encode_utf16().count() > 256
            || has_control(&self.session_id)
        {
            return Err(Fail::bad("sessionId must be 1 to 256 printable characters"));
        }
        for (value, field) in [(&self.cwd, "cwd"), (&self.repo, "repo"), (&self.host, "host"), (&self.source, "source")] {
            if let Some(v) = value
                && (v.encode_utf16().count() > 1_024 || has_control(v))
            {
                return Err(Fail::bad(format!("{field} must be at most 1024 printable characters")));
            }
        }
        if self.capabilities.len() > 16 {
            return Err(Fail::bad("at most 16 capabilities"));
        }
        if self.capabilities.iter().any(|c| c.trim().is_empty() || c.chars().count() > 64 || has_control(c)) {
            return Err(Fail::bad("a capability must be 1 to 64 printable characters"));
        }
        Ok(())
    }
}

/// A session as the API shows it (Java `SessionRegistry.Snapshot`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub session_id: String,
    pub harness: String,
    /// The agent's local name, `harness-<harness>-<id prefix>`.
    pub agent: String,
    /// `<peer>/<local name>`.
    pub agent_id: String,
    pub card: String,
    pub repo: Option<String>,
    pub cwd: Option<String>,
    pub registered: i64,
    pub last_heartbeat: i64,
}

impl Snapshot {
    /// The JSON the API answers (Java `HarnessApi.view`).
    pub fn view(&self) -> Value {
        json!({
            "sessionId": self.session_id,
            "harness": self.harness,
            "agent": self.agent,
            "agentId": self.agent_id,
            "card": self.card,
            "repo": self.repo,
            "cwd": self.cwd,
            "registered": support::iso_instant(self.registered),
            "lastHeartbeat": support::iso_instant(self.last_heartbeat),
        })
    }
}

struct Session {
    session_id: String,
    harness: String,
    bound: Bound,
    presence: Presence,
    presence_id: Option<EntryId>,
    registered: i64,
    last_heartbeat: i64,
    /// The harness's processes, from the hook ([`SessionRequest::pids`]).
    pids: Vec<u32>,
}

impl Session {
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            session_id: self.session_id.clone(),
            harness: self.harness.clone(),
            agent: self.bound.identity().local_name().to_string(),
            agent_id: self.bound.agent_id().to_string(),
            card: self.bound.card().map(|c| c.id().to_string()).unwrap_or_default(),
            repo: self.presence.repo.clone(),
            cwd: self.presence.cwd.clone(),
            registered: self.registered,
            last_heartbeat: self.last_heartbeat,
        }
    }
}

/// What the resident holds behind one lock, as the Java services each synchronize.
#[derive(Default)]
struct State {
    /// The tasks each session holds (D6), for its inbox.
    claims: Vec<coord::Claim>,
    /// What each session worked on, for its checkpoint (D7): its last turn, the files it edited, and the
    /// checkpoint entry it last wrote.
    work: HashMap<String, checkpoint::Work>,
    /// The sessions in registration order.
    sessions: Vec<Session>,
    by_local_name: HashMap<String, String>,
    live: HashMap<String, live::LiveState>,
    operations: Option<support::OperationLog<notes::Written>>,
    vectors: HashMap<String, Vec<f64>>,
    /// The results and verdicts an inbox read showed, by id, with when to forget each (`<home>/seen.json`).
    seen: HashMap<String, i64>,
    /// The awards this resident tried, by (task entry, session): one take per bid, so a task whose winner let its
    /// claim lapse goes to the next bidder (srad/harness-task-bidding.md TB-07).
    bid_attempts: HashSet<(String, String)>,
    /// The bids each session won and has not been told of yet, for its next prompt.
    bids_won: Vec<(String, String, String)>,
    /// What each agent read through its tools, by day (epoch day) then agent then tool: counts only, never what was
    /// read (srad/harness-task-bidding.md §3.5). Kept in `<home>/usage-reads.json`.
    reads: BTreeMap<i64, BTreeMap<String, BTreeMap<String, u64>>>,
    reads_dirty: bool,
    /// The claims a session reported on (a `task_update`), and those the `Stop` gate already asked about.
    claims_reported: HashSet<(String, String)>,
    claims_asked: HashSet<(String, String)>,
    closed: bool,
}

/// The file that keeps which results and verdicts an inbox read showed, across restarts.
const SEEN_FILE: &str = "seen.json";
/// The file that keeps the per-agent read counts across restarts.
const READS_FILE: &str = "usage-reads.json";
/// How many days of read counts are kept.
const READS_DAYS: i64 = 30;
/// The tools whose calls count as reads of what the group holds.
pub const READ_TOOLS: [&str; 12] = ["space_search", "space_get", "task_list", "task_inbox", "review_list", "cache_get",
    "file_history", "list_content", "describe_content", "read_content", "fetch_content", "data_read"];

fn read_seen(file: &std::path::Path) -> HashMap<String, i64> {
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

impl State {
    fn find(&self, session_id: &str) -> Option<usize> {
        self.sessions.iter().position(|s| s.session_id == session_id)
    }
}

/// The resident: the fleet member, its sessions, and the services over them.
pub struct Resident {
    // The fleet, the group's name, and how it was joined change together when the resident moves to a
    // personal workspace that appeared after it started (PWS-H-07, [`Resident::move_to`]).
    fleet: std::sync::RwLock<Fleet>,
    group_name: std::sync::RwLock<String>,
    source: std::sync::RwLock<join::Source>,
    settings: Settings,
    redactor: Redactor,
    live_on: AtomicBool,
    state: Mutex<State>,
    // The content swarm over the current fleet's peer, started at first use (D11); a move to another
    // group starts it again over the new peer.
    content: Mutex<Option<(String, agentspaces::content::Content)>>,
    // The durable copy of the spaces ([`store`]).
    store: store::Store,
    // The file history's pending writes and refs ([`files`]).
    pub(crate) trees: files::Trees,
    // The persistent data trees over the content swarm, and their durable node store, started with the swarm.
    pdt: Mutex<Option<(String, agentspaces_pdt::Pdt, std::sync::Arc<agentspaces_pdt::FileNodes>)>>,
}

/// Why a session's agent went away.
#[derive(Debug, Clone, Copy)]
enum Retire {
    Ended,
    Expired,
    Stopping,
    Moving,
}

impl Retire {
    fn as_str(self) -> &'static str {
        match self {
            Retire::Ended => "ended",
            Retire::Expired => "expired",
            Retire::Stopping => "resident stopping",
            Retire::Moving => "moving to the personal workspace's group",
        }
    }
}

impl Resident {
    /// A resident over a joined fleet.
    pub fn new(fleet: Fleet, group_name: String, source: join::Source, settings: Settings) -> Result<Resident, String> {
        let redactor = Redactor::new(&settings.redact_patterns)?;
        let live_on = AtomicBool::new(live::read_switch(&settings.home.join("live.json"), settings.live_enabled));
        let state = State {
            operations: Some(support::OperationLog::new(settings.dedup_window)),
            seen: read_seen(&settings.home.join(SEEN_FILE)),
            reads: std::fs::read_to_string(settings.home.join(READS_FILE)).ok()
                .and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default(),
            ..State::default()
        };
        Ok(Resident {
            fleet: std::sync::RwLock::new(fleet),
            group_name: std::sync::RwLock::new(group_name),
            source: std::sync::RwLock::new(source),
            settings,
            redactor,
            live_on,
            state: Mutex::new(state),
            content: Mutex::new(None),
            store: store::Store::default(),
            trees: files::Trees::default(),
            pdt: Mutex::new(None),
        })
    }

    /// The fleet member (a handle: the resident may move to another fleet later).
    pub fn fleet(&self) -> Fleet {
        self.fleet.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// How the resident joined its current group.
    pub fn source(&self) -> join::Source {
        self.source.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// The settings.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The group's name, as the context package names it.
    pub fn group_name(&self) -> String {
        self.group_name.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    fn space(&self, name: &str) -> Space {
        self.fleet().space(name)
    }

    /// Remembers a task a session claimed (replacing an earlier record of it).
    pub async fn remember_claim(&self, claim: coord::Claim) {
        let mut state = self.state.lock().await;
        state.claims.retain(|c| !(c.session == claim.session && c.id == claim.id));
        state.claims.push(claim);
    }

    /// Moves a held task's recorded expiry.
    pub async fn renew_claim(&self, session_id: &str, id: &str, expires: i64) {
        let mut state = self.state.lock().await;
        if let Some(c) = state.claims.iter_mut().find(|c| c.session == session_id && c.id == id) {
            c.expires = expires;
        }
        state.claims_reported.insert((session_id.to_string(), id.to_string()));
    }

    /// The `Stop` gate's reason to hold a session back once per claim when it holds a task it never reported on
    /// (srad/harness-task-bidding.md §3.5): a won bid task, or any task it claimed.
    pub async fn claim_report_gate(&self, session_id: &str) -> Option<String> {
        let mut state = self.state.lock().await;
        let now = support::now_millis();
        let unreported: Vec<(String, String)> = state.claims.iter()
            .filter(|c| c.session == session_id && c.expires > now)
            .map(|c| (c.id.clone(), c.title.clone()))
            .filter(|(id, _)| !state.claims_reported.contains(&(session_id.to_string(), id.clone()))
                && !state.claims_asked.contains(&(session_id.to_string(), id.clone())))
            .collect();
        if unreported.is_empty() {
            return None;
        }
        for (id, _) in &unreported {
            state.claims_asked.insert((session_id.to_string(), id.clone()));
        }
        let shown: Vec<String> = unreported.iter().map(|(id, title)| format!("\"{title}\" ({id})")).collect();
        Some(format!("Before you stop: you hold {} without a report: {}. Report with task_update: progress if you will \
carry on (it keeps the claim), completed with the evidence (artifacts, commits, tests) if it is done, or failed with what \
stopped you, so the task does not sit claimed and silent.", if shown.len() == 1 { "a task" } else { "tasks" }, shown.join("; ")))
    }

    /// Forgets a task a session finished.
    pub async fn forget_claim(&self, session_id: &str, id: &str) {
        self.state.lock().await.claims.retain(|c| !(c.session == session_id && c.id == id));
    }

    /// Deduplicate native model-invocation context without a file store or replicated delivery cursor.
    pub async fn context_changed(&self, session_id: &str, context: &str, force: bool) -> bool {
        let mut state = self.state.lock().await;
        let work = state.work.entry(session_id.to_string()).or_default();
        if !force && work.delivered_context.as_deref() == Some(context) { return false; }
        work.delivered_context = Some(context.to_string());
        true
    }

    /// Records what a session did for its checkpoint, and answers its work so far.
    pub async fn note_work(&self, session_id: &str, turn: Option<String>, paths: &[String]) -> checkpoint::Work {
        let mut state = self.state.lock().await;
        let work = state.work.entry(session_id.to_string()).or_default();
        if turn.is_some() {
            work.last_turn = turn;
        }
        for path in paths {
            if work.touched.len() < checkpoint::MAX_FILES {
                work.touched.insert(path.clone());
            }
        }
        work.edits_since_shared += paths.len();
        work.clone()
    }

    /// The session left something for the group (a note, a task, a result): the `Stop` gate is satisfied.
    /// Whether the `Stop` gate may hold `session_id` back for the `changes` verdict `verdict`: once per verdict.
    /// Counts one read through `tool` by `agent` today (a call of one of [`READ_TOOLS`]); counts only.
    pub async fn count_read(&self, agent: &str, tool: &str) {
        if !READ_TOOLS.contains(&tool) {
            return;
        }
        let day = support::now_millis() / 86_400_000;
        let mut state = self.state.lock().await;
        *state.reads.entry(day).or_default().entry(agent.to_string()).or_default().entry(tool.to_string()).or_default() += 1;
        state.reads_dirty = true;
    }

    /// The read counts of the last `days` days: agent then tool then count.
    pub async fn reads_since(&self, days: i64) -> BTreeMap<String, BTreeMap<String, u64>> {
        let first = support::now_millis() / 86_400_000 - days.max(1) + 1;
        let state = self.state.lock().await;
        let mut out: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
        for (_, agents) in state.reads.range(first..) {
            for (agent, tools) in agents {
                for (tool, n) in tools {
                    *out.entry(agent.clone()).or_default().entry(tool.clone()).or_default() += n;
                }
            }
        }
        out
    }

    /// Writes the read counts when they changed, keeping [`READS_DAYS`] days.
    pub async fn flush_reads(&self) {
        let mut state = self.state.lock().await;
        if !state.reads_dirty {
            return;
        }
        let oldest = support::now_millis() / 86_400_000 - READS_DAYS;
        state.reads.retain(|day, _| *day > oldest);
        state.reads_dirty = false;
        let text = serde_json::to_string(&state.reads).unwrap_or_default();
        let _ = std::fs::write(self.settings.home.join(READS_FILE), text);
    }

    /// Whether this resident has not yet tried to award `task` to `session`'s bid; marks it tried.
    pub async fn bid_attempt_once(&self, task: &str, session_id: &str) -> bool {
        self.state.lock().await.bid_attempts.insert((task.to_string(), session_id.to_string()))
    }

    /// Records that `session_id` won the bid on task `id`, for its next prompt.
    pub async fn note_bid_won(&self, session_id: &str, id: &str, title: &str) {
        self.state.lock().await.bids_won.push((session_id.to_string(), id.to_string(), title.to_string()));
    }

    /// The bids `session_id` won since its last prompt, as (task id, title); told once.
    pub async fn take_bids_won(&self, session_id: &str) -> Vec<(String, String)> {
        let mut state = self.state.lock().await;
        let (mine, rest): (Vec<_>, Vec<_>) = state.bids_won.drain(..).partition(|(s, _, _)| s == session_id);
        state.bids_won = rest;
        mine.into_iter().map(|(_, id, title)| (id, title)).collect()
    }

    pub async fn review_gate_once(&self, session_id: &str, verdict: &str) -> bool {
        let mut state = self.state.lock().await;
        let work = state.work.entry(session_id.to_string()).or_default();
        if work.review_blocked.as_deref() == Some(verdict) {
            return false;
        }
        work.review_blocked = Some(verdict.to_string());
        true
    }

    /// Records that `session_id` asked for a review now.
    pub async fn note_review_request(&self, session_id: &str) {
        self.state.lock().await.work.entry(session_id.to_string()).or_default().review_requested = now_millis();
    }

    /// When `session_id` last asked for a review through this resident (epoch millis; 0 for never, or before a
    /// restart).
    pub async fn review_requested(&self, session_id: &str) -> i64 {
        self.state.lock().await.work.get(session_id).map_or(0, |w| w.review_requested)
    }

    pub async fn shared_something(&self, session_id: &str) {
        let mut state = self.state.lock().await;
        if let Some(work) = state.work.get_mut(session_id) {
            work.edits_since_shared = 0;
            work.blocked_at = None;
        }
    }

    /// The `Stop` gate: the reason to hold the session back when it edited files since it last left something
    /// for the group, once per batch of edits; none otherwise.
    pub async fn stop_gate(&self, session_id: &str) -> Option<String> {
        let mut state = self.state.lock().await;
        let work = state.work.get_mut(session_id)?;
        if work.edits_since_shared == 0 || work.blocked_at == Some(work.edits_since_shared) {
            return None;
        }
        work.blocked_at = Some(work.edits_since_shared);
        let work = work.clone();
        let now = support::now_millis();
        let claimed: Vec<String> = state.claims.iter().filter(|c| c.session == session_id && c.expires > now)
            .map(|c| c.id.clone()).collect();
        Some(checkpoint::stop_reason(session_id, &work, &claimed))
    }

    /// Whether to ask a session, at its first edit, to work through a task: once, and only while it holds none.
    pub async fn task_nudge(&self, session_id: &str) -> bool {
        let mut state = self.state.lock().await;
        let now = support::now_millis();
        if state.claims.iter().any(|c| c.session == session_id && c.expires > now) {
            return false;
        }
        let work = state.work.entry(session_id.to_string()).or_default();
        if work.task_nudged {
            return false;
        }
        work.task_nudged = true;
        true
    }

    /// Remembers the checkpoint a session last wrote; answers the one it replaces.
    pub async fn swap_checkpoint(&self, session_id: &str, id: Option<EntryId>) -> Option<EntryId> {
        let mut state = self.state.lock().await;
        let work = state.work.entry(session_id.to_string()).or_default();
        std::mem::replace(&mut work.checkpoint, id)
    }

    /// Cancels the entry `id` of `space` as this peer's agent `local`, which wrote it: the live session's agent
    /// when one holds that name, else an agent bound again under the same name for the withdrawal and stopped
    /// after it. The core judges a withdrawal by the issuing agent's name under this peer, which certifies its
    /// agents, so the other members accept either.
    pub async fn cancel_as(&self, local: &str, space: &str, id: &EntryId) -> Result<(), Fail> {
        {
            let state = self.state.lock().await;
            if let Some(s) = state.sessions.iter().find(|s| s.bound.identity().local_name() == local) {
                return Ok(self.space(space).as_agent(s.bound.identity().clone()).cancel(id).await?);
            }
        }
        let bound = self.fleet().agent(local).bind().await
            .map_err(|e| Fail::internal(format!("cannot act as {local}: {e}")))?;
        let result = self.space(space).as_agent(bound.identity().clone()).cancel(id).await;
        bound.stop(Duration::from_millis(100)).await;
        Ok(result?)
    }

    /// The ids of the results and verdicts an inbox read on this machine showed.
    pub async fn seen(&self) -> std::collections::HashSet<String> {
        let now = now_millis();
        self.state.lock().await.seen.iter().filter(|(_, until)| **until > now).map(|(id, _)| id.clone()).collect()
    }

    /// Marks `ids` seen until a day after their lease could end, and writes `<home>/seen.json`.
    pub async fn mark_seen(&self, ids: Vec<String>) {
        let now = now_millis();
        let until = now + (coord::RESULT_TTL + Duration::from_secs(24 * 3600)).as_millis() as i64;
        let text = {
            let mut state = self.state.lock().await;
            let before = state.seen.len();
            state.seen.retain(|_, at| *at > now);
            let pruned = state.seen.len() != before;
            let mut added = false;
            for id in ids {
                added |= state.seen.insert(id, until).is_none();
            }
            if !added && !pruned {
                return;
            }
            serde_json::to_string(&state.seen).unwrap_or_default()
        };
        let file = self.settings.home.join(SEEN_FILE);
        let tmp = file.with_extension("json.tmp");
        if let Err(e) = std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &file)) {
            tracing::warn!("cannot write {}: {e}", file.display());
        }
    }

    /// The tasks `session_id` holds, as recorded.
    pub async fn claims_of(&self, session_id: &str) -> Vec<coord::Claim> {
        self.state.lock().await.claims.iter().filter(|c| c.session == session_id).cloned().collect()
    }

    /// `name`, opened as the agent of the session `session_id`, so what it writes or takes is that
    /// session's (agent-attested), as notes are.
    pub async fn session_space(&self, session_id: &str, name: &str) -> Result<Space, Fail> {
        let state = self.state.lock().await;
        let at = state.find(session_id)
            .ok_or_else(|| Fail::internal(format!("session {session_id} is not registered")))?;
        Ok(self.space(name).as_agent(state.sessions[at].bound.identity().clone()))
    }

    /// The content swarm over this resident's peer (D11), started at first use: artifact pieces in
    /// `<home>/content/pieces`, kept across restarts.
    pub async fn content(&self) -> Result<agentspaces::content::Content, Fail> {
        use agentspaces::content::{Content, ContentConfig, FilePieces};
        let fleet = self.fleet();
        let peer = fleet.peer().clone();
        let mut held = self.content.lock().await;
        if let Some((id, content)) = held.as_ref()
            && id == peer.peer_id()
        {
            return Ok(content.clone());
        }
        if let Some((_, old)) = held.take() {
            let _ = old.close().await;
        }
        let dir = self.settings.home.join("content").join("pieces");
        std::fs::create_dir_all(&dir).map_err(|e| Fail::internal(format!("{}: {e}", dir.display())))?;
        let pieces = FilePieces::open(&dir, content::PIECE_QUOTA)
            .map_err(|e| Fail::internal(format!("the piece store {}: {e}", dir.display())))?;
        // A durable node store: the file history's trees and blobs survive a restart (harness-file-history).
        let node_dir = self.settings.home.join("content");
        let nodes = std::sync::Arc::new(agentspaces_pdt::FileNodes::open(&node_dir)
            .map_err(|e| Fail::internal(format!("the node store {}: {e}", node_dir.display())))?);
        let content = Content::start_with(peer.clone(), nodes.clone(), std::sync::Arc::new(pieces), ContentConfig::default())
            .await
            .map_err(|e| Fail::internal(format!("the content swarm did not start: {e}")))?;
        let pdt = agentspaces_pdt::Pdt::new(content.clone(), agentspaces_pdt::PdtConfig::default());
        pdt.spawn_ticker(Duration::from_secs(5));
        *self.pdt.lock().await = Some((peer.peer_id().to_string(), pdt, nodes));
        *held = Some((peer.peer_id().to_string(), content.clone()));
        Ok(content)
    }

    /// The persistent data trees over the current peer's content swarm, starting the swarm when needed.
    pub async fn pdt(&self) -> Result<agentspaces_pdt::Pdt, Fail> {
        if let Some((pdt, _)) = self.pdt_if_started().await {
            return Ok(pdt);
        }
        self.content().await?;
        self.pdt_if_started().await.map(|(pdt, _)| pdt).ok_or_else(|| Fail::internal("the trees did not start"))
    }

    /// The trees and their node store when the swarm has started over the current peer, without starting it.
    pub async fn pdt_if_started(&self) -> Option<(agentspaces_pdt::Pdt, std::sync::Arc<agentspaces_pdt::FileNodes>)> {
        let peer_id = self.fleet().peer().peer_id().to_string();
        let held = self.pdt.lock().await;
        held.as_ref().filter(|(id, _, _)| *id == peer_id).map(|(_, pdt, nodes)| (pdt.clone(), nodes.clone()))
    }

    /// The content swarm when it has started over the current peer, without starting it.
    pub async fn content_if_started(&self) -> Option<agentspaces::content::Content> {
        let peer_id = self.fleet().peer().peer_id().to_string();
        let held = self.content.lock().await;
        held.as_ref().filter(|(id, _)| *id == peer_id).map(|(_, content)| content.clone())
    }

    /// `GET /status`: the peer, the group, its members, and the spaces.
    pub async fn status(&self) -> Value {
        let fleet = self.fleet();
        let peer = fleet.peer();
        let mut out = json!({
            "peer": peer.peer_id(),
            "group": self.group_name(),
            "groupId": peer.group_id(),
            "members": peer.members().await.len(),
            "spaces": self.settings.spaces.all(),
            "api": "/harness/v1",
        });
        out["sessions"] = Value::Array(self.sessions().await.iter().map(Snapshot::view).collect());
        // What anti-entropy did on this peer: the rounds it ran, and the digests it answered, paced or cut short.
        // How a member that lost its copies (a restarted personal workspace) is refilled shows here.
        let c = peer.counters().await;
        out["antiEntropy"] = json!({
            "rounds": c.listen.rounds, "probeRounds": c.listen.probe_rounds,
            "pullsAnswered": c.listen.pulls_answered, "pullFrames": c.listen.pull_frames,
            "pullsPaced": c.listen.pulls_paced, "digestsTruncated": c.listen.digests_truncated,
            "pullRespsUnsolicited": c.listen.pull_resps_unsolicited,
            "framesReceived": c.frames_received, "reconnects": c.reconnects,
            "reconnectProbes": c.reconnect_probes, "seedPings": c.seed_pings,
            "failbacks": c.failbacks, "failbackDials": c.failback_dials,
            "displacedDigestAnswers": c.displaced_digest_answers, "ignoredKinds": c.ignored_kinds,
            "malformed": c.malformed, "filter": format!("{:?}", c.filter),
        });
        if let Some(content) = self.content_if_started().await
            && let Ok(k) = content.counters().await
        {
            out["content"] = json!({"treeWantsServed": k.tree_wants_served, "nodesServed": k.nodes_served,
                "rejectsSent": k.rejects_sent, "holdingsWritten": k.holdings_written, "nodesFetched": k.nodes_fetched,
                "treeMessagesDropped": k.tree_messages_dropped, "requestTimeouts": k.request_timeouts});
        }
        // The file-history trees this resident wrote: each ref's live heads, so a restart that lost them shows.
        if let Some((pdt, _)) = self.pdt_if_started().await {
            let mut trees = Vec::new();
            for name in self.trees.refs(self).await {
                let Ok(r) = pdt.map_ref(&name) else { continue };
                let heads = r.heads().await.unwrap_or_default();
                let s = r.stats().await;
                // Whether each head's whole map reads here: the blobs are held from it after a restart.
                let maps: Vec<Value> = heads.iter().map(|h| {
                    match agentspaces::wire::pdt::champ::PMap::load(&**pdt.nodes(), &h.root).and_then(|m| m.items(&**pdt.nodes())) {
                        Ok(items) => json!({"root": h.root, "files": items.len()}),
                        Err(e) => json!({"root": h.root, "error": e.to_string()}),
                    }
                }).collect();
                trees.push(json!({"ref": name, "heads": heads.len(),
                    "issuers": heads.iter().map(|h| h.issuer.clone()).collect::<Vec<_>>(),
                    "maps": maps, "headsIgnored": s.heads_ignored, "swaps": s.swaps}));
            }
            out["trees"] = Value::Array(trees);
        }
        out
    }

    // ------------------------------------------------------------------------------- sessions

    /// The local name of a session's agent (Java `localNameFor`): `harness-<harness>-<first eight
    /// letters and digits of the id>`, a hash suffix when another session holds that name.
    fn local_name_for(state: &State, harness: &str, session_id: &str) -> String {
        let letters: String = session_id.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect();
        let hash = hex_sha256(session_id);
        let prefix = if letters.is_empty() { hash[..8].to_string() } else { letters.chars().take(8).collect() };
        let name = format!("harness-{harness}-{prefix}");
        match state.by_local_name.get(&name) {
            Some(holder) if holder != session_id => format!("{name}-{}", &hash[..8]),
            _ => name,
        }
    }

    fn describe(request: &SessionRequest) -> String {
        let mut text = format!("{} session {}", request.harness, request.session_id);
        if let Some(repo) = &request.repo {
            text.push_str(&format!(" in {repo}"));
        } else if let Some(cwd) = &request.cwd {
            text.push_str(&format!(" in {cwd}"));
        }
        if let Some(host) = &request.host {
            text.push_str(&format!(" on {host}"));
        }
        text.chars().take(280).collect()
    }

    fn presence_of(request: &SessionRequest, registered: i64) -> Presence {
        Presence {
            harness: request.harness.clone(),
            session: request.session_id.clone(),
            host: request.host.clone(),
            cwd: request.cwd.clone(),
            repo: request.repo.clone(),
            capabilities: request.capabilities.clone(),
            since: registered,
            base: None,
            live: Vec::new(),
        }
    }

    async fn write_presence(&self, session: &mut Session) {
        let space = self.space(&self.settings.spaces.presence).as_agent(session.bound.identity().clone());
        match space.write(&session.presence, lease(self.settings.presence_lease), Map::new()).await {
            Ok(id) => session.presence_id = Some(id),
            Err(e) => {
                tracing::warn!(session = %session.session_id, error = %e, "the presence entry was not written");
                session.presence_id = None;
            }
        }
    }

    async fn renew_presence(&self, session: &mut Session) {
        let space = self.space(&self.settings.spaces.presence).as_agent(session.bound.identity().clone());
        let renewed = match &session.presence_id {
            Some(id) => space.renew_write(id, lease(self.settings.presence_lease)).await.is_ok(),
            None => false,
        };
        if !renewed {
            self.write_presence(session).await;
        }
    }

    async fn cancel_presence(&self, session: &Session) {
        if let Some(id) = &session.presence_id {
            let space = self.space(&self.settings.spaces.presence).as_agent(session.bound.identity().clone());
            if let Err(e) = space.cancel(id).await {
                tracing::debug!(session = %session.session_id, error = %e, "presence already gone");
            }
        }
    }

    /// Registers a session, or heartbeats a known one (Java `SessionRegistry.register`): a new one gets
    /// its agent, card, and presence; a known one with a new directory or repository gets a new presence.
    pub async fn register(&self, request: SessionRequest) -> Result<(Snapshot, bool), Fail> {
        request.check()?;
        let mut state = self.state.lock().await;
        self.register_locked(&mut state, request).await
    }

    async fn register_locked(&self, state: &mut State, request: SessionRequest) -> Result<(Snapshot, bool), Fail> {
        self.register_since(state, request, None).await
    }

    /// Registers as [`Resident::register_locked`], a new session keeping `since` (its first registration's
    /// time, when it moves) as its start.
    async fn register_since(&self, state: &mut State, request: SessionRequest, since: Option<(i64, i64)>)
                            -> Result<(Snapshot, bool), Fail> {
        if state.closed {
            return Err(Fail::internal("the resident is stopping"));
        }
        let now = now_millis();
        if let Some(at) = state.find(&request.session_id) {
            let mut session = state.sessions.remove(at);
            if session.harness != request.harness {
                let message = format!("session {} is registered by {}", request.session_id, session.harness);
                state.sessions.insert(at, session);
                return Err(Fail::conflict(message));
            }
            session.last_heartbeat = now;
            if !request.pids.is_empty() {
                session.pids.clone_from(&request.pids);
            }
            if session.presence.cwd != request.cwd || session.presence.repo != request.repo {
                self.cancel_presence(&session).await;
                session.presence = Self::presence_of(&request, session.registered);
                self.write_presence(&mut session).await;
            } else {
                self.renew_presence(&mut session).await;
            }
            let snapshot = session.snapshot();
            state.sessions.insert(at, session);
            return Ok((snapshot, false));
        }
        let local = Self::local_name_for(state, &request.harness, &request.session_id);
        let mut agent = self
            .fleet()
            .agent(&local)
            .describe(Self::describe(&request))
            .advertises(Presence::SCHEMA, self.settings.spaces.presence.clone())
            .card_ttl(self.settings.card_ttl)
            .card_refresh(self.settings.card_refresh);
        for capability in &request.capabilities {
            agent = agent.goal(capability.clone());
        }
        let bound = agent.bind().await.map_err(|e| Fail::internal(format!("cannot bind the session's agent: {e}")))?;
        let mut session = Session {
            session_id: request.session_id.clone(),
            harness: request.harness.clone(),
            bound,
            presence: Self::presence_of(&request, since.map_or(now, |(registered, _)| registered)),
            presence_id: None,
            registered: since.map_or(now, |(registered, _)| registered),
            last_heartbeat: since.map_or(now, |(_, beat)| beat),
            pids: request.pids.clone(),
        };
        self.write_presence(&mut session).await;
        tracing::info!(session = %session.session_id, harness = %session.harness,
                       agent = %session.bound.agent_id(), "session registered");
        let snapshot = session.snapshot();
        state.by_local_name.insert(local, session.session_id.clone());
        state.sessions.push(session);
        Ok((snapshot, true))
    }

    /// Keeps a session and its presence alive; none for an unknown session.
    pub async fn heartbeat(&self, session_id: &str) -> Option<Snapshot> {
        let mut state = self.state.lock().await;
        self.heartbeat_locked(&mut state, session_id).await
    }

    async fn heartbeat_locked(&self, state: &mut State, session_id: &str) -> Option<Snapshot> {
        let at = state.find(session_id)?;
        let mut session = state.sessions.remove(at);
        session.last_heartbeat = now_millis();
        self.renew_presence(&mut session).await;
        let snapshot = session.snapshot();
        state.sessions.insert(at, session);
        Some(snapshot)
    }

    /// Retires a session now; false for an unknown one.
    pub async fn end(&self, session_id: &str) -> bool {
        let mut state = self.state.lock().await;
        match state.find(session_id) {
            Some(at) => {
                self.retire(&mut state, at, Retire::Ended).await;
                true
            }
            None => false,
        }
    }

    async fn retire(&self, state: &mut State, at: usize, why: Retire) {
        let session = state.sessions.remove(at);
        state.by_local_name.retain(|_, holder| *holder != session.session_id);
        self.cancel_presence(&session).await;
        let live = state.live.remove(&session.session_id);
        if let Some(live) = live {
            live::retired(self, &session, live).await;
        }
        session.bound.stop(Duration::from_millis(100)).await;
        tracing::info!(session = %session.session_id, harness = %session.harness, why = why.as_str(), "session retired");
    }

    /// Retires the sessions whose heartbeat is older than the session TTL (Java `tick`); cards are
    /// re-issued by their agents.
    pub async fn tick(&self) {
        let mut state = self.state.lock().await;
        if state.closed {
            return;
        }
        let now = now_millis();
        let ttl = self.settings.session_ttl.as_millis() as i64;
        while let Some(at) = state.sessions.iter().position(|s| now - s.last_heartbeat >= ttl) {
            self.retire(&mut state, at, Retire::Expired).await;
        }
    }

    /// Moves the resident to the group it has `joined` (PWS-H-07: a personal workspace appeared after the
    /// resident started), keeping its sessions: each one's agent, presence, and live entries are withdrawn
    /// from the old group, and it registers again in the new one with its id, harness, directory,
    /// repository, host, capabilities, and start. Notes and other entries already written stay in the old
    /// group. Answers the old fleet, for the caller to close.
    pub async fn move_to(&self, joined: join::Joined) -> Fleet {
        let mut state = self.state.lock().await;
        if state.closed {
            // A stopping resident moves nowhere: the fleet just joined is the one to close.
            return joined.fleet;
        }
        let kept: Vec<(SessionRequest, i64, i64)> = state
            .sessions
            .iter()
            .map(|s| {
                (SessionRequest {
                    harness: s.harness.clone(),
                    session_id: s.session_id.clone(),
                    cwd: s.presence.cwd.clone(),
                    repo: s.presence.repo.clone(),
                    host: s.presence.host.clone(),
                    capabilities: s.presence.capabilities.clone(),
                    source: Some("moved".into()),
                    pids: s.pids.clone(),
                }, s.registered, s.last_heartbeat)
            })
            .collect();
        while !state.sessions.is_empty() {
            self.retire(&mut state, 0, Retire::Moving).await;
        }
        state.vectors.clear();
        let old = std::mem::replace(&mut *self.fleet.write().unwrap_or_else(std::sync::PoisonError::into_inner), joined.fleet);
        *self.group_name.write().unwrap_or_else(std::sync::PoisonError::into_inner) = joined.group_name;
        *self.source.write().unwrap_or_else(std::sync::PoisonError::into_inner) = joined.source;
        for (request, registered, beat) in kept {
            let id = request.session_id.clone();
            if let Err(e) = self.register_since(&mut state, request, Some((registered, beat))).await {
                tracing::warn!(session = %id, error = %e, "a session did not move; its next hook registers it again");
            }
        }
        tracing::info!(group = %self.group_name(), sessions = state.sessions.len(), "moved to the personal workspace's group");
        old
    }

    /// Restores the current group's spaces from their durable copies ([`store`]); answers how many took
    /// entries. Nothing when `AGENTSPACES_DURABLE=0`.
    pub async fn restore_spaces(&self) -> usize {
        if !self.settings.durable {
            return 0;
        }
        self.store.restore(self).await
    }

    /// Holds the harness spaces and `data` from the start (one pull each), so the resident is a full replica of
    /// them and its durable copy has them all, not only the ones a session touched since the start. Nothing when
    /// `AGENTSPACES_DURABLE=0`, where a space opens at its first use as before.
    pub async fn hold_spaces(&self) {
        if !self.settings.durable {
            return;
        }
        let fleet = self.fleet();
        for name in self.settings.spaces.all() {
            if let Err(e) = fleet.space(&name).pull().await {
                tracing::debug!(space = %name, error = %e, "space not pulled at start; its first use opens it");
            }
        }
    }

    /// Writes the durable copy of every space that changed since it was last written ([`store`]); answers how
    /// many files it wrote. Nothing when `AGENTSPACES_DURABLE=0`.
    pub async fn flush_spaces(&self) -> usize {
        if !self.settings.durable {
            return 0;
        }
        self.store.flush(self).await
    }

    /// Retires every session, for a stop.
    pub async fn close(&self) {
        let mut state = self.state.lock().await;
        while !state.sessions.is_empty() {
            self.retire(&mut state, 0, Retire::Stopping).await;
        }
        state.closed = true;
    }

    /// The sessions, oldest first.
    pub async fn sessions(&self) -> Vec<Snapshot> {
        let state = self.state.lock().await;
        let mut all: Vec<Snapshot> = state.sessions.iter().map(Session::snapshot).collect();
        all.sort_by_key(|s| s.registered);
        all
    }

    /// One session.
    pub async fn find(&self, session_id: &str) -> Option<Snapshot> {
        let state = self.state.lock().await;
        state.find(session_id).map(|at| state.sessions[at].snapshot())
    }

    /// The session a note or MCP call speaks for (Java `Attribution.of`): the named session, else the
    /// newest session of the harness under the project directory, else an implicit one.
    pub async fn attribute(&self, session_id: Option<&str>, harness: Option<&str>, project: Option<&str>,
                           client: Option<&str>) -> Result<Snapshot, Fail> {
        if let Some(id) = session_id {
            return self.heartbeat(id).await.ok_or_else(|| Fail::not_found(format!("no such session: {id}")));
        }
        let harness = harness.ok_or_else(|| Fail::bad("name the session, or the harness (and its project directory)"))?;
        if !valid_harness(harness) {
            return Err(Fail::bad(format!("harness must be lowercase letters, digits, and dashes: {harness}")));
        }
        let repo = support::resolve_repo(project);
        let mut state = self.state.lock().await;
        let ours = |s: &&Session| s.harness == harness;
        // The session whose harness launched the caller's bridge (`client` is the bridge's parent process);
        // else the latest in the caller's project; with no project, the one session of the harness. Several
        // sessions and nothing to tell them apart: an implicit session, never another session's agent.
        let launched = client.and_then(|c| c.trim().parse::<u32>().ok()).and_then(|pid| {
            state.sessions.iter().enumerate().filter(|(_, s)| ours(s) && s.pids.contains(&pid))
                .max_by_key(|(_, s)| s.last_heartbeat).map(|(at, _)| at)
        });
        // A native Antigravity process may host several conversations. Never credit its calls to
        // the newest conversation just because its PID/project is shared. Other adapters keep their contract.
        let strict = matches!(harness, "antigravity" | "grok");
        let strict_best = if strict {
            let eligible = |s: &&Session| ours(s) && project.is_none_or(|p| related(s.presence.cwd.as_deref(), p));
            let candidates: Vec<usize> = client.and_then(|c| c.parse::<u32>().ok()).map(|pid| {
                state.sessions.iter().enumerate().filter(|(_,s)| eligible(s) && s.pids.contains(&pid)).map(|(i,_)|i).collect()
            }).unwrap_or_default();
            if candidates.len() == 1 { candidates.first().copied() }
            else if candidates.len() > 1 || harness == "grok" { None }
            else {
                let candidates: Vec<usize> = state.sessions.iter().enumerate()
                    .filter(|(_,s)| eligible(s) && !s.session_id.starts_with("implicit-"))
                    .map(|(i,_)|i).collect();
                if candidates.len() == 1 { candidates.first().copied() } else { None }
            }
        } else { None };
        let best = if strict { strict_best } else { launched.or_else(|| match project {
            Some(p) => state.sessions.iter().enumerate()
                .filter(|(_, s)| ours(s) && related(s.presence.cwd.as_deref(), p))
                .max_by_key(|(_, s)| s.last_heartbeat).map(|(at, _)| at),
            None => {
                let mut all = state.sessions.iter().enumerate().filter(|(_, s)| ours(s));
                match (all.next(), all.next()) {
                    (Some((at, _)), None) => Some(at),
                    _ => None,
                }
            }
        }) };
        if let Some(at) = best {
            let id = state.sessions[at].session_id.clone();
            return self.heartbeat_locked(&mut state, &id).await.ok_or_else(|| Fail::internal("the session went away"));
        }
        let suffix: String = client
            .filter(|c| !c.trim().is_empty())
            .map(|c| c.to_lowercase().chars().filter(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || *ch == '-').collect())
            .unwrap_or_default();
        let suffix = if suffix.is_empty() { "default".to_string() } else { suffix };
        let suffix = if strict {
            use sha2::{Digest, Sha256};
            format!("{suffix}-{}", Sha256::digest(project.unwrap_or("").as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>())
        } else { suffix };
        let request = SessionRequest {
            harness: harness.to_string(),
            session_id: format!("implicit-{harness}-{suffix}"),
            cwd: project.map(str::to_string),
            repo,
            host: None,
            capabilities: Vec::new(),
            source: Some("implicit".into()),
            pids: Vec::new(),
        };
        request.check()?;
        self.register_locked(&mut state, request).await.map(|(s, _)| s)
    }

    /// Whether the live switch is on.
    pub fn live_enabled(&self) -> bool {
        self.live_on.load(Ordering::SeqCst)
    }

    /// Sets the live switch and writes it to `<home>/live.json`.
    pub fn set_live(&self, on: bool) -> Result<(), Fail> {
        live::write_switch(&self.settings.home.join("live.json"), on).map_err(Fail::internal)?;
        self.live_on.store(on, Ordering::SeqCst);
        Ok(())
    }
}

/// A lease of `d`, bounded to what the wire takes.
pub fn lease(d: Duration) -> Lease {
    Lease::from_millis(d.as_millis().min(i64::MAX as u128) as i64).unwrap_or(Lease::DEFAULT_WRITE)
}

fn related(cwd: Option<&str>, project: &str) -> bool {
    let Some(cwd) = cwd else { return false };
    let trim = |p: &str| if p.len() > 1 && p.ends_with('/') { p[..p.len() - 1].to_string() } else { p.to_string() };
    let near = |a: &str, b: &str| a == b || a.starts_with(&format!("{b}/")) || b.starts_with(&format!("{a}/"));
    let (a, b) = (trim(cwd), trim(project));
    // A directory named through a link (/tmp is /private/tmp on macOS) is the same directory.
    let real = |p: &str| std::fs::canonicalize(p).map_or_else(|_| p.to_string(), |r| r.to_string_lossy().into_owned());
    near(&a, &b) || near(&real(&a), &real(&b))
}

fn hex_sha256(text: &str) -> String {
    sha2::Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Runs the resident's tick every `settings.tick` until `stop` is set.
pub async fn run_ticker(resident: std::sync::Arc<Resident>, mut stop: tokio::sync::watch::Receiver<bool>) {
    let mut every = tokio::time::interval(resident.settings.tick);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The cache's copies on the content swarm are swept about once a minute, the file history collected every ten.
    let sweep_every = (60_000 / resident.settings.tick.as_millis().max(1)).max(1) as u64;
    let mut ticks: u64 = 0;
    // The file history's coalesced writes land each second once they have waited their window.
    let mut flusher = tokio::time::interval(Duration::from_secs(1));
    flusher.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = flusher.tick() => {
                files::flush(&resident, false).await;
            }
            _ = every.tick() => {
                resident.tick().await;
                resident.flush_spaces().await;
                bids::award_due(&resident).await;
                resident.flush_reads().await;
                ticks += 1;
                if ticks.is_multiple_of(sweep_every) {
                    cache::sweep(&resident).await;
                    files::hold_current(&resident).await;
                }
                if ticks.is_multiple_of(sweep_every * 10) {
                    files::collect(&resident).await;
                }
            }
            _ = stop.changed() => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_checked_as_java_checks_them() {
        let ok = SessionRequest { harness: "claude-code".into(), session_id: "s-1".into(), ..Default::default() };
        assert!(ok.check().is_ok());
        assert!(SessionRequest { harness: "Claude".into(), ..ok.clone() }.check().is_err());
        assert!(SessionRequest { session_id: "a\nb".into(), ..ok.clone() }.check().is_err());
        assert!(SessionRequest { capabilities: vec!["x".into(); 17], ..ok.clone() }.check().is_err());
        assert!(SessionRequest { capabilities: vec![" ".into()], ..ok.clone() }.check().is_err());
        assert!(valid_harness("codex") && !valid_harness("-x") && !valid_harness(&"a".repeat(33)));
    }

    #[test]
    fn local_names_follow_the_java_daemon() {
        let mut state = State::default();
        assert_eq!(Resident::local_name_for(&state, "claude-code", "6f1c2a9e-0b3d-4c55"), "harness-claude-code-6f1c2a9e");
        assert_eq!(Resident::local_name_for(&state, "codex", "thr_123"), "harness-codex-thr123");
        state.by_local_name.insert("harness-codex-thr123".into(), "thr_123".into());
        let other = Resident::local_name_for(&state, "codex", "THR-123");
        assert!(other.starts_with("harness-codex-thr123-") && other.len() == "harness-codex-thr123-".len() + 8);
        assert!(Resident::local_name_for(&state, "codex", "___").starts_with("harness-codex-"));
    }

    #[test]
    fn only_this_users_socket_in_a_private_directory_is_trusted() {
        let dir = std::env::temp_dir().join(format!("agentspaces-sock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("r.sock");
        let _listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(trusted_socket(&path));
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(!trusted_socket(&path), "a directory others can write could hold anyone's socket");
        assert!(!trusted_socket(&dir.join("missing.sock")));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(socket_path(std::path::Path::new(&"/x".repeat(60))).starts_with(format!("/tmp/agentspaces-{}", rustix::process::getuid().as_raw())));
    }

    #[test]
    fn related_directories() {
        assert!(related(Some("/w/app"), "/w/app/"));
        assert!(related(Some("/w/app/src"), "/w/app"));
        assert!(related(Some("/w"), "/w/app"));
        assert!(!related(Some("/w/apple"), "/w/app"));
        assert!(!related(None, "/w"));
    }
}
