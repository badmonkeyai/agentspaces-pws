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
 * The planner's answer to a {@link PlanRequest}: the order the SME advised and whose advice it took (PSP-PL-04).
 *
 * @param mission   the mission's id
 * @param srad      the SRAD the plan is for
 * @param parallel  the SME's parallel groups
 * @param ordered   the SME's ordered pairs
 * @param advisedBy the card the advice came through, {@code <agent>@<peer>}; null when no SME answered
 * @param note      why there is no advice, or null
 */
public record PlanReply(String mission, String srad, List<String> parallel, List<String> ordered, String advisedBy,
                        String note) {

    public PlanReply {
        parallel = parallel == null ? List.of() : List.copyOf(parallel);
        ordered = ordered == null ? List.of() : List.copyOf(ordered);
    }
}
