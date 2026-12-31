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
 * One member's position on the group's active mission, in the PWS's {@code status} space
 * (srad/developer-tools/pws-sfs-planner.md §3.3). One per member, replaced on each write, under a 15-minute lease.
 * The resident writes it for its sessions; the planner and the SME write their own.
 *
 * @param agent    the member's agent id
 * @param harness  the harness, or {@code sfs} for the planner and the SME
 * @param session  the session id, or null for an agent with no session
 * @param mission  the mission it works on (the {@link Mission}'s entry id), or null
 * @param task     the task or request it holds, or null
 * @param step     the plan step the task is, or 0
 * @param state    {@link #WORKING}, {@link #BLOCKED}, {@link #WAITING}, {@link #IDLE} or {@link #DONE}
 * @param note     one line on what it is doing, or null
 * @param next     one line on what it does next, or null
 * @param blockers what stops it, one line each
 */
public record Status(String agent, String harness, String session, String mission, String task, int step,
                     String state, String note, String next, List<String> blockers) {

    /** Working on a task. */
    public static final String WORKING = "working";
    /** Stopped by something it names in {@code blockers}. */
    public static final String BLOCKED = "blocked";
    /** Waiting on another member, a review or the owner. */
    public static final String WAITING = "waiting";
    /** Holding no task. */
    public static final String IDLE = "idle";
    /** Finished its task, or stopped. */
    public static final String DONE = "done";
    /** Every state. */
    public static final List<String> STATES = List.of(WORKING, BLOCKED, WAITING, IDLE, DONE);

    public Status {
        agent = Checks.required(agent, "agent");
        harness = Checks.required(harness, "harness");
        Checks.shortText(session, "session");
        Checks.shortText(mission, "mission");
        Checks.shortText(task, "task");
        if (step < 0) {
            throw new IllegalArgumentException("step must not be negative: " + step);
        }
        state = Checks.required(state, "state");
        if (!STATES.contains(state)) {
            throw new IllegalArgumentException("state must be working, blocked, waiting, idle or done: " + state);
        }
        Checks.shortText(note, "note");
        Checks.shortText(next, "next");
        blockers = Checks.list(blockers, "blockers");
    }
}
