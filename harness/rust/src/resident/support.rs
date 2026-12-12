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

//! The resident's small parts, each a port of the Java daemon's class of the same job: the repository
//! a directory belongs to and its sharing policy, durations, redaction, the hashing embedder and the
//! note ranking's token expansion, the operation log, the install token, and Java's time text.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use fancy_regex::Regex;

// ------------------------------------------------------------------------------------ repositories

/// The repository a directory belongs to (Java `RepoResolver.resolve`): the `origin` URL of the
/// nearest `.git` above it (a worktree's `.git` file followed to its common directory), else that
/// directory's path; none outside a repository.
pub fn resolve_repo(cwd: Option<&str>) -> Option<String> {
    let dir = absolute(cwd?)?;
    for at in dir.ancestors() {
        let git = at.join(".git");
        if git.is_dir() {
            return Some(origin(&git.join("config")).unwrap_or_else(|| at.to_string_lossy().into_owned()));
        }
        if git.is_file() {
            return Some(
                linked_config(at, &git)
                    .and_then(|config| origin(&config))
                    .unwrap_or_else(|| at.to_string_lossy().into_owned()),
            );
        }
    }
    None
}

/// The top of the repository a directory belongs to (Java `RepoResolver.top`).
pub fn repo_top(cwd: Option<&str>) -> Option<PathBuf> {
    let dir = absolute(cwd?)?;
    dir.ancestors().find(|at| at.join(".git").exists()).map(Path::to_path_buf)
}

fn absolute(cwd: &str) -> Option<PathBuf> {
    if cwd.trim().is_empty() {
        return None;
    }
    let path = Path::new(cwd);
    let joined = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().ok()?.join(path) };
    Some(normalize(&joined))
}

/// A path with `.` and `..` folded away, as Java's `Path.normalize` does.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn linked_config(top: &Path, git_file: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(git_file).ok()?;
    let line = text.lines().find(|l| l.starts_with("gitdir:"))?;
    let git_dir = normalize(&top.join(line["gitdir:".len()..].trim()));
    let common = git_dir.join("commondir");
    if common.is_file() {
        let relative = std::fs::read_to_string(&common).ok()?;
        return Some(normalize(&git_dir.join(relative.trim())).join("config"));
    }
    Some(git_dir.join("config"))
}

/// The `url` of `[remote "origin"]` in a git config.
pub fn origin(config: &Path) -> Option<String> {
    let text = std::fs::read_to_string(config).ok()?;
    let mut in_origin = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_origin = line.replace(' ', "").eq_ignore_ascii_case("[remote\"origin\"]");
        } else if in_origin
            && line.starts_with("url")
            && let Some(eq) = line.find('=')
            && line[..eq].trim().eq_ignore_ascii_case("url")
        {
            let url = line[eq + 1..].trim();
            if !url.is_empty() {
                return Some(without_credentials(url));
            }
        }
    }
    None
}

/// A remote URL without the user and password it may carry (`https://x-access-token:ghp_...@github.com/o/r`
/// is shared as `https://github.com/o/r`): the repository's name goes on the wire, its credentials never.
/// An scp-like address (`git@github.com:o/r.git`) names no secret and stays.
pub fn without_credentials(url: &str) -> String {
    if let Some((scheme, rest)) = url.split_once("://") {
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        if let Some((_, host)) = authority.rsplit_once('@') {
            return format!("{scheme}://{host}{path}");
        }
    }
    url.to_string()
}

/// The repository's own sharing rule (Java `RepoPolicy`): `.agentspaces/live.json` at its top with
/// `"share": true | false | ["plan", ...]`. None when the repository says nothing; an unreadable file
/// shares nothing.
pub fn repo_shares(cwd: Option<&str>) -> Option<BTreeSet<String>> {
    let file = repo_top(cwd)?.join(".agentspaces/live.json");
    if !file.is_file() {
        return None;
    }
    let Ok(value) = std::fs::read_to_string(&file)
        .map_err(|_| ())
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).map_err(|_| ()))
    else {
        return Some(BTreeSet::new());
    };
    match value.get("share") {
        Some(serde_json::Value::Bool(true)) => None,
        Some(serde_json::Value::Bool(false)) => Some(BTreeSet::new()),
        Some(serde_json::Value::Array(kinds)) => {
            Some(kinds.iter().map(|k| k.as_str().map_or_else(|| k.to_string(), str::to_string)).collect())
        }
        _ => None,
    }
}

