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

//! Spaces agents create for a piece of work with others (D13). A created space is named `team-...` and
//! described by a `SpaceInfo` in `harness-spaces`, which every member reads and the personal workspace acts
//! on: it opens each one (at most 16 a group), so what is written there is kept while the agents are away.
//! The task and note tools take a created space by name.

use std::time::Duration;

use agentspaces::space::Template;
use agentspaces::wire::cbor::Map;
use serde_json::{Value, json};

use super::support::{iso_instant, local_name, stamp_order};
use super::{Fail, Resident, Snapshot, lease};
use crate::records::{Record as _, SpaceInfo};

/// How long a `SpaceInfo` lives; creating the space again renews it.
pub const INFO_TTL: Duration = Duration::from_secs(30 * 24 * 3600);
/// The most created spaces a group has (the personal workspace's cap).
pub const MAX_PER_GROUP: usize = 16;

async fn infos(resident: &Resident) -> Result<Vec<agentspaces::space::TypedView<SpaceInfo>>, Fail> {
    let space = resident.fleet().space(&resident.settings().spaces.spaces);
    let mut found = space.read_all_typed::<SpaceInfo>(&Template::of::<SpaceInfo>(), 200).await?;
    found.sort_by_key(|v| stamp_order(v.view().issued()));
    Ok(found)
}

/// The names of the group's created spaces (the durable store keeps them too).
pub async fn names(resident: &Resident) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in infos(resident).await.unwrap_or_default() {
        let name = &v.value().name;
        if SpaceInfo::valid_name(name) && !out.contains(name) {
            out.push(name.clone());
        }
    }
    out
}

/// The space a tool's `space` argument names: the default when absent, else a created space that exists.
pub async fn resolve(resident: &Resident, given: Option<&str>, default: &str) -> Result<String, Fail> {
    let Some(name) = given.map(str::trim).filter(|n| !n.is_empty()) else { return Ok(default.to_string()) };
    if name == default || name == resident.settings().spaces.data {
        return Ok(name.to_string());
    }
    if !SpaceInfo::valid_name(name) {
        return Err(Fail::bad(format!("{name} is not the data space or a created space's name (team-...); see space_list")));
    }
    if infos(resident).await?.iter().any(|v| v.value().name == name) {
        Ok(name.to_string())
    } else {
        Err(Fail::not_found(format!("no space {name} in this group: create it with space_create first")))
    }
}

fn view(v: &agentspaces::space::TypedView<SpaceInfo>) -> Value {
    let i = v.value();
    json!({"name": i.name, "purpose": i.purpose, "repo": i.repo, "kinds": i.kinds,
           "createdBy": local_name(v.view().issuer()), "createdByAgent": v.view().issuer(),
           "created": iso_instant(stamp_order(v.view().issued()).0)})
}

/// `space_list`: the group's created spaces, oldest first, with what each is for.
pub async fn list(resident: &Resident) -> Result<Value, Fail> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for v in infos(resident).await? {
        if !seen.contains(&v.value().name) {
            seen.push(v.value().name.clone());
            out.push(view(&v));
        }
    }
    Ok(json!({"spaces": out, "max": MAX_PER_GROUP,
              "note": "the default spaces (harness-tasks, harness-notes, artifacts) need no creating"}))
}

/// `space_create`: describes a new space for a piece of work; answers the existing one when the name is
/// taken. The personal workspace opens it within about 15 seconds, without restarting.
pub async fn create(resident: &Resident, session: &Snapshot, name: &str, purpose: &str, kinds: Vec<String>)
                    -> Result<Value, Fail> {
    let existing = infos(resident).await?;
    if let Some(v) = existing.iter().find(|v| v.value().name == name) {
        let mut out = view(v);
        out["created"] = json!(false);
        out["note"] = json!("a space of that name exists; use it, or choose another name");
        return Ok(out);
    }
    let mut names: Vec<&str> = existing.iter().map(|v| v.value().name.as_str()).collect();
    names.dedup();
    if names.len() >= MAX_PER_GROUP {
        return Err(Fail::conflict(format!("the group has {MAX_PER_GROUP} created spaces; use one of them (space_list)")));
    }
    let mut redactions = 0;
    let r = resident.redactor.redact(Some(purpose));
    redactions += r.count;
    let info = SpaceInfo {
        name: name.to_string(),
        purpose: r.text.unwrap_or_default(),
        repo: session.repo.clone(),
        kinds: if kinds.is_empty() { vec!["tasks".into(), "notes".into()] } else { kinds },
    };
    info.check().map_err(|e| Fail::bad(e.0))?;
    let space = resident.session_space(&session.session_id, &resident.settings().spaces.spaces).await?;
    let id = space.write(&info, lease(INFO_TTL), Map::new()).await?;
    let written = space
        .get_typed::<SpaceInfo>(&id)
        .await?
        .ok_or_else(|| Fail::internal("the space just described is not readable"))?;
    let mut out = view(&written);
    out["created"] = json!(true);
    out["redactions"] = json!(redactions);
    out["next"] = json!("pass this name as space to task_publish, task_list, space_put, or space_search");
    Ok(out)
}
