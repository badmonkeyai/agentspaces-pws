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
import ai.badmonkey.agentspaces.api.space.Space;
import ai.badmonkey.agentspaces.peering.node.PeerNode;
import ai.badmonkey.agentspaces.space.replicated.ReplicatedSpace;
import org.springframework.context.SmartLifecycle;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.time.Duration;
import java.util.Arrays;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;
import java.util.regex.Pattern;

/**
 * The PWS's durable copy of every space it holds (srad/durable-spaces.md section 3.2, DS-04, DS-05, DS-07), the
 * content swarm's space included (its manifests, so the Files page's swarm list survives a restart): one file
 * per group and space, {@code spaces/<group id>/<space>.state}, owner-only and replaced atomically. A space imports
 * its file as soon as the PWS holds it ({@link #restore()}: at construction for the declared spaces, before the fleet
 * sees this peer, and on the next look for a space opened later); a space is written a few seconds after it changed,
 * and at a clean stop. The file is the space's own sync delta ({@link ReplicatedSpace#exportState()}), so an import
 * checks every writer's signature and every claim exactly as a delta from a member: a changed file is refused entry
 * by entry, and an entry whose lease ended while the PWS was down stays gone. While the store is on, the PWS
 * advertises itself a keeper ({@link PeerNode#KEEPER_HINT}).
 */
final class SpaceStore implements SmartLifecycle {

    private static final System.Logger LOG = System.getLogger(SpaceStore.class.getName());
    /** A name used as a file name only when it is plain: no separators, no leading dot. */
    private static final Pattern PLAIN = Pattern.compile("[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}");
    static final String SUFFIX = ".state";

    private final Path dir;
    private final AgentSpaces fleet;
    private final Duration every;
    /** Each group's persistent trees, whose ref space (the heads) is kept too. */
    private final java.util.function.Function<String, java.util.Optional<ai.badmonkey.agentspaces.pdt.Pdt>> pdts;
    /** Spaces imported (or found with no file), by "group id/space". Guarded by this. */
    private final Set<String> restored = new HashSet<>();
    /** The change count each space had when it was last written. Guarded by this. */
    private final Map<String, Long> written = new HashMap<>();
    /** The SHA-256 of what each space's file holds. Guarded by this. */
    private final Map<String, byte[]> digests = new HashMap<>();
    private volatile ScheduledExecutorService ticker;
    private volatile boolean running;

    SpaceStore(Path dir, AgentSpaces fleet, PeerNode node, Duration every) {
        this(dir, fleet, node, every, group -> java.util.Optional.empty());
    }

    SpaceStore(Path dir, AgentSpaces fleet, PeerNode node, Duration every,
               java.util.function.Function<String, java.util.Optional<ai.badmonkey.agentspaces.pdt.Pdt>> pdts) {
        this.dir = dir;
        this.fleet = fleet;
        this.every = every;
        this.pdts = pdts;
        OwnerFiles.directory(dir);
        restore();
        node.resourceHint(PeerNode.KEEPER_HINT, "1");
    }

    /**
     * Imports the file of every space not restored yet.
     *
     * @return the number of spaces that took entries from their file
     */
    synchronized int restore() {
        int took = 0;
        for (Held held : held()) {
            if (!restored.add(held.key())) {
                continue;
            }
            Path file = held.file();
            if (!Files.isRegularFile(file)) {
                continue;
            }
            try {
                byte[] state = Files.readAllBytes(file);
                digests.put(held.key(), sha256(state));
                written.put(held.key(), -1L); // write again on the next look: the import moved the space
                if (held.space().importState(state)) {
                    took++;
                }
                LOG.log(System.Logger.Level.INFO, () -> "space " + held.space().name() + " restored from " + file);
            } catch (IOException | RuntimeException e) {
                LOG.log(System.Logger.Level.WARNING, "space " + held.space().name() + ": " + file
                        + " not restored", e);
            }
        }
        return took;
    }

    /**
     * Writes every space that changed since it was last written and whose bytes differ from its file.
     *
     * @return the number of files written
     */
    synchronized int flush() {
        int wrote = 0;
        for (Held held : held()) {
            if (!restored.contains(held.key())) {
                continue; // a space opened since the last look: its file is read first, on the next look
            }
            long signals = held.space().changeSignals();
            Long last = written.get(held.key());
            if (last != null && last == signals) {
                continue;
            }
            try {
                byte[] state = held.space().exportState();
                byte[] digest = sha256(state);
                if (!Arrays.equals(digest, digests.get(held.key()))) {
                    OwnerFiles.directory(held.file().getParent());
                    OwnerFiles.write(held.file(), state);
                    digests.put(held.key(), digest);
                    wrote++;
                }
                written.put(held.key(), signals);
            } catch (UncheckedIOException | IllegalStateException e) {
                LOG.log(System.Logger.Level.WARNING, "space " + held.space().name() + " not written", e);
            }
        }
        return wrote;
    }