// ------------------------------------------------------------------------------------ durations

/// A duration as a caller writes one (Java `Durations.parse`): `30d`, `12h`, `45m`, `90s`, `2w`, or
/// ISO-8601 `PT1H`; none for blank.
pub fn parse_duration(text: Option<&str>) -> Result<Option<Duration>, String> {
    let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
        return Ok(None);
    };
    let t = text.trim().to_lowercase();
    let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
    let unit = t[digits.len()..].trim();
    if (1..=6).contains(&digits.len()) && unit.len() == 1 {
        let n: u64 = digits.parse().map_err(|_| refuse(text))?;
        let secs = match unit {
            "s" => n,
            "m" => n * 60,
            "h" => n * 3_600,
            "d" => n * 86_400,
            "w" => n * 7 * 86_400,
            _ => return Err(refuse(text)),
        };
        return Ok(Some(Duration::from_secs(secs)));
    }
    iso_duration(&text.trim().to_uppercase()).map(Some).ok_or_else(|| refuse(text))
}

fn refuse(text: &str) -> String {
    format!("a duration is like 30d, 12h, 45m, or PT1H: {text}")
}

/// `java.time.Duration.parse` for the forms a person writes: `PnDTnHnMnS`.
fn iso_duration(text: &str) -> Option<Duration> {
    let rest = text.strip_prefix('P')?;
    let (days, time) = match rest.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (rest, None),
    };
    let mut secs = 0f64;
    if !days.is_empty() {
        secs += days.strip_suffix('D')?.parse::<f64>().ok()? * 86_400.0;
    }
    if let Some(mut time) = time {
        if time.is_empty() {
            return None;
        }
        for (unit, scale) in [('H', 3_600.0), ('M', 60.0), ('S', 1.0)] {
            if let Some(at) = time.find(unit) {
                secs += time[..at].parse::<f64>().ok()? * scale;
                time = &time[at + 1..];
            }
        }
        if !time.is_empty() {
            return None;
        }
    }
    // At most a century: a huge or exponent-laden value is refused, never a panic.
    (secs.is_finite() && (0.0..=3.2e9).contains(&secs) && (days.len() + time.map_or(0, str::len)) > 0)
        .then(|| Duration::try_from_secs_f64(secs).ok())
        .flatten()
}

/// `java.time.Duration.toString` of whole seconds, for messages: `PT720H`.
pub fn java_duration(d: Duration) -> String {
    let secs = d.as_secs();
    if secs.is_multiple_of(3_600) {
        format!("PT{}H", secs / 3_600)
    } else if secs.is_multiple_of(60) {
        format!("PT{}M", secs / 60)
    } else {
        format!("PT{secs}S")
    }
}

// ------------------------------------------------------------------------------------ redaction

/// The outcome of one redaction: the text and how many secrets were replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redacted {
    pub text: Option<String>,
    pub count: usize,
}

struct Rule {
    kind: &'static str,
    pattern: Regex,
    value_group: bool,
}

/// Replaces secrets with `[REDACTED:<kind>]` before anything is shared (Java `Redactor`): private
/// keys, model and cloud API keys, tokens, JWTs, and `password=...`-shaped assignments, plus the
/// patterns the configuration adds.
pub struct Redactor {
    rules: Vec<Rule>,
}

