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

/**
 * The execution of one SRAD by the group, in the {@code plans} space (srad/developer-tools/pws-sfs-planner.md
 * §3.1). The planner writes it and changes it by take-then-write; the plan's steps are core {@code PlanStep}
 * entries tagged {@code plan.mission} with this entry's id.
 *
 * @param title     the SRAD's title, or the owner's
 * @param srad      repository-relative path of the SRAD
 * @param digest    SHA-256 of the SRAD's text when the plan was made, or null while drafting
 * @param revision  the plan's revision, from 1 (0 while drafting)
 * @param state     one of {@link #STATES}
 * @param request   the inbox request the mission answers, or null
 * @param owner     who asked
 * @param keepGoing whether the resident offers this mission's requests at Stop
 * @param width     the most steps open at once, 1 to {@link #MAX_WIDTH}; 0 for the default of {@link #DEFAULT_WIDTH}
 * @param summary   what the plan does and its open gates, or null
 */
public record Mission(String title, String srad, String digest, int revision, String state, String request,
                      String owner, boolean keepGoing, int width, String summary) {

    public static final String DRAFTING = "drafting";
    public static final String PROPOSED = "proposed";
    public static final String APPROVED = "approved";
    public static final String RUNNING = "running";
    public static final String PAUSED = "paused";
    public static final String DONE = "done";
    public static final String STOPPED = "stopped";
    public static final String FAILED = "failed";
    /** Every state, in the order a mission moves through them. */
    public static final List<String> STATES = List.of(DRAFTING, PROPOSED, APPROVED, RUNNING, PAUSED, DONE, STOPPED, FAILED);
    /** The steps open at once when {@code width} is 0. */
    public static final int DEFAULT_WIDTH = 4;
    /** The most steps a mission opens at once. */
    public static final int MAX_WIDTH = 16;

    public Mission {
        title = Checks.required(title, "title");
        srad = Checks.required(srad, "srad");
        Checks.shortText(digest, "digest");
        if (revision < 0) {
            throw new IllegalArgumentException("revision must not be negative: " + revision);
        }
        state = Checks.required(state, "state");
        if (!STATES.contains(state)) {
            throw new IllegalArgumentException("state must be one of " + STATES + ": " + state);
        }
        Checks.shortText(request, "request");
        owner = Checks.required(owner, "owner");
        if (width < 0 || width > MAX_WIDTH) {
            throw new IllegalArgumentException("width must be between 0 and " + MAX_WIDTH + ": " + width);
        }
        Checks.text(summary, "summary");
    }

    /** The steps open at once, with the default applied. */
    public int effectiveWidth() {
        return width == 0 ? DEFAULT_WIDTH : width;
    }
}
