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

//! The shared behaviour vectors (`vectors/harness-behaviour.json`, PWS-H-06), which the Java reference
//! (`Redaction`, `NoteRanking` in the records module) writes: the resident redacts every case to the same
//! text and count, expands every identifier the same, and ranks every query's notes in the same order with
//! the same scores.

use agentspaces_harness::records::Note;
use agentspaces_harness::resident::notes::{rank, text_of};
use agentspaces_harness::resident::support::{embed, expand, Redactor};
use serde_json::Value;

fn vectors() -> Value {
    let path = format!("{}/../vectors/harness-behaviour.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn every_redaction_case_matches_the_java_reference() {
    let v = vectors();
    assert_eq!(v["format"], "harness-behaviour/1");
    let extra: Vec<String> = v["redaction"]["extra"].as_array().unwrap().iter().map(|e| e.as_str().unwrap().to_string()).collect();
    let redactor = Redactor::new(&extra).unwrap();
    let mut failures = Vec::new();
    for case in v["redaction"]["cases"].as_array().unwrap() {
        let out = redactor.redact(Some(case["text"].as_str().unwrap()));
        let expected = case["expected"].as_str().unwrap();
        let count = case["count"].as_u64().unwrap() as usize;
        if out.text.as_deref() != Some(expected) || out.count != count {
            failures.push(format!("{}: got {:?} ({}), want {expected:?} ({count})", case["name"], out.text, out.count));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_expansion_matches_the_java_reference() {
    let v = vectors();
    let failures: Vec<String> = v["expand"].as_array().unwrap().iter()
        .filter(|c| expand(c["text"].as_str().unwrap()) != c["expected"].as_str().unwrap())
        .map(|c| format!("{}: got {:?}, want {:?}", c["text"], expand(c["text"].as_str().unwrap()), c["expected"]))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_ranking_matches_the_java_reference() {
    let v = vectors();
    let notes: Vec<Note> = v["ranking"]["notes"].as_array().unwrap().iter().map(|n| Note {
        title: n["title"].as_str().unwrap().into(),
        text: n["text"].as_str().map(str::to_string),
        tags: n["tags"].as_array().unwrap().iter().map(|t| t.as_str().unwrap().to_string()).collect(),
        path: n["path"].as_str().map(str::to_string),
        ..Default::default()
    }).collect();
    let embedded: Vec<Vec<f64>> = notes.iter().map(|n| embed(&text_of(n))).collect();
    let refs: Vec<&[f64]> = embedded.iter().map(Vec::as_slice).collect();
    let mut failures = Vec::new();
    for q in v["ranking"]["queries"].as_array().unwrap() {
        let query = q["query"].as_str().unwrap();
        let got: Vec<(String, f64)> = rank(query, &refs).into_iter().map(|(i, s)| (notes[i].title.clone(), s)).collect();
        let want: Vec<(String, f64)> = q["hits"].as_array().unwrap().iter()
            .map(|h| (h["title"].as_str().unwrap().to_string(), h["score"].as_f64().unwrap())).collect();
        let same = got.len() == want.len()
            && got.iter().zip(&want).all(|(g, w)| g.0 == w.0 && (g.1 - w.1).abs() < 1e-9);
        if !same {
            failures.push(format!("{query:?}: got {got:?}, want {want:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
