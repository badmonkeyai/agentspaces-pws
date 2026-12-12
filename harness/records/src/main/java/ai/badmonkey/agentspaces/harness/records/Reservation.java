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
package ai.badmonkey.agentspaces.harness.records;


/**
 * A lease on a resource a session is working on (D7). It grants nothing: the harness's own
 * permissions still decide whether a write happens.
 *
 * @param resource {@code worktree:}, {@code file:}, or {@code env:} followed by the resource
 * @param purpose why, or null
 * @param session the holding session
 */
public record Reservation(
        String resource,
        String purpose,
        String session) {

    /** A worktree, by path. */
    public static final String WORKTREE = "worktree:";

    /** A file, by path. */
    public static final String FILE = "file:";

    /** An environment, by name. */
    public static final String ENV = "env:";

    /** Checks the bounds and copies the lists. */
    public Reservation {
        resource = Checks.required(resource, "resource");
        if (!resource.startsWith(WORKTREE) && !resource.startsWith(FILE) && !resource.startsWith(ENV)) {
            throw new IllegalArgumentException("resource must start with worktree:, file:, or env:: " + resource);
        }
        Checks.shortText(purpose, "purpose");
        session = Checks.required(session, "session");
    }
}
