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

//! The harness binary, `agentspaces` (agentspaces-harness.md D2 and D3): the command Claude Code's and
//! Codex's hooks run, and the stdio MCP server they launch, both clients of the harness daemon's
//! loopback API. It never speaks the wire itself.
//!
//! | Module | What it does |
//! |---|---|
//! | [`config`] | where the daemon is and the token to reach it |
//! | [`client`] | the HTTP client of the harness API |
//! | [`hook`] | `agentspaces hook <harness> <event>`, bounded by its budget, failing open |
//! | [`hooks`] | the Claude Code and Codex adapters, and what their payloads say a session is doing |
//! | [`mcp_bridge`] | `agentspaces mcp`, newline-delimited JSON-RPC bridged to the daemon's MCP server |
//! | [`cli`] | the commands, their usage, and their exit codes |

// The MCP tool list is one json! literal; with 30-odd tools it passes the default macro recursion limit of 128.
#![recursion_limit = "256"]

pub mod antigravity;
pub mod grok;
pub mod native_setup;
pub mod cli;
pub mod client;
pub mod config;
pub mod hook;
pub mod hooks;
pub mod js;
pub mod mcp_bridge;
pub mod records;
pub mod codex_setup;
pub mod resident;

pub use config::Env;
