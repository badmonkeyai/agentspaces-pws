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
package ai.badmonkey.agentspaces.sfs.planner;

import ai.badmonkey.agentspaces.agent.annotation.SpaceTake;
import ai.badmonkey.agentspaces.agent.remote.RemoteAction;
import ai.badmonkey.agentspaces.embabel.EmbabelRemoteActions;
import ai.badmonkey.agentspaces.sfs.OrderAdvice;
import ai.badmonkey.agentspaces.sfs.PlanDraft;
import ai.badmonkey.agentspaces.sfs.PlanReply;
import ai.badmonkey.agentspaces.sfs.PlanRequest;
import ai.badmonkey.agentspaces.spring.SpaceAgent;
import com.embabel.agent.api.annotation.AchievesGoal;
import com.embabel.agent.api.annotation.Action;
import com.embabel.agent.api.annotation.Agent;
import com.embabel.agent.api.common.OperationContext;
import org.springframework.beans.factory.ObjectProvider;

import java.time.Duration;
import java.util.Optional;

/**
 * The SFS Planner (pws-sfs-planner.md §3.7): an Embabel agent and a {@code @SpaceAgent}. Phase 0 proves its
 * shape: a platform-served take on {@link PlanRequest} in {@code plans} that asks the SME through the SME's card
 * and answers with the advice and whose it was. Phase 1 adds {@code readSrad}, {@code draftPlan}, {@code settle}
 * and {@code propose}.
 */
@Agent(name = Planner.NAME, description = "SFS Planner: turns an SRAD into a DAG of tasks and drives it to done")
@SpaceAgent(name = Planner.NAME, description = "SFS Planner: plans an SRAD's work as a DAG of tasks",
        goals = {"plan an SRAD's work"})
public class Planner {

    /** The agent's name, on its card and on the Embabel platform. */
    public static final String NAME = "sfs-planner";

    /** How long the planner waits for the SME's answer. */
    static final Duration SME_TIMEOUT = Duration.ofSeconds(60);

    private final ObjectProvider<EmbabelRemoteActions> bridge;

    public Planner(ObjectProvider<EmbabelRemoteActions> bridge) {
        this.bridge = bridge;
    }

    @Action
    @AchievesGoal(description = "a plan with the SME's advice on its order")
    @SpaceTake(space = "plans", pollTimeout = "PT0.2S", lease = "PT3M")
    public PlanReply plan(PlanRequest request, OperationContext context) {
        PlanDraft draft = new PlanDraft(request.mission(), request.steps());
        Optional<RemoteAction> sme = smeAction();
        if (sme.isEmpty()) {
            return new PlanReply(request.mission(), request.srad(), null, null, null, "no SME card in the group");
        }
        RemoteAction action = sme.get();
        Optional<OrderAdvice> advice = action.invoke(draft, OrderAdvice.class, SME_TIMEOUT);
        String by = action.card().agent().localName() + "@" + action.card().issuer().value();
        return advice.map(a -> new PlanReply(request.mission(), request.srad(), a.parallel(), a.ordered(), by, null))
                .orElseGet(() -> new PlanReply(request.mission(), request.srad(), null, null, null,
                        "the SME did not answer within " + SME_TIMEOUT.toSeconds() + " s"));
    }

    /** consultSme (§3.7): the SME's adviseOrder, found by its card's types, never by a peer address. */
    Optional<RemoteAction> smeAction() {
        EmbabelRemoteActions remote = bridge.getIfAvailable();
        if (remote == null) {
            return Optional.empty();
        }
        return remote.actions().consuming(PlanDraft.class).stream()
                .filter(a -> a.outputType().equals(OrderAdvice.class))
                .findFirst();
    }
}
