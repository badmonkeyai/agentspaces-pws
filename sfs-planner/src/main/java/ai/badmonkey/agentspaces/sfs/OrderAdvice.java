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
 * The SME's advice on a draft's order (§3.8 {@code adviseOrder}).
 *
 * @param mission  the mission's id
 * @param parallel groups of steps that can run at once, each {@code "1,3"}, in the order the groups run
 * @param ordered  pairs that must stay in order and why, each {@code "1->2: both change F"}
 * @param by       the SME's agent name
 * @param basis    {@code rules} for the built-in rules, {@code model} once the SME asks its model (phase 1)
 */
public record OrderAdvice(String mission, List<String> parallel, List<String> ordered, String by, String basis) {

    public OrderAdvice {
        parallel = parallel == null ? List.of() : List.copyOf(parallel);
        ordered = ordered == null ? List.of() : List.copyOf(ordered);
    }
}
