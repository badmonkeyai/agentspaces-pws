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
package ai.badmonkey.agentspaces.harness.e2e;

import ai.badmonkey.agentspaces.agent.AgentSpaces;
import ai.badmonkey.agentspaces.api.space.Space;
import ai.badmonkey.agentspaces.api.space.Template;
import ai.badmonkey.agentspaces.harness.records.HarnessSchemas;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.SpringBootConfiguration;
import org.springframework.boot.autoconfigure.EnableAutoConfiguration;
import org.springframework.context.ConfigurableApplicationContext;
import org.springframework.context.annotation.Bean;

import java.nio.file.Path;
import java.time.Duration;
import java.util.List;
import java.util.function.Predicate;

/**
 * A Java fleet member beside the Rust resident: a Spring Boot starter peer that joins the resident's group by its
 * founding text with the resident as its seed, and reads the harness records the resident's session agents write, as
 * every other Java reader of the fleet does.
 */
@SpringBootConfiguration
@EnableAutoConfiguration
public class JavaPeer implements AutoCloseable {

    private ConfigurableApplicationContext context;

    @Bean
    ai.badmonkey.agentspaces.api.spi.SchemaRegistry harnessSchemas() {
        return new HarnessSchemas();
    }

    /** Joins the resident's group. */
    static JavaPeer join(Path keys, Resident resident) throws Exception {
        String[] args = {
                "--spring.main.web-application-type=none",
                "--spring.main.banner-mode=off",
                "--agentspaces.keystore=" + keys,
                "--agentspaces.bind=127.0.0.1:" + Resident.freePort(),
                "--agentspaces.security.profile=dev-local",
                "--agentspaces.groups[0].name=harness",
                "--agentspaces.groups[0].founding=" + Resident.FOUNDING,
                "--agentspaces.groups[0].seeds[0]=" + resident.seed(),
                "--agentspaces.groups[0].spaces[0].name=harness-presence",
                "--agentspaces.groups[0].spaces[1].name=harness-notes",
                "--agentspaces.groups[0].spaces[2].name=harness-live"};
        JavaPeer peer = new JavaPeer();
        peer.context = new SpringApplication(JavaPeer.class).run(args);
        return peer;
    }

    /** One of the group's spaces. */
    Space space(String name) {
        return context.getBean(AgentSpaces.class).group("harness").space(name);
    }

    /** The entries of {@code type} in {@code space} once {@code done} holds for them, within {@code within}. */
    <T> List<Space.Entry<T>> await(String space, Class<T> type, Predicate<List<Space.Entry<T>>> done,
                                   Duration within) throws InterruptedException {
        long deadline = System.nanoTime() + within.toNanos();
        List<Space.Entry<T>> entries = List.of();
        while (System.nanoTime() < deadline) {
            entries = space(space).readAllEntries(Template.of(type), 100);
            if (done.test(entries)) {
                return entries;
            }
            Thread.sleep(50);
        }
        return entries;
    }

    @Override
    public void close() {
        if (context != null) {
            context.close();
        }
    }
}
