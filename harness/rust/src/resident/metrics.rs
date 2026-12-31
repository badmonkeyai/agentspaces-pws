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

//! The group's metrics space (srad/harness-task-bidding.md §3.5): every tool posts its counts there as `Metric`
//! records (what, whose, the day, the count so far that day), and every reader reads them from there. The PWS holds
//! the space, so the counts outlive the tool that posted them. The resident posts each agent's read counts about
//! once a minute; a new count replaces the one before it.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use agentspaces::space::Template;
use agentspaces::wire::cbor::Map;

use super::support::{iso_instant, now_millis, stamp_order};
use super::{Resident, lease};
use crate::records::Metric;

/// The name prefix of a read count: `reads.<tool>`.
pub const READS: &str = "reads.";
/// The unit of a read count.
const CALLS: &str = "calls";
/// How long a posted count lasts: a month and a day, beyond the [`super::READS_DAYS`] the resident keeps.
const LEASE: Duration = Duration::from_secs(31 * 86_400);
/// The most metrics one read takes in.
const READ_LIMIT: usize = 50_000;

/// A count's name, source and day: a poster keeps one entry of each, a reader the newest.
type Key = (String, String, String);

/// The day `epoch_day` as the metrics space writes it, `YYYY-MM-DD` in UTC.
pub fn day_text(epoch_day: i64) -> String {
    iso_instant(epoch_day * 86_400_000)[..10].to_string()
}

/// Posts the read counts that changed since the last post: one `Metric` per agent, tool and day, each replacing
/// the count posted before it. After a restart the counts this resident posted before it are found and replaced.
pub async fn post_reads(resident: &Resident) {
    let pending = resident.reads_to_post().await;
    if pending.is_empty() {
        return;
    }
    let space = resident.fleet().space(&resident.settings().spaces.metrics);
    let mut before: Option<HashMap<Key, Vec<agentspaces::space::EntryId>>> = None;
    for (day, agent, tool, count, old) in pending {
        let metric = Metric {
            // A read is counted by its tool; any other count by its dotted name (`worker.runs`).
            name: if tool.contains('.') { tool.clone() } else { format!("{READS}{tool}") },
            source: agent.clone(),
            day: day_text(day),
            value: i64::try_from(count).unwrap_or(i64::MAX),
            unit: Some(CALLS.into()),
        };
        let Ok(id) = space.write(&metric, lease(LEASE), Map::new()).await else { continue };
        let olds = match old {
            Some(old) => vec![old],
            None => {
                if before.is_none() {
                    let mut found: HashMap<_, Vec<_>> = HashMap::new();
                    for m in space.read_all_typed::<Metric>(&Template::of::<Metric>(), READ_LIMIT).await.unwrap_or_default() {
                        let v = m.value();
                        found.entry((v.name.clone(), v.source.clone(), v.day.clone())).or_default()
                            .push(m.view().entry_id().clone());
                    }
                    before = Some(found);
                }
                before.as_ref().and_then(|b| b.get(&(metric.name.clone(), metric.source.clone(), metric.day.clone())))
                    .cloned().unwrap_or_default().into_iter().filter(|e| *e != id).collect()
            }
        };
        for old in olds {
            let _ = space.cancel(&old).await; // already gone, or another's, is fine
        }
        resident.read_posted(day, &agent, &tool, count, id).await;
    }
}

/// Every count in the metrics space of the last `days` days, whoever posted it, the newest of each name, source and
/// day: source, then name, then the sum over the days.
pub async fn totals(resident: &Resident, days: i64) -> BTreeMap<String, BTreeMap<String, u64>> {
    let first = day_text(now_millis() / 86_400_000 - days.max(1) + 1);
    let space = resident.fleet().space(&resident.settings().spaces.metrics);
    let mut newest: HashMap<Key, ((i64, i64), i64)> = HashMap::new();
    for m in space.read_all_typed::<Metric>(&Template::of::<Metric>(), READ_LIMIT).await.unwrap_or_default() {
        let v = m.value();
        if v.day < first {
            continue;
        }
        let at = stamp_order(m.view().issued());
        let cell = newest.entry((v.source.clone(), v.name.clone(), v.day.clone())).or_insert((at, v.value));
        if at >= cell.0 {
            *cell = (at, v.value);
        }
    }
    let mut out: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    for ((source, name, _), (_, value)) in newest {
        *out.entry(source).or_default().entry(name).or_default() += u64::try_from(value).unwrap_or(0);
    }
    out
}

/// The read counts of the last `days` days from the metrics space: agent, then tool, then count.
pub async fn reads_since(resident: &Resident, days: i64) -> BTreeMap<String, BTreeMap<String, u64>> {
    totals(resident, days).await.into_iter()
        .filter_map(|(source, names)| {
            let tools: BTreeMap<String, u64> = names.into_iter()
                .filter_map(|(name, n)| name.strip_prefix(READS).map(|t| (t.to_string(), n))).collect();
            (!tools.is_empty()).then_some((source, tools))
        })
        .collect()
}
