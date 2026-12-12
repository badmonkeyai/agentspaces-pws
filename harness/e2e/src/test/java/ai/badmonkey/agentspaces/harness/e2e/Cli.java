/*
 * Copyright 2026 Bad Monkey, Inc.
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *      https://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package ai.badmonkey.agentspaces.harness.e2e;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

import org.junit.jupiter.api.Assumptions;

/**
 * The {@code agentspaces} command the end-to-end tests drive, from {@code -Dharness.cli} or
 * {@code AGENTSPACES_CLI}: an executable (the Rust harness binary) or a {@code .js} entry point that
 * runs under {@code node} (the archived TypeScript CLI, until the Rust binary lands). With neither
 * set, the tests that need it are skipped with this message; {@code verify.sh} always sets it.
 */
final class Cli {

    static final String MISSING = "set -Dharness.cli (or AGENTSPACES_CLI) to the agentspaces command";

    private Cli() {
    }

    static Path path() {
        String value = System.getProperty("harness.cli", "");
        if (value.isBlank()) {
            value = System.getenv().getOrDefault("AGENTSPACES_CLI", "");
        }
        return value.isBlank() ? null : Path.of(value).toAbsolutePath();
    }

    /** Skips the calling test when no command is configured, and fails it when the path is wrong. */
    static void require() {
        Path cli = path();
        Assumptions.assumeTrue(cli != null, MISSING);
        if (!Files.exists(cli)) {
            throw new IllegalStateException("harness.cli names " + cli + ", which does not exist");
        }
    }

    /** The argv prefix that runs the command: {@code node <file>} for a script, the file alone otherwise. */
    static List<String> argv() {
        Path cli = path();
        List<String> argv = new ArrayList<>();
        if (cli.toString().endsWith(".js")) {
            argv.add("node");
        }
        argv.add(cli.toString());
        return argv;
    }
}
