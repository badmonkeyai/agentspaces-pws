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
import ai.badmonkey.agentspaces.pdt.Pdt;
import org.springframework.context.SmartLifecycle;

import java.time.Duration;
import java.util.Optional;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;
import java.util.function.Function;

/**
 * The PWS as keeper of the harness file history (srad/developer-tools/harness-file-history.md, D6): every
 * {@link #EVERY} it opens each repository tree and fetches and holds the blobs of the current version and the
 * {@link #RECENT} before it ({@link FileHistory#keep}), so a file's history reads while every resident is offline.
 * Retention is the PDT's own ({@code agentspaces.pdt.retain}: 500 versions or 7 days, whichever keeps more).
 */
final class FileHistoryKeeper implements SmartLifecycle {

    private static final System.Logger LOG = System.getLogger(FileHistoryKeeper.class.getName());
    static final Duration EVERY = Duration.ofSeconds(15);
    /** The earlier versions whose blobs each pass fetches. */
    static final int RECENT = 20;

    private final AgentSpaces fleet;
    private final Function<String, Optional<Pdt>> pdts;
    private final Duration every;
    private final Set<String> holding = ConcurrentHashMap.newKeySet();
    private volatile ScheduledExecutorService ticker;

    FileHistoryKeeper(AgentSpaces fleet, Function<String, Optional<Pdt>> pdts, Duration every) {
        this.fleet = fleet;
        this.pdts = pdts;
        this.every = every;
    }

    /** One pass over every group; answers the blob fetches started. */
    int pass() {
        int started = 0;
        for (var group : FileHistory.groups(fleet, pdts)) {
            started += FileHistory.keep(group.getKey(), group.getValue(), holding, RECENT);
        }
        return started;
    }

    private void passQuietly() {
        try {
            pass();
        } catch (RuntimeException e) {
            LOG.log(System.Logger.Level.WARNING, "the file history keeper's pass failed", e);
        }
    }

    @Override
    public void start() {
        ticker = Executors.newSingleThreadScheduledExecutor(Thread.ofPlatform().daemon().name("pws-file-history").factory());
        ticker.scheduleWithFixedDelay(this::passQuietly, every.toMillis(), every.toMillis(), TimeUnit.MILLISECONDS);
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
