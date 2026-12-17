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
package ai.badmonkey.agentspaces.pws;

import ai.badmonkey.agentspaces.agent.AgentSpaces;
import ai.badmonkey.agentspaces.api.space.ReplicaState;
import ai.badmonkey.agentspaces.api.space.Space;
import ai.badmonkey.agentspaces.api.space.Template;
import ai.badmonkey.agentspaces.harness.records.SpaceInfo;
import org.springframework.context.SmartLifecycle;

import java.time.Duration;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;

/**
 * Opens the spaces agents create (agentspaces-harness.md D13). Every {@link #EVERY} it reads the
 * {@code SpaceInfo} entries of each group's {@code harness-spaces}; a name the group does not have yet, within
 * {@link CreatedSpaces#MAX_PER_GROUP}, is opened in the running peer ({@code GroupContext.open}: no restart, so
 * no member loses its connection) and stored, so the next start declares it with the harness spaces. A name
 * that fails to open is not stored and is tried again on the next look. A group's names are read only once its
 * {@code harness-spaces} replica has caught up with the group (SPEC §7.3, srad/replica-caught-up.md §6), so a PWS
 * that restarts beside members holding more names than its file did opens the group's first 16, not the first 16
 * it happens to hold.
 */
final class SpaceRegistrar implements SmartLifecycle {

    private static final System.Logger LOG = System.getLogger(SpaceRegistrar.class.getName());
    static final String SPACES = "harness-spaces";
    static final Duration EVERY = Duration.ofSeconds(15);
    private static final int SCAN = 500;

    private final AgentSpaces fleet;
    private final CreatedSpaces created;
    private final PwsControl control;
    private final PwsLog log;
    private final Duration every;
    private final Set<String> refused = new HashSet<>();
    /** The groups whose {@value #SPACES} replica is still catching up, each noted once. */
    private final Set<String> waiting = java.util.concurrent.ConcurrentHashMap.newKeySet();
    private volatile ScheduledExecutorService ticker;

    SpaceRegistrar(AgentSpaces fleet, CreatedSpaces created, PwsControl control, PwsLog log, Duration every) {
        this.fleet = fleet;
        this.created = created;
        this.control = control;
        this.log = log;
        this.every = every;
    }

    /** One look: answers the names it opened, by group (empty when it found nothing new). */
    Map<String, List<String>> tick() {
        Map<String, List<String>> added = new LinkedHashMap<>();
        if (control.restarting()) {
            return added; // the fleet is being replaced; the next one declares what is stored
        }
        for (String group : fleet.groupNames()) {
            AgentSpaces.GroupContext context = fleet.group(group);
            if (!context.spaceNames().contains(SPACES)) {
                continue;
            }
            Space infos = context.space(SPACES);
            if (infos.replicaState() != ReplicaState.CAUGHT_UP) {
                // srad/replica-caught-up.md §6: from a replica still catching up the first 16 names this look sees may
                // not be the group's first 16, so the cap would open and refuse the wrong ones; the next look tries again
                if (waiting.add(group)) {
                    LOG.log(System.Logger.Level.INFO, () -> "created spaces of " + group + " wait until " + SPACES
                            + " has caught up with the group");
                }
                continue;
            }
            waiting.remove(group);
            List<Space.Entry<SpaceInfo>> entries;
            try {
                entries = infos.readAllEntries(Template.of(SpaceInfo.class), SCAN);
            } catch (RuntimeException e) {
                continue; // a group still settling
            }
            List<String> stored = new ArrayList<>(created.of(group));
            List<String> opened = new ArrayList<>();
            String groupId = "aspace://" + context.id().value();
            for (Space.Entry<SpaceInfo> entry : entries) {
                String name = entry.value().name();
                if (!SpaceInfo.NAME.matcher(name).matches()) {
                    continue; // the record checks its name; a foreign writer's bad one is skipped
                }
                if (stored.contains(name) && context.spaceNames().contains(name)) {
                    continue; // open and stored already (a renewed SpaceInfo, say)
                }
                String actor = entry.issuer() == null ? null : entry.issuer().toString();
                if (!stored.contains(name) && stored.size() >= CreatedSpaces.MAX_PER_GROUP) {
                    if (refused.add(group + "/" + name)) {
                        log.write("space.refused", groupId, actor, "space " + name + " not opened: the group has "
                                + CreatedSpaces.MAX_PER_GROUP + " created spaces", Map.of("space", name));
                    }
                    continue;
                }
                try {
                    context.open(name);
                } catch (RuntimeException e) {
                    LOG.log(System.Logger.Level.WARNING, "could not open space " + name + " in " + group, e);
                    continue;
                }
                if (!stored.contains(name)) {
                    stored.add(name);
                    created.set(group, stored);
                }
                opened.add(name);
                log.write("space.created", groupId, actor, "space " + name + " opened: " + entry.value().purpose(),
                        Map.of("space", name));
            }
            if (!opened.isEmpty()) {
                added.put(group, opened);
            }
        }
        return added;
    }

    private void tickQuietly() {
        try {
            tick();
        } catch (RuntimeException e) {
            LOG.log(System.Logger.Level.WARNING, "looking for created spaces failed", e);
        }
    }

    @Override
    public void start() {
        ticker = Executors.newSingleThreadScheduledExecutor(Thread.ofPlatform().daemon().name("pws-spaces").factory());
        ticker.scheduleWithFixedDelay(this::tickQuietly, every.toMillis(), every.toMillis(), TimeUnit.MILLISECONDS);
    }

    @Override
    public void stop() {
        if (ticker != null) {
            ticker.shutdownNow();
            ticker = null;
        }
    }

    @Override
    public boolean isRunning() {
        return ticker != null;
    }
}