/// The built-in rules, Java's patterns as written.
pub const BUILT_IN: [(&str, &str); 9] = [
    ("private-key", r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----"),
    ("anthropic-key", r"\bsk-ant-[A-Za-z0-9_-]{20,}"),
    ("openai-key", r"\bsk-(?:proj-|svcacct-)?[A-Za-z0-9_-]{20,}"),
    ("aws-access-key", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b"),
    ("github-token", r"\b(?:gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{22,})"),
    ("slack-token", r"\bxox[abprs]-[A-Za-z0-9-]{10,}"),
    ("google-api-key", r"\bAIza[0-9A-Za-z_-]{35}"),
    ("jwt", r"\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}"),
    (
        "secret",
        r#"(?i)\b(?:password|passwd|secret|api[_-]?key|access[_-]?token|auth[_-]?token|client[_-]?secret)\s*[:=]\s*["']?(?<value>(?!\[REDACTED)[^\s"'`]{8,})"#,
    ),
];

/// A Java regular expression in the syntax `fancy-regex` reads with Java's meaning: Java's `\b`, `\B`,
/// `\s`, `\d`, and `\w` are ASCII (and `\s` takes `\x0B`), where Rust's are Unicode, so they are spelled
/// out in ASCII, inside character classes and out; a word boundary becomes look-arounds over ASCII word
/// characters, as `fancy-regex` has no inline `(?-u)`. Without it a key after a non-ASCII letter (`éAKIA...`)
/// went unredacted (the shared behaviour vectors found it).
pub fn java_pattern(pattern: &str) -> String {
    const SPACE: &str = " \\t\\n\\x0B\\x0C\\r";
    const W: &str = "[A-Za-z0-9_]";
    let mut out = String::with_capacity(pattern.len() + 16);
    let mut chars = pattern.chars().peekable();
    let mut in_class = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let Some(next) = chars.next() else {
                    out.push('\\');
                    break;
                };
                let (inside, outside): (Option<String>, Option<String>) = match next {
                    'b' => (None, Some(format!("(?:(?<={W})(?!{W})|(?<!{W})(?={W}))"))),
                    'B' => (None, Some(format!("(?:(?<={W})(?={W})|(?<!{W})(?!{W}))"))),
                    's' => (Some(SPACE.into()), Some(format!("[{SPACE}]"))),
                    'S' => (None, Some(format!("[^{SPACE}]"))),
                    'd' => (Some("0-9".into()), Some("[0-9]".into())),
                    'D' => (None, Some("[^0-9]".into())),
                    'w' => (Some("A-Za-z0-9_".into()), Some("[A-Za-z0-9_]".into())),
                    'W' => (None, Some("[^A-Za-z0-9_]".into())),
                    _ => (None, None),
                };
                match (in_class, inside, outside) {
                    (true, Some(spelled), _) => out.push_str(&spelled),
                    (false, _, Some(spelled)) => out.push_str(&spelled),
                    _ => {
                        out.push('\\');
                        out.push(next);
                    }
                }
            }
            '[' if !in_class => {
                in_class = true;
                out.push(c);
                if chars.peek() == Some(&'^') {
                    out.push(chars.next().unwrap_or('^'));
                }
                if chars.peek() == Some(&']') {
                    out.push(chars.next().unwrap_or(']'));
                }
            }
            ']' if in_class => {
                in_class = false;
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

impl Redactor {
    /// The built-in rules and `extra` patterns (blank ones skipped).
    pub fn new(extra: &[String]) -> Result<Redactor, String> {
        let mut rules = Vec::new();
        for (kind, pattern) in BUILT_IN {
            rules.push(Rule {
                kind,
                pattern: Regex::new(&java_pattern(pattern)).map_err(|e| format!("{kind}: {e}"))?,
                value_group: pattern.contains("(?<value>"),
            });
        }
        for pattern in extra.iter().filter(|p| !p.trim().is_empty()) {
            rules.push(Rule {
                kind: "configured",
                pattern: Regex::new(&java_pattern(pattern)).map_err(|e| format!("redact pattern {pattern}: {e}"))?,
                value_group: pattern.contains("(?<value>"),
            });
        }
        Ok(Redactor { rules })
    }

    /// Redacts one text.
    pub fn redact(&self, text: Option<&str>) -> Redacted {
        let Some(text) = text.filter(|t| !t.is_empty()) else {
            return Redacted { text: text.map(str::to_string), count: 0 };
        };
        let mut out = text.to_string();
        let mut count = 0;
        for rule in &self.rules {
            let mut next = String::with_capacity(out.len());
            let mut last = 0;
            for captures in rule.pattern.captures_iter(&out) {
                // A rule that cannot finish scanning (a backtrack limit) fails closed: nothing of the
                // text is shared rather than the unscanned rest.
                let Ok(captures) = captures else {
                    return Redacted { text: Some(format!("[REDACTED:{}-unscanned]", rule.kind)), count: count + 1 };
                };
                let span = if rule.value_group { captures.name("value") } else { captures.get(0) };
                let Some(span) = span else { continue };
                next.push_str(&out[last..span.start()]);
                next.push_str("[REDACTED:");
                next.push_str(rule.kind);
                next.push(']');
                last = span.end();
                count += 1;
            }
            next.push_str(&out[last..]);
            out = next;
        }
        Redacted { text: Some(out), count }
    }
}

// ------------------------------------------------------------------------------------ ranking

/// The model-free embedder of the Java starter (`HashingEmbedder`, 256 dimensions): each token of the
/// lower-cased text (runs of letters, digits, `#`, `/`, `.`, `-`) adds ±1 to the bucket its Java
/// `String.hashCode` names, and the vector is normalized.
pub fn embed(text: &str) -> Vec<f64> {
    const DIMENSIONS: i32 = 256;
    let mut vector = vec![0f64; DIMENSIONS as usize];
    let lower = text.to_lowercase();
    for token in lower.split(|c: char| !(c.is_alphanumeric() || "#/.-".contains(c))) {
        if token.is_empty() {
            continue;
        }
        let hash = java_hash(token);
        let bucket = hash.rem_euclid(DIMENSIONS) as usize;
        vector[bucket] += if (hash as u32) >> 31 == 0 { 1.0 } else { -1.0 };
    }
    let norm = vector.iter().map(|v| v * v).sum::<f64>().sqrt();
    if norm > 0.0 {
        vector.iter_mut().for_each(|v| *v /= norm);
    }
    vector
}

/// Java's `String.hashCode`, over UTF-16 units.
pub fn java_hash(text: &str) -> i32 {
    text.encode_utf16().fold(0i32, |h, unit| h.wrapping_mul(31).wrapping_add(unit as i32))
}

/// The cosine of two vectors; 0 for different lengths or a zero vector.
pub fn cosine(a: &[f64], b: &[f64]) -> f64 {
    if a.len() != b.len() {
        return 0.0;
    }
    let (mut dot, mut na, mut nb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 { 0.0 } else { dot / (na * nb).sqrt() }
}

/// The note text with each compound token's parts appended (Java `NoteIndex.expand`): `UploadTest.java`
/// also reads as `Upload Test java`, so a search for the part finds the whole.
pub fn expand(text: &str) -> String {
    let token_char = |c: char| c.is_alphanumeric() || "#/._-".contains(c);
    let mut extra = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !token_char(chars[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && token_char(chars[i]) {
            i += 1;
        }
        let parts = split_parts(&chars[start..i]);
        if parts.len() > 1 {
            for part in parts.iter().filter(|p| !p.is_empty()) {
                extra.push(' ');
                extra.push_str(part);
            }
        }
    }
    if extra.is_empty() { text.to_string() } else { format!("{text}\n{extra}") }
}

/// Java `Pattern.split` of one token at case changes, letter and digit changes, and runs of `#/._-`:
/// a leading empty part is kept, trailing empty parts are dropped.
fn split_parts(token: &[char]) -> Vec<String> {
    let sep = |c: char| "#/._-".contains(c);
    let mut parts = vec![String::new()];
    let mut i = 0;
    while i < token.len() {
        let c = token[i];
        if sep(c) {
            while i < token.len() && sep(token[i]) {
                i += 1;
            }
            parts.push(String::new());
            continue;
        }
        if i > 0 && !sep(token[i - 1]) {
            let p = token[i - 1];
            let next = token.get(i + 1).copied();
            let boundary = (p.is_lowercase() && c.is_uppercase())
                || (p.is_uppercase() && c.is_uppercase() && next.is_some_and(char::is_lowercase))
                || (p.is_alphabetic() && c.is_numeric())
                || (p.is_numeric() && c.is_alphabetic());
            if boundary {
                parts.push(String::new());
            }
        }
        parts.last_mut().expect("never empty").push(c);
        i += 1;
    }
    while parts.len() > 1 && parts.last().is_some_and(String::is_empty) {
        parts.pop();
    }
    parts
}

// ------------------------------------------------------------------------------------ operations

/// Remembers each operation id's outcome for a window, so a retried write is answered once (Java
/// `OperationLog`), with at most 10,000 ids.
pub struct OperationLog<T> {
    window: Duration,
    ids: HashMap<String, (T, Instant)>,
    order: VecDeque<String>,
}

impl<T: Clone> OperationLog<T> {
    /// A log remembering each id for `window`.
    pub fn new(window: Duration) -> Self {
        OperationLog { window, ids: HashMap::new(), order: VecDeque::new() }
    }

    /// The outcome remembered for `id`, if it is still within its window.
    pub fn seen(&mut self, id: &str, now: Instant) -> Option<T> {
        self.expire(now);
        self.ids.get(id).map(|(outcome, _)| outcome.clone())
    }

    /// Remembers `outcome` for `id`.
    pub fn remember(&mut self, id: String, outcome: T, now: Instant) {
        self.ids.insert(id.clone(), (outcome, now + self.window));
        self.order.push_back(id);
        while self.ids.len() > 10_000 {
            if let Some(oldest) = self.order.pop_front() {
                self.ids.remove(&oldest);
            }
        }
    }

    fn expire(&mut self, now: Instant) {
        self.ids.retain(|_, (_, until)| *until > now);
        self.order.retain(|id| self.ids.contains_key(id));
    }
}

// ------------------------------------------------------------------------------------ the token

/// The install token at `file` (Java `TokenFile.loadOrCreate`): read when it exists (narrowed to
/// owner-only), else 32 random bytes in URL-safe base64 written owner-only.
pub fn load_or_create_token(file: &Path) -> Result<String, String> {
    use base64::Engine as _;
    if file.exists() {
        owner_only(file);
        let token = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let token = token.trim().to_string();
        if token.chars().count() < 32 {
            return Err(format!("the harness token at {} is shorter than 32 characters; delete it and \
                                restart the resident to make a new one", file.display()));
        }
        return Ok(token);
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(|e| format!("no randomness: {e}"))?;
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    match options.open(file) {
        Ok(mut f) => {
            use std::io::Write as _;
            f.write_all(format!("{token}\n").as_bytes()).map_err(|e| format!("{}: {e}", file.display()))?;
            Ok(token)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => load_or_create_token(file),
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}

/// Narrows a file to owner read and write.
pub fn owner_only(file: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if let Ok(meta) = std::fs::metadata(file)
            && meta.permissions().mode() & 0o077 != 0
        {
            tracing::warn!(file = %file.display(), "narrowing to owner-only");
            let _ = std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600));
        }
    }
}

// ------------------------------------------------------------------------------------ text

/// One line of context (Java `ContextService.item`): control characters become spaces, the line is
/// trimmed and capped at 300 characters with an ellipsis.
pub fn item(text: &str) -> String {
    let clean: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    cap_chars(clean.trim(), 300)
}

/// `text` cut to `max` characters, the last one an ellipsis when cut.
pub fn cap_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max - 1).collect();
        out.push('\u{2026}');
        out
    }
}

/// Epoch milliseconds now.
pub fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn civil(ms: i64) -> (i64, u32, u32, u32, u32, u32, u32) {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000) as u32;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400) as u32;
    // Howard Hinnant's days-to-civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day, rem / 3_600, rem % 3_600 / 60, rem % 60, millis)
}

