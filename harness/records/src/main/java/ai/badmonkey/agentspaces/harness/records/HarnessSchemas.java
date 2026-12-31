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

import ai.badmonkey.agentspaces.api.spi.SchemaRegistry;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Optional;
import java.util.concurrent.ConcurrentHashMap;

/**
 * The schema registry of the harness (agentspaces-harness.md D4): each harness record is named
 * {@code aspace:harness/<Name>@1}, the name a peer in any language writes and matches, and
 * every other type keeps the default {@code <fully qualified class name>#v1}, so the content
 * swarm's manifests and every library record keep the names the rest of the fleet uses.
 *
 * <p>Declared as the application's {@code SchemaRegistry} bean, it names every space the
 * starter builds and every card the binder publishes.
 */
public final class HarnessSchemas implements SchemaRegistry {

    /** The prefix of every harness schema name. */
    public static final String NAMESPACE = "aspace:harness/";

    /** The version suffix of the first form of every harness record. */
    public static final String VERSION = "@1";

    /**
     * The harness records, in the order D4 lists them, then {@link Activity} (D12), {@link SpaceInfo} (D13) and
     * {@link Data} (D14), then {@link Bid} and {@link Metric} (srad/harness-task-bidding.md) and {@link Response}
     * and {@link Order} (srad/developer-tools/pws-inbox.md), then {@link Status}, {@link Mission} and {@link Deviation}
     * (srad/developer-tools/pws-sfs-planner.md).
     */
    public static final List<Class<? extends Record>> RECORDS = List.of(
            Note.class, Task.class, Progress.class, Result.class, Reservation.class, Presence.class,
            Checkpoint.class, Activity.class, SpaceInfo.class, Data.class, Bid.class, Metric.class, Response.class,
            Order.class, Status.class, Mission.class, Deviation.class);

    private static final String DEFAULT_SUFFIX = "#v1";

    private final Map<Class<?>, String> harness;
    private final Map<String, Class<?>> byName = new ConcurrentHashMap<>();

    /** A registry with every harness record registered. */
    public HarnessSchemas() {
        Map<Class<?>, String> names = new LinkedHashMap<>();
        for (Class<? extends Record> type : RECORDS) {
            String name = nameOf(type.getSimpleName());
            names.put(type, name);
            byName.put(name, type);
        }
        this.harness = Map.copyOf(names);
    }

    /**
     * The schema name of a harness record by its simple name.
     *
     * @param simpleName such as {@code Note}
     * @return such as {@code aspace:harness/Note@1}
     */
    public static String nameOf(String simpleName) {
        Objects.requireNonNull(simpleName, "simpleName");
        return NAMESPACE + simpleName + VERSION;
    }

    @Override
    public String register(Class<?> entryType) {
        Objects.requireNonNull(entryType, "entryType");
        String name = nameFor(entryType);
        byName.putIfAbsent(name, entryType);
        return name;
    }

    @Override
    public String schemaNameOf(Class<?> entryType) {
        Objects.requireNonNull(entryType, "entryType");
        String name = nameFor(entryType);
        if (!byName.containsKey(name)) {
            throw new IllegalArgumentException("unregistered entry type: " + entryType.getName());
        }
        return name;
    }

    @Override
    public Optional<Class<?>> classFor(String schemaName) {
        return Optional.ofNullable(byName.get(schemaName));
    }

    private String nameFor(Class<?> entryType) {
        String name = harness.get(entryType);
        return name != null ? name : entryType.getName() + DEFAULT_SUFFIX;
    }
}
