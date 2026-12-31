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

//! Every vector of `vectors/harness-golden.json`, the bytes the Java records module writes: each decodes
//! into its Rust record, holds to the record's bounds, and encodes back to the same bytes; the vector's
//! JSON reads into the same record; and the artifact manifest carries the same attributes.

use agentspaces::entry;
use agentspaces::wire::cbor;
use agentspaces::wire::content::Manifest;
use agentspaces_harness::records::{self, Record};
use serde_json::Value;

fn vectors() -> Value {
    let path = format!("{}/../vectors/harness-golden.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}

fn round_trip<T: Record + PartialEq + std::fmt::Debug>(vector: &Value) {
    let name = vector["name"].as_str().unwrap();
    assert_eq!(vector["schema"], T::SCHEMA, "{name}");
    let bytes = hex(vector["cbor"].as_str().unwrap());
    let payload = cbor::decode(&bytes).unwrap();
    let record: T = entry::from_value(&payload).unwrap();
    record.check().unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(cbor::encode(&entry::to_value(&record).unwrap()), bytes, "{name} encodes to the Java bytes");
    let from_json: T = serde_json::from_value(vector["value"].clone()).unwrap();
    assert_eq!(from_json, record, "{name}: the JSON form reads into the same record");
}

#[test]
fn every_record_vector_round_trips_byte_for_byte() {
    let vectors = vectors();
    assert_eq!(vectors["format"], "harness-golden/1");
    let mut seen = Vec::new();
    for vector in vectors["records"].as_array().unwrap() {
        let record = vector["record"].as_str().unwrap();
        match record {
            "Note" => round_trip::<records::Note>(vector),
            "Task" => round_trip::<records::Task>(vector),
            "Progress" => round_trip::<records::Progress>(vector),
            "Result" => round_trip::<records::Result>(vector),
            "Reservation" => round_trip::<records::Reservation>(vector),
            "Presence" => round_trip::<records::Presence>(vector),
            "Checkpoint" => round_trip::<records::Checkpoint>(vector),
            "Activity" => round_trip::<records::Activity>(vector),
            "SpaceInfo" => round_trip::<records::SpaceInfo>(vector),
            "Data" => round_trip::<records::Data>(vector),
            "Bid" => round_trip::<records::Bid>(vector),
            "Metric" => round_trip::<records::Metric>(vector),
            "Response" => round_trip::<records::Response>(vector),
            "Order" => round_trip::<records::Order>(vector),
            "Status" => round_trip::<records::Status>(vector),
            "Mission" => round_trip::<records::Mission>(vector),
            "Deviation" => round_trip::<records::Deviation>(vector),
            other => panic!("a vector of an unknown record: {other}"),
        }
        if !seen.contains(&record) {
            seen.push(record);
        }
    }
    let schemas: Vec<String> = seen.iter().map(|r| format!("aspace:harness/{r}@1")).collect();
    assert_eq!(schemas, records::SCHEMAS, "a vector for every record, in the order D4 lists them");
    assert!(records::SCHEMAS.iter().all(|s| s.starts_with(records::NAMESPACE) && s.ends_with("@1")));
    assert_eq!(records::registry().len(), 17);
}

#[test]
fn the_artifact_manifest_carries_the_harness_attributes() {
    let vectors = vectors();
    let manifest = &vectors["manifest"];
    let bytes = hex(manifest["cbor"].as_str().unwrap());
    let decoded = Manifest::decode(&bytes).unwrap();
    assert_eq!(decoded.encode(), bytes);
    assert_eq!(decoded.root, manifest["root"].as_str().unwrap());
    let attrs = &manifest["attrs"];
    let s = |k: &str| attrs[k].as_str();
    let expected = records::artifact_attrs(s("harness.task"), s("harness.session"), s("harness.kind"),
                                           s("harness.repo")).unwrap();
    let carried: std::collections::BTreeMap<String, String> = decoded.attrs.unwrap().into_iter().collect();
    assert_eq!(carried, expected);
    assert!(records::artifact_attrs(None, None, Some("binary"), None).is_err());
}

#[test]
fn the_bounds_are_the_java_records_bounds() {
    let note = |title: &str| records::Note { title: title.into(), ..Default::default() };
    assert!(note("t").check().is_ok());
    assert!(note("  ").check().is_err(), "a blank title");
    assert!(note(&"x".repeat(1_024)).check().is_ok());
    assert!(note(&"x".repeat(1_025)).check().is_err());
    assert!(note(&"\u{1F680}".repeat(513)).check().is_err(), "Java counts UTF-16 units");
    let many = records::Note { tags: vec!["t".into(); 257], ..note("t") };
    assert!(many.check().is_err());
    let progress = records::Progress { task: "t".into(), percent: 101, ..Default::default() };
    assert!(progress.check().is_err());
    let result = records::Result { task: "t".into(), status: "done".into(), ..Default::default() };
    assert!(result.check().is_err());
    let reservation = records::Reservation { resource: "db:main".into(), session: "s".into(), purpose: None };
    assert!(reservation.check().is_err());
    let activity = records::Activity { session: "s".into(), harness: "h".into(), kind: "heartbeat".into(),
                                       ..Default::default() };
    assert!(activity.check().is_err());
    let null_lists: records::Note = serde_json::from_str(r#"{"title":"t","tags":null}"#).unwrap();
    assert!(null_lists.tags.is_empty() && null_lists.refs.is_empty());
}

/// pws-sfs-planner §3.11: a session action names its session, and a request action names none.
#[test]
fn session_orders_name_their_session() {
    let order = |action: &str, session: Option<&str>| records::Order {
        request: "r".into(),
        action: action.into(),
        from: "owner".into(),
        session: session.map(Into::into),
        ..Default::default()
    };
    assert!(order(records::Order::NUDGE, None).check().unwrap_err().0.contains("names its session"));
    assert!(order(records::Order::CANCEL, Some("s1")).check().unwrap_err().0.contains("names no session"));
    assert!(order(records::Order::UNLOCK, Some("s1")).check().is_ok());
    assert!(order(records::Order::UNLOCK, Some("s1")).for_session());
}
