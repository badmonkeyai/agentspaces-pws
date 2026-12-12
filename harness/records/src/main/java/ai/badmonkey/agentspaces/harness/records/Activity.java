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
 * A session's intermediate output (agentspaces-harness.md D12, without PDT): what a Claude Code or
 * Codex session is planning, has just concluded, is being asked, or is editing, shared while it works
 * when the developer turned sharing on. Written by the session's own agent.
 *
 * <ul>
 *   <li>{@code plan}: the session's current plan, {@code text} in Markdown and {@code steps} as
 *       {@code "<status>: <step>"}; each new plan replaces the last.</li>
 *   <li>{@code turn}: the assistant's final message of a turn, in {@code text}.</li>
 *   <li>{@code prompt}: a user prompt, in {@code text}.</li>
 *   <li>{@code edit}: a note that a file is being edited: {@code paths} relative to the repository and a
 *       one-line {@code text} such as {@code "edit +3/-1"}, never the content; renewed while edits go on.</li>
 * </ul>
 *
 * @param session the session
 * @param harness the harness
 * @param repo    the repository, or null
 * @param kind    {@code plan}, {@code turn}, {@code prompt}, or {@code edit}
 * @param text    the plan, the message, the prompt, or the edit summary, or null
 * @param steps   the plan's steps, each {@code "<status>: <step>"}
 * @param paths   the files an edit touches, relative to the repository
 * @param turn    the harness's turn id, or null
 * @param at      when, in epoch milliseconds
 */
public record Activity(
        String session,
        String harness,
        String repo,
        String kind,
        String text,
        List<String> steps,
        List<String> paths,
        String turn,
        long at) {

    /** The session's current plan. */
    public static final String PLAN = "plan";

    /** The assistant's final message of a turn. */
    public static final String TURN = "turn";

    /** A user prompt. */
    public static final String PROMPT = "prompt";

    /** A note that a file is being edited. */
    public static final String EDIT = "edit";

    /** The kinds, in the order the docs list them. */
    public static final List<String> KINDS = List.of(PLAN, TURN, PROMPT, EDIT);

    /** Checks the bounds and copies the lists. */
    public Activity {
        session = Checks.required(session, "session");
        harness = Checks.required(harness, "harness");
        Checks.shortText(repo, "repo");
        kind = Checks.required(kind, "kind");
        if (!KINDS.contains(kind)) {
            throw new IllegalArgumentException("kind must be one of " + KINDS + ": " + kind);
        }
        Checks.text(text, "text");
        steps = Checks.list(steps, "steps");
        paths = Checks.list(paths, "paths");
        Checks.shortText(turn, "turn");
        if (at < 0) {
            throw new IllegalArgumentException("at must not be negative: " + at);
        }
    }
}
