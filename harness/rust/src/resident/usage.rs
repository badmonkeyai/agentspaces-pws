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

//! What the group's spaces hold, by who wrote it and whether a hook or the model chose to: the report
//! that says whether agents use the spaces on their own (`agentspaces usage`, `GET /usage`).

use std::collections::BTreeMap;

use agentspaces::space::Template;
use serde_json::{Value, json};

use super::support::{local_name, now_millis, stamp_order};
use super::Resident;

/// The schemas the hooks write, whatever the model does (an automatic reservation is told by its tag).
const BY_HOOKS: [&str; 3] = ["Activity", "Presence", "Checkpoint"];

/// Counts the entries issued in the last `days` days, per agent and record.
pub async fn report(resident: &Resident, days: i64) -> Value {
    let since = now_millis() - days.max(1) * 86_400_000;
    let settings = resident.settings();
    // The metrics space holds counts, not what agents wrote; its read counts are the reads column.
    let mut spaces: Vec<String> = settings.spaces.all().into_iter().filter(|s| *s != settings.spaces.metrics).collect();
    if let Ok(created) = super::created::list(resident).await {
        spaces.extend(created["spaces"].as_array().into_iter().flatten().filter_map(|s| s["name"].as_str().map(str::to_string)));
    }
    // agent -> record -> (by hooks, by the model)
    let mut table: BTreeMap<String, BTreeMap<String, (u64, u64)>> = BTreeMap::new();
    for name in &spaces {
        let space = resident.fleet().space(name);
        let mut entries = Vec::new();
        for schema in crate::records::SCHEMAS {
            if let Ok(found) = space.read_all(&Template::new(schema), 5_000).await {
                entries.extend(found);
            }
        }
        for e in entries {
            if stamp_order(e.issued()).0 < since {
                continue;
            }
            let record = e.schema().rsplit('/').next().unwrap_or(e.schema()).trim_end_matches("@1").to_string();
            let by_hook = BY_HOOKS.contains(&record.as_str()) || e.tag(super::coord::AUTO).is_some();
            let cell = table.entry(local_name(e.issuer()).to_string()).or_default().entry(record).or_default();
            if by_hook { cell.0 += 1 } else { cell.1 += 1 }
        }
    }
    if let Ok(artifacts) = super::content::list(resident, None, None, None, 1_000).await {
        for a in artifacts["artifacts"].as_array().into_iter().flatten() {
            let publisher = a["publisher"].as_str().unwrap_or("").to_string();
            table.entry(local_name(&publisher).to_string()).or_default().entry("Artifact".into()).or_default().1 += 1;
        }
    }
    let reads = super::metrics::reads_since(resident, days).await;
    for agent in reads.keys() {
        table.entry(agent.clone()).or_default();
    }
    let agents: Vec<Value> = table
        .into_iter()
        .map(|(agent, records)| {
            let read = reads.get(&agent).cloned().unwrap_or_default();
            let read_total: u64 = read.values().sum();
            let hooks: u64 = records.values().map(|c| c.0).sum();
            let model: u64 = records.values().map(|c| c.1).sum();
            let detail: serde_json::Map<String, Value> = records
                .into_iter()
                .map(|(r, (h, m))| (r, json!({"byHooks": h, "byModel": m})))
                .collect();
            json!({"agent": agent, "byHooks": hooks, "byModel": model, "records": detail, "reads": read_total, "readsByTool": read})
        })
        .collect();
    json!({"days": days.max(1), "agents": agents,
           "note": "byModel counts what the model chose to write (notes, tasks, results, reservations it asked for, spaces, artifacts); byHooks what the hooks wrote for it; reads counts the calls that read what the group holds (searches, task lists, the file cache, artifacts, the data space), never what was read, from the metrics space where every tool posts its counts"})
}
