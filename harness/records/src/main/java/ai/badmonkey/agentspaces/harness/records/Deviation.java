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
 * Something a mission step's work found that the plan did not expect, in the {@code plans} space
 * (srad/developer-tools/pws-sfs-planner.md §3.9). The planner asks the SME to triage it, then notes it, or plans
 * it into a new revision once the owner accepts, or records the owner's decline.
 *
 * @param mission  the mission's entry id
 * @param step     the step it was found on, or 0 for the mission as a whole (a changed SRAD)
 * @param task     the task or request it was found on, or null
 * @param kind     one of {@link #KINDS}
 * @param note     what was found
 * @param proposal the steps the finder suggests, as text, or null
 * @param by       who found it
 * @param state    one of {@link #STATES}
 * @param revision the revision that answers it once {@link #PLANNED}, else 0
 * @param reason   why it was noted or declined, or null
 */
public record Deviation(String mission, int step, String task, String kind, String note, String proposal, String by,
                        String state, int revision, String reason) {

    public static final String NEW_WORK = "new-work";
    public static final String BLOCKER = "blocker";
    public static final String DESIGN_CHANGE = "design-change";
    public static final String DEFECT = "defect";
    public static final String SCOPE_CUT = "scope-cut";
    /** Every kind. */
    public static final List<String> KINDS = List.of(NEW_WORK, BLOCKER, DESIGN_CHANGE, DEFECT, SCOPE_CUT);

    public static final String OPEN = "open";
    public static final String NOTED = "noted";
    public static final String PLANNED = "planned";
    public static final String DECLINED = "declined";
    /** Every state. */
    public static final List<String> STATES = List.of(OPEN, NOTED, PLANNED, DECLINED);

    public Deviation {
        mission = Checks.required(mission, "mission");
        if (step < 0) {
            throw new IllegalArgumentException("step must not be negative: " + step);
        }
        Checks.shortText(task, "task");
        kind = Checks.required(kind, "kind");
        if (!KINDS.contains(kind)) {
            throw new IllegalArgumentException("kind must be one of " + KINDS + ": " + kind);
        }
        if (note == null || note.isBlank()) {
            throw new IllegalArgumentException("note must not be blank");
        }
        Checks.text(note, "note");
        Checks.text(proposal, "proposal");
        by = Checks.required(by, "by");
        state = Checks.required(state, "state");
        if (!STATES.contains(state)) {
            throw new IllegalArgumentException("state must be one of " + STATES + ": " + state);
        }
        if (revision < 0) {
            throw new IllegalArgumentException("revision must not be negative: " + revision);
        }
        if (PLANNED.equals(state) && revision == 0) {
            throw new IllegalArgumentException("a planned deviation names its revision");
        }
        Checks.text(reason, "reason");
    }
}