    private void tickQuietly() {
        try {
            restore();
            flush();
        } catch (RuntimeException e) {
            LOG.log(System.Logger.Level.WARNING, "the space store's look failed", e);
        }
    }

    @Override
    public void start() {
        running = true;
        if (!every.isZero()) {
            ticker = Executors.newSingleThreadScheduledExecutor(Thread.ofPlatform().daemon().name("pws-store")
                    .factory());
            ticker.scheduleWithFixedDelay(this::tickQuietly, every.toMillis(), every.toMillis(),
                    TimeUnit.MILLISECONDS);
        }
    }

    @Override
    public void stop() {
        if (ticker != null) {
            ticker.shutdownNow();
            ticker = null;
        }
        if (running) {
            running = false;
            try {
                flush();
            } catch (RuntimeException e) {
                LOG.log(System.Logger.Level.WARNING, "the space store's last write failed", e);
            }
        }
    }

    @Override
    public boolean isRunning() {
        return running;
    }

    /** Stops before the fleet closes its spaces (AgentSpacesLifecycle, MAX - 1024), so the last write sees them. */
    @Override
    public int getPhase() {
        return Integer.MAX_VALUE - 1000;
    }

    /** Every replicated space the fleet holds whose group id and name make plain file names. */
    private java.util.List<Held> held() {
        java.util.List<Held> out = new java.util.ArrayList<>();
        for (String group : fleet.groupNames()) {
            AgentSpaces.GroupContext context = fleet.group(group);
            String id = context.id().value();
            if (!PLAIN.matcher(id).matches()) {
                continue;
            }
            for (String name : context.spaceNames()) {
                Space space;
                try {
                    space = context.space(name);
                } catch (IllegalArgumentException e) {
                    continue;
                }
                if (space instanceof ReplicatedSpace replicated && PLAIN.matcher(name).matches()) {
                    out.add(new Held(id + "/" + name, dir.resolve(id).resolve(name + SUFFIX), replicated));
                }
            }
            // The content swarm's own space (its manifests and holdings), so the Files page's swarm list survives
            // a restart instead of waiting for every member to advertise again.
            context.provider(ai.badmonkey.agentspaces.content.Content.TYPE)
                    .filter(ai.badmonkey.agentspaces.content.Content.class::isInstance)
                    .map(ai.badmonkey.agentspaces.content.Content.class::cast)
                    .map(ai.badmonkey.agentspaces.content.Content::space)
                    .filter(ReplicatedSpace.class::isInstance)
                    .map(ReplicatedSpace.class::cast)
                    .filter(replicated -> PLAIN.matcher(replicated.name()).matches()
                            && !context.spaceNames().contains(replicated.name()))
                    .ifPresent(replicated -> out.add(new Held(id + "/" + replicated.name(),
                            dir.resolve(id).resolve(replicated.name() + SUFFIX), replicated)));
            // The persistent trees' ref space (their heads), so a tree a member wrote, such as a repository's file
            // history, is listed at once after a restart instead of when its writer next renews its head.
            try {
                pdts.apply(group).map(ai.badmonkey.agentspaces.pdt.Pdt::refSpace)
                        .filter(ReplicatedSpace.class::isInstance)
                        .map(ReplicatedSpace.class::cast)
                        .filter(replicated -> PLAIN.matcher(replicated.name()).matches()
                                && !context.spaceNames().contains(replicated.name())
                                && out.stream().noneMatch(h -> h.space() == replicated))
                        .ifPresent(replicated -> out.add(new Held(id + "/" + replicated.name(),
                                dir.resolve(id).resolve(replicated.name() + SUFFIX), replicated)));
            } catch (RuntimeException notBuilt) {
                // the group's trees are not built yet: kept on the next look
            }
        }
        return out;
    }

    private record Held(String key, Path file, ReplicatedSpace space) {
    }

    private static byte[] sha256(byte[] bytes) {
        try {
            return MessageDigest.getInstance("SHA-256").digest(bytes);
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException(e);
        }
    }
}
