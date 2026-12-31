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
package ai.badmonkey.agentspaces.sfs.sme;

import ai.badmonkey.agentspaces.agent.annotation.SpaceTake;
import ai.badmonkey.agentspaces.sfs.OrderAdvice;
import ai.badmonkey.agentspaces.sfs.PlanDraft;
import ai.badmonkey.agentspaces.spring.SpaceAgent;
import com.embabel.agent.api.annotation.AchievesGoal;
import com.embabel.agent.api.annotation.Action;
import com.embabel.agent.api.annotation.Agent;
import com.embabel.agent.api.common.OperationContext;

import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;
import java.util.TreeMap;

/**
 * The Developer SME (pws-sfs-planner.md §3.8): an Embabel agent and a {@code @SpaceAgent} on a peer of its own, so
 * the planner, and any member, reaches it through its card. Each action is a platform-served take on its request
 * record in {@code plans}: the take runs as an Embabel process on this agent.
 *
 * <p>Phase 0 answers {@code adviseOrder} by the rule its prompt states first (two steps that change the same file
 * run in sequence; steps on separate files run in parallel). Phase 1 asks the model with the prompts in
 * {@code sme/prompts/}, and adds {@code fillSubtasks}, {@code reviewStep} and {@code triageDeviation}.
 */
@Agent(name = Sme.NAME, description = "Developer SME: advises the SFS Planner on order, subtasks and deviations")
@SpaceAgent(name = Sme.NAME, description = "Developer SME: advises on a plan's order, subtasks and deviations",
        goals = {"advise on a plan's order"})
public class Sme {

    /** The agent's name, on its card and on the Embabel platform. */
    public static final String NAME = "sfs-sme";

    @Action
    @AchievesGoal(description = "advice on which steps run in parallel and which in order")
    @SpaceTake(space = "plans", pollTimeout = "PT0.2S", lease = "PT2M")
    public OrderAdvice adviseOrder(PlanDraft draft, OperationContext context) {
        return adviseFor(draft);
    }

    /** The rule: a step that shares a file with an earlier one runs after it; the rest share a level. */
    public static OrderAdvice adviseFor(PlanDraft draft) {
        List<Set<String>> files = new ArrayList<>();
        for (String step : draft.steps()) {
            Set<String> set = new LinkedHashSet<>();
            int colon = step.indexOf(':');
            if (colon >= 0) {
                for (String file : step.substring(colon + 1).split(",")) {
                    if (!file.isBlank()) {
                        set.add(file.trim());
                    }
                }
            }
            files.add(set);
        }
        int[] level = new int[files.size()];
        List<String> ordered = new ArrayList<>();
        for (int j = 0; j < files.size(); j++) {
            for (int i = 0; i < j; i++) {
                for (String file : files.get(j)) {
                    if (files.get(i).contains(file)) {
                        ordered.add((i + 1) + "->" + (j + 1) + ": both change " + file);
                        level[j] = Math.max(level[j], level[i] + 1);
                        break;
                    }
                }
            }
        }
        TreeMap<Integer, List<String>> groups = new TreeMap<>();
        for (int j = 0; j < level.length; j++) {
            groups.computeIfAbsent(level[j], k -> new ArrayList<>()).add(Integer.toString(j + 1));
        }
        List<String> parallel = new ArrayList<>();
        groups.values().forEach(group -> parallel.add(String.join(",", group)));
        return new OrderAdvice(draft.mission(), parallel, ordered, NAME, "rules");
    }
}
