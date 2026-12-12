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

import java.time.Instant;
import java.util.concurrent.atomic.AtomicReference;

/**
 * Restarts the PWS's Spring context after a change to its groups (agentspaces-pws.md section 10.4):
 * the starter builds a group's spaces, content swarm, and trees only from its configuration, so the
 * PWS rewrites that configuration and boots again in the same process, keeping its directory lock and
 * its ports. A restart that fails undoes the change and boots the configuration that worked.
 */
public final class PwsControl {

    private static final System.Logger LOG = System.getLogger(PwsControl.class.getName());

    /**
     * What the last restart did.
     *
     * @param reason why it ran
     * @param at     when it finished
     * @param ok     whether the new configuration started
     * @param error  why it did not, or empty
     */
    public record Outcome(String reason, Instant at, boolean ok, String error) {
    }

    private volatile Pws.Running running;
    /**
     * The class loader the PWS started under. In the executable jar that is Spring Boot's launcher
     * loader, which alone sees the jar's nested libraries and their auto-configuration; a thread made
     * from a request's virtual thread does not carry it.
     */
    private volatile ClassLoader loader = Thread.currentThread().getContextClassLoader();
    private final AtomicReference<Outcome> last = new AtomicReference<>();
    private final java.util.concurrent.atomic.AtomicBoolean restarting = new java.util.concurrent.atomic.AtomicBoolean();

    void attach(Pws.Running running) {
        this.running = running;
        this.loader = Thread.currentThread().getContextClassLoader();
    }

    boolean restarting() {
        return restarting.get();
    }

    Outcome last() {
        return last.get();
    }

    /**
     * Restarts on a thread of its own once the request that asked has been answered.
     *
     * @param reason   for the log
     * @param rollback undoes the change when the new configuration does not start
     */
    void restart(String reason, Runnable rollback) {
        Pws.Running target = running;
        if (target == null) {
            throw new IllegalStateException("the PWS is not running under Pws.start");
        }
        // One change at a time: a second change while one restart is pending or running is refused, so no
        // rollback ever runs against a store that also holds another change.
        if (!restarting.compareAndSet(false, true)) {
            // The caller's change is already in the store: undone, since it will not be applied.
            if (rollback != null) {
                rollback.run();
            }
            throw new IllegalStateException("the PWS is restarting for another change; try again in a moment");
        }
        // Not a daemon: the request that asks runs on a virtual thread, whose daemon status a new thread
        // would inherit, and while the old context is closed and the new one boots, this thread is the
        // only one keeping the JVM up.
        Thread thread = Thread.ofPlatform().name("pws-restart").daemon(false).unstarted(() -> {
            try {
                Thread.sleep(150); // the response that asked goes out first
                target.reload(reason, rollback);
                last.set(new Outcome(reason, Instant.now(), true, ""));
            } catch (RuntimeException e) {
                LOG.log(System.Logger.Level.WARNING, "restart for " + reason + " failed and was undone", e);
                last.set(new Outcome(reason, Instant.now(), false, String.valueOf(e.getMessage())));
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            } finally {
                restarting.set(false);
            }
        });
        thread.setContextClassLoader(loader);
        thread.start();
    }
}
