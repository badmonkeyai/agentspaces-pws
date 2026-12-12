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

import java.util.List;
import java.util.regex.Pattern;

/**
 * A space an agent created for a piece of work with others (agentspaces-harness.md D13). It lives in the
 * {@code harness-spaces} space: every member reads what the group's created spaces are for, and the
 * personal workspace opens each one, so it is kept while the agents that use it are away.
 *
 * @param name    {@code team-} and 1 to 40 lowercase letters, digits, or hyphens, so it never shadows a
 *                harness or platform space
 * @param purpose what the space is for, as its creator put it
 * @param repo    the repository the work is in, or null
 * @param kinds   what goes in it: {@code tasks}, {@code notes}, or both
 */
public record SpaceInfo(
        String name,
        String purpose,
        String repo,
        List<String> kinds) {

    /** The prefix every created space's name starts with. */
    public static final String PREFIX = "team-";

    /** A created space's name. */
    public static final Pattern NAME = Pattern.compile("team-[a-z0-9][a-z0-9-]{0,39}");

    /** Tasks (Task, Progress, Result). */
    public static final String TASKS = "tasks";

    /** Notes. */
    public static final String NOTES = "notes";

    /** Checks the bounds and copies the list. */
    public SpaceInfo {
        name = Checks.required(name, "name");
        if (!NAME.matcher(name).matches()) {
            throw new IllegalArgumentException("name must be team- and 1 to 40 lowercase letters, digits, or hyphens: "
                    + name);
        }
        purpose = Checks.required(purpose, "purpose");
        Checks.text(purpose, "purpose");
        Checks.shortText(repo, "repo");
        kinds = Checks.list(kinds, "kinds");
        for (String kind : kinds) {
            if (!kind.equals(TASKS) && !kind.equals(NOTES)) {
                throw new IllegalArgumentException("kinds holds tasks or notes, not " + kind);
            }
        }
    }
}