/// Java's `Instant.toString` of epoch milliseconds: `2026-11-26T13:15:42.123Z`, no fraction when whole.
pub fn iso_instant(ms: i64) -> String {
    let (y, mo, d, h, mi, s, milli) = civil(ms);
    if milli == 0 {
        format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
    } else {
        format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{milli:03}Z")
    }
}

/// The context package's time: `2026-11-26 13:15 UTC`.
pub fn utc_minutes(ms: i64) -> String {
    let (y, mo, d, h, mi, ..) = civil(ms);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02} UTC")
}

/// The physical and logical parts of an issue stamp (`physical:logical:node`), for ordering.
pub fn stamp_order(stamp: &str) -> (i64, i64) {
    let mut parts = stamp.split(':');
    let physical = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let logical = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    (physical, logical)
}

/// The local name of an agent id (`<peer>/<name>`), or the id itself.
pub fn local_name(agent_id: &str) -> &str {
    agent_id.rsplit_once('/').map_or(agent_id, |(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_credentials_never_leave() {
        assert_eq!(without_credentials("https://x-access-token:ghp_abc@github.com/o/r.git"), "https://github.com/o/r.git");
        assert_eq!(without_credentials("ssh://git@host:22/o/r"), "ssh://host:22/o/r");
        assert_eq!(without_credentials("git@github.com:acme/app.git"), "git@github.com:acme/app.git");
        assert_eq!(without_credentials("https://github.com/o/r"), "https://github.com/o/r");
    }

    #[test]
    fn durations_read_as_people_write_them() {
        assert_eq!(parse_duration(Some("30d")).unwrap(), Some(Duration::from_secs(30 * 86_400)));
        assert_eq!(parse_duration(Some(" 12H ")).unwrap(), Some(Duration::from_secs(12 * 3_600)));
        assert_eq!(parse_duration(Some("PT1H30M")).unwrap(), Some(Duration::from_secs(5_400)));
        assert_eq!(parse_duration(Some("P2D")).unwrap(), Some(Duration::from_secs(2 * 86_400)));
        assert_eq!(parse_duration(Some("")).unwrap(), None);
        assert!(parse_duration(Some("soon")).is_err());
        assert!(parse_duration(Some("P1E300D")).is_err(), "no panic on an exponent");
        assert!(parse_duration(Some("PT99999999999999999999S")).is_err());
        assert_eq!(java_duration(Duration::from_secs(365 * 86_400)), "PT8760H");
    }

    #[test]
    fn redaction_keeps_the_shape_and_counts() {
        let r = Redactor::new(&[]).unwrap();
        let out = r.redact(Some("key AKIAABCDEFGHIJKLMNOP and password = hunter2hunter2"));
        assert_eq!(out.text.as_deref(), Some("key [REDACTED:aws-access-key] and password = [REDACTED:secret]"));
        assert_eq!(out.count, 2);
        let again = r.redact(out.text.as_deref());
        assert_eq!(again.count, 0, "a redaction is not redacted twice");
        assert_eq!(r.redact(None), Redacted { text: None, count: 0 });
        let configured = Redactor::new(&["ACME-[0-9]{4}".into()]).unwrap();
        assert_eq!(configured.redact(Some("ticket ACME-1234")).text.as_deref(), Some("ticket [REDACTED:configured]"));
    }

    #[test]
    fn java_escapes_are_spelled_in_ascii() {
        let b = "(?:(?<=[A-Za-z0-9_])(?![A-Za-z0-9_])|(?<![A-Za-z0-9_])(?=[A-Za-z0-9_]))";
        assert_eq!(java_pattern(r"\bA\b"), format!("{b}A{b}"));
        assert_eq!(java_pattern(r"[^\s'x]"), "[^ \\t\\n\\x0B\\x0C\\r'x]");
        assert_eq!(java_pattern(r"\d+\.\w"), r"[0-9]+\.[A-Za-z0-9_]");
        assert_eq!(java_pattern(r"[\]\d]"), r"[\]0-9]");
        assert_eq!(java_pattern(r"\\b"), r"\\b", "an escaped backslash stays");
    }

    #[test]
    fn the_embedder_is_javas() {
        assert_eq!(java_hash("customer"), "customer".chars().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32)));
        assert_eq!(java_hash("polygenelubricants"), i32::MIN, "Java's famous MIN_VALUE hash");
        assert_eq!(embed("Order History!"), embed("order history"));
        assert!(embed("").iter().all(|v| *v == 0.0));
        let query = embed("who holds customer order history?");
        let related = cosine(&query, &embed("Customer order history with line items"));
        let unrelated = cosine(&query, &embed("Summarizes legal contracts and PDF documents"));
        assert!(related > unrelated && related > 0.3);
        assert!(cosine(&embed("com.example.OrderRow#v1"), &embed("consumes com.example.OrderRow#v1 entries")) > 0.3);
    }

    #[test]
    fn compound_tokens_expand_into_their_parts() {
        assert_eq!(expand("plain words"), "plain words");
        assert_eq!(expand("UploadTest.java flaky"), "UploadTest.java flaky\n Upload Test java");
        assert_eq!(expand("HTTPServer v2"), "HTTPServer v2\n HTTP Server v 2");
        assert_eq!(expand("#tag"), "#tag\n tag");
    }

    #[test]
    fn java_time_text() {
        assert_eq!(iso_instant(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_instant(1_795_000_000_123), "2026-11-18T11:06:40.123Z");
        assert_eq!(utc_minutes(1_795_000_000_123), "2026-11-18 11:06 UTC");
        assert_eq!(stamp_order("17:3:abc"), (17, 3));
        assert_eq!(local_name("z6Mk/harness-codex-thr123"), "harness-codex-thr123");
    }

    #[test]
    fn items_and_caps() {
        assert_eq!(item("  a\nb\tc  "), "a b c");
        assert_eq!(item(&"x".repeat(400)).chars().count(), 300);
        assert!(item(&"x".repeat(400)).ends_with('\u{2026}'));
    }

    #[test]
    fn the_operation_log_answers_a_retry_once() {
        let mut log = OperationLog::new(Duration::from_secs(60));
        let now = Instant::now();
        assert_eq!(log.seen("a", now), None);
        log.remember("a".into(), 7, now);
        assert_eq!(log.seen("a", now + Duration::from_secs(1)), Some(7));
        assert_eq!(log.seen("a", now + Duration::from_secs(61)), None);
    }
}
