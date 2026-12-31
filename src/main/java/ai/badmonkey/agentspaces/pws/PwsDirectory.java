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
package ai.badmonkey.agentspaces.pws;

import java.nio.file.Path;

/**
 * The PWS's directory, {@code $AGENTSPACES_PWS_HOME} or {@code ~/.agentspaces/pws}
 * (agentspaces-pws.md PWS-P-01), and the files in it.
 *
 * @param root the directory
 */
record PwsDirectory(Path root) {

    /** The environment variable that moves the directory. */
    static final String ENV = "AGENTSPACES_PWS_HOME";

    static PwsDirectory defaultDirectory() {
        String env = System.getenv(ENV);
        return new PwsDirectory(env != null && !env.isBlank() ? Path.of(env)
                : Path.of(System.getProperty("user.home"), ".agentspaces", "pws"));
    }

    /** The developer's settings, written on first start and never overwritten. */
    Path settings() {
        return root.resolve("pws.yml");
    }

    /** What the PWS manages for the starter (keystore, listener, groups), rewritten on every start. */
    Path generated() {
        return root.resolve(".generated.yml");
    }

    Path keys() {
        return root.resolve("keys");
    }

    Path groups() {
        return root.resolve("groups");
    }

    Path content() {
        return root.resolve("content");
    }

    Path log() {
        return root.resolve("log");
    }

    /** The durable copy of every space, {@code spaces/<group id>/<space>.state} (srad/durable-spaces.md). */
    Path spaces() {
        return root.resolve("spaces");
    }

    /** The process log, {@code logs/pws.log}, rolled at 10 MB (PWS-Q-MNT-02); {@code log/} is the activity log. */
    Path processLog() {
        return root.resolve("logs").resolve("pws.log");
    }

    /** The SFS child's directory, {@code sfs/}: its peer keys in {@code sfs/keys} (pws-sfs-planner.md §6.10). */
    Path sfs() {
        return root.resolve("sfs");
    }

    Path token() {
        return root.resolve("token");
    }

    Path lock() {
        return root.resolve("pws.lock");
    }
}
