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
package ai.badmonkey.agentspaces.sfs;

import java.util.List;

/**
 * Asks the planner for a plan (phase 0 spike, pws-sfs-planner.md §8): a mission, its SRAD, and the draft steps,
 * each {@code "title: file, file"}. Phase 1 replaces it with the Mission record and an SRAD the planner reads.
 *
 * @param mission the mission's id
 * @param srad    repository-relative path of the SRAD
 * @param steps   the draft steps, in SRAD order
 */
public record PlanRequest(String mission, String srad, List<String> steps) {

    public PlanRequest {
        steps = steps == null ? List.of() : List.copyOf(steps);
    }
}
