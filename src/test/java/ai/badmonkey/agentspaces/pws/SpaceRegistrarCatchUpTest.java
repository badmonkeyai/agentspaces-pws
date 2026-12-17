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
import ai.badmonkey.agentspaces.api.space.Lease;
import ai.badmonkey.agentspaces.api.space.ReplicaState;
import ai.badmonkey.agentspaces.api.space.Space;
import ai.badmonkey.agentspaces.common.id.GroupId;
import ai.badmonkey.agentspaces.harness.records.SpaceInfo;
import ai.badmonkey.agentspaces.identity.PeerIdentity;
import ai.badmonkey.agentspaces.space.local.LocalSpace;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.time.InstantSource;
import java.util.List;
import java.util.Optional;

import static org.assertj.core.api.Assertions.assertThat;

/**
 * srad/replica-caught-up.md §6, the PWS: a restarted PWS starts from its file of {@code harness-spaces}, and the members
 * may hold names it lacks. Until that replica says it caught up, the registrar opens no created space, so the cap of 16
 * counts the group's names and not the ones this PWS happened to hold; once it is caught up, the next look opens them.
 * The space turns by hand, so no clock and no sleep decide it.
 */
class SpaceRegistrarCatchUpTest {

    @TempDir
    Path dir;

    /** A space whose replica is catching up until {@link #caughtUp}; everything else goes to the space it wraps. */
    static final class CatchingUp implements InvocationHandler {
        final Space inner;
        volatile ReplicaState state = ReplicaState.CATCHING_UP;

        CatchingUp(Space inner) {
            this.inner = inner;
        }

        Space space() {
            return (Space) Proxy.newProxyInstance(Space.class.getClassLoader(), new Class<?>[] {Space.class}, this);
        }

        void caughtUp() {
            state = ReplicaState.CAUGHT_UP;
        }

        @Override
        public Object invoke(Object proxy, Method m, Object[] args) throws Throwable {
            if (m.getName().equals("replicaState") && m.getParameterCount() == 0) {
                return state;
            }
            try {
                return m.invoke(inner, args);
            } catch (InvocationTargetException e) {
                throw e.getCause();
            }
        }
    }

    @Test
    void createdSpacesOpenOnlyOnceTheirInfoReplicaCaughtUp() throws Exception {
        PeerIdentity id = PeerIdentity.generate();
        AgentSpaces fleet = new AgentSpaces(id, InstantSource.system());
        AgentSpaces.GroupContext home = fleet.register("home", GroupId.fromFounding("pws-registrar-catch-up".getBytes(StandardCharsets.UTF_8)), null, null);
        CatchingUp infos = new CatchingUp(LocalSpace.builder(SpaceRegistrar.SPACES, id.agent("pws")).build());
        home.space(SpaceRegistrar.SPACES, infos.space());
        home.opener(name -> LocalSpace.builder(name, id.agent("pws")).build(), id.agent("pws"));
        infos.inner.write(new SpaceInfo("team-upload-retry", "The upload retry work", null, List.of(SpaceInfo.TASKS)), Lease.of(Duration.ofHours(1)));
        Files.createDirectories(dir.resolve("log"));
        PwsLog log = new PwsLog(dir.resolve("log"), fleet, InstantSource.system(), Duration.ofDays(1), Duration.ofMinutes(1), g -> Optional.empty(), null);
        CreatedSpaces created = new CreatedSpaces(dir.resolve("groups"));
        SpaceRegistrar registrar = new SpaceRegistrar(fleet, created, new PwsControl(), log, Duration.ofSeconds(15));

        assertThat(registrar.tick()).as("nothing opened from a replica still catching up").isEmpty();
        assertThat(home.spaceNames()).doesNotContain("team-upload-retry");
        assertThat(created.of("home")).isEmpty();

        infos.caughtUp();
        assertThat(registrar.tick()).containsEntry("home", List.of("team-upload-retry"));
        assertThat(home.spaceNames()).contains("team-upload-retry");
        assertThat(created.of("home")).containsExactly("team-upload-retry");
    }
}
