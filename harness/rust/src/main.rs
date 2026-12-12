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

//! `agentspaces`: see [`agentspaces_harness::cli`].

use agentspaces_harness::{Env, cli};

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let is_hook = argv.first().is_some_and(|c| c == "hook");
    let resident = argv.first().is_some_and(|c| c == "resident");
    if resident {
        agentspaces_harness::resident::logfile::init(&Env::from_process());
    }
    let built = if resident {
        tokio::runtime::Builder::new_multi_thread().enable_all().build()
    } else {
        tokio::runtime::Builder::new_current_thread().enable_all().build()
    };
    let runtime = match built {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("agentspaces: {e}");
            std::process::exit(if is_hook { 0 } else { 1 });
        }
    };
    let code = runtime.block_on(cli::main(&argv, &Env::from_process()));
    // The bridge's stdin reader is a blocking thread; do not wait for it.
    runtime.shutdown_background();
    std::process::exit(code);
}
