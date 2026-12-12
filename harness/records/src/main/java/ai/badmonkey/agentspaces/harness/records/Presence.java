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

/**
 * The live roster entry of one harness session (D7): who is working where, with which
 * capabilities. Written by the session's own agent and renewed by its heartbeats. {@code base} and
 * {@code live} serve live working state (D12) and are null and empty until a session shares it.
 *
 * @param harness the harness, such as {@code claude-code} or {@code codex}
 * @param session the harness's session id
 * @param host the host name, or null
 * @param cwd the working directory, or null
 * @param repo the repository, or null
 * @param capabilities what the session offers: review, implement, document, test
 * @param since when the session registered, in epoch milliseconds
 * @param base the commit the worktree started from, or null
 * @param live the names of the session's live refs (D12)
 */
public record Presence(
        String harness,
        String session,
        String host,
        String cwd,
        String repo,
        List<String> capabilities,
        long since,
        String base,
        List<String> live) {

    /** Checks the bounds and copies the lists. */
    public Presence {
        harness = Checks.required(harness, "harness");
        session = Checks.required(session, "session");
        Checks.shortText(host, "host");
        Checks.shortText(cwd, "cwd");
        Checks.shortText(repo, "repo");
        capabilities = Checks.list(capabilities, "capabilities");
        if (since < 0) {
            throw new IllegalArgumentException("since must not be negative: " + since);
        }
        Checks.shortText(base, "base");
        live = Checks.list(live, "live");
    }
}
