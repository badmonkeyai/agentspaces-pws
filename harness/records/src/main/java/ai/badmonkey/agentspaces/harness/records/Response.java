/*
 * Copyright 2026 Bad Monkey, Inc.
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     https://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package ai.badmonkey.agentspaces.harness.records;

import java.util.List;
import java.util.Set;

/**
 * The group's answer to one request from its inbox (srad/developer-tools/pws-inbox.md §3.5), in the {@code outbox}
 * space. The resident writes it when the request completes or fails, and replaces it when the reviewer's verdict
 * arrives, so every request ends with one here for the rest of the group to see.
 *
 * @param request   the request's entry id in {@code inbox}
 * @param title     the request's title
 * @param state     {@link #UNVERIFIED}, {@link #VERIFIED}, {@link #CHANGES}, {@link #REJECTED}, {@link #FAILED} or
 *                  {@link #CANCELLED}
 * @param answer    the answer, or what the change did, or null
 * @param artifacts content roots: a longer report, the diff, logs
 * @param commits   commits or a branch
 * @param by        the agent that did the work
 * @param harness   that agent's harness, or null
 * @param reviewer  the agent that reviewed it, or null before a verdict
 * @param verdict   the reviewer's text, or null before a verdict
 * @param order     the {@link Order} that decided it (an owner's cancel, accept or reject, §3.8), or null; such an
 *                  answer is final, and a reviewer's later verdict leaves it as it is
 */
public record Response(
        String request,
        String title,
        String state,
        String answer,
        List<String> artifacts,
        List<String> commits,
        String by,
        String harness,
        String reviewer,
        String verdict,
        String order) {

    /** Done, and no reviewer has confirmed it yet. */
    public static final String UNVERIFIED = "unverified";
    /** A reviewer of another harness approved it. */
    public static final String VERIFIED = "verified";
    /** A reviewer asked for changes. */
    public static final String CHANGES = "changes";
    /** A reviewer rejected it; the request went back for another round. */
    public static final String REJECTED = "rejected";
    /** The work failed, or the run that took it ended without finishing. */
    public static final String FAILED = "failed";
    /** An owner's order cancelled the request before it finished (§3.8). */
    public static final String CANCELLED = "cancelled";
    /** Every state. */
    public static final Set<String> STATES = Set.of(UNVERIFIED, VERIFIED, CHANGES, REJECTED, FAILED, CANCELLED);

    public Response {
        request = Checks.required(request, "request");
        title = Checks.required(title, "title");
        state = Checks.required(state, "state");
        if (!STATES.contains(state)) {
            throw new IllegalArgumentException("state must be unverified, verified, changes, rejected, failed or cancelled: " + state);
        }
        Checks.text(answer, "answer");
        artifacts = Checks.list(artifacts, "artifacts");
        commits = Checks.list(commits, "commits");
        by = Checks.required(by, "by");
        Checks.shortText(harness, "harness");
        Checks.shortText(reviewer, "reviewer");
        Checks.text(verdict, "verdict");
        Checks.shortText(order, "order");
    }
}
