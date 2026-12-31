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

import ai.badmonkey.agentspaces.agent.AgentSpaces;
import ai.badmonkey.agentspaces.sfs.planner.PlannerApp;
import ai.badmonkey.agentspaces.sfs.sme.Sme;
import ai.badmonkey.agentspaces.sfs.sme.SmePeer;
import com.embabel.agent.api.annotation.support.AgentMetadataReader;
import com.embabel.agent.core.AgentPlatform;
import org.springframework.boot.builder.SpringApplicationBuilder;
import org.springframework.context.ConfigurableApplicationContext;

import java.io.InputStream;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/**
 * The SFS child the PWS runs beside itself (pws-sfs-planner.md §6.10): two peers in one JVM, each with a key of its
 * own in the home group. The planner's peer holds the JVM's one Embabel platform; the SME's peer holds only the
 * AgentSpaces starter, and the SME's agent is deployed onto the planner's platform, so its takes still run as
 * Embabel processes while its card names its own peer.
 *
 * <p>Arguments, all {@code --name=value}:
 * <ul>
 *   <li>{@code --sfs.join=aspace://<home id>} and {@code --sfs.beacon=<url>}: join through the PWS beacon; or
 *       {@code --sfs.founding=<text>} and {@code --sfs.seed=<host:port>}, for tests;</li>
 *   <li>{@code --sfs.home=<dir>}: keys live in {@code <dir>/keys/planner} and {@code <dir>/keys/sme};</li>
 *   <li>{@code --sfs.watch-stdin=false}: keep running when standard input closes (the PWS closes it to stop us).</li>
 * </ul>
 * Anything else passes to both contexts as a Spring property.
 */
public final class Sfs {

    /** The group both peers join. */
    public static final String GROUP = "home";
    /** The space the plan, the requests and the advice live in (§3.1). */
    public static final String PLANS = "plans";

    private Sfs() {
    }

    public static void main(String[] args) throws Exception {
        Options options = Options.parse(args);
        Running running = start(options);
        Runtime.getRuntime().addShutdownHook(new Thread(running::close, "sfs-shutdown"));
        if (options.watchStdin()) {
            // The PWS holds our standard input; when it exits or stops us, the pipe closes and we leave (§6.10).
            InputStream in = System.in;
            while (in.read() >= 0) {
                // nothing to read; we only wait for the end
            }
            running.close();
            System.exit(0);
        }
    }

    /** Starts both peers: the planner's first, as its context brings the platform and the take invoker. */
    public static Running start(Options options) {
        ConfigurableApplicationContext planner = new SpringApplicationBuilder(PlannerApp.class)
                .properties(options.peer("planner", true))
                .run(options.args(true));
        try {
            Sme sme = new Sme();
            AgentPlatform platform = planner.getBean(AgentPlatform.class);
            AgentMetadataReader reader = planner.getBeanProvider(AgentMetadataReader.class)
                    .getIfAvailable(AgentMetadataReader::new);
            platform.deploy(Objects.requireNonNull(reader.createAgentMetadata(sme), "the SME is not an Embabel agent"));
            ConfigurableApplicationContext smePeer = new SpringApplicationBuilder(SmePeer.class)
                    .properties(options.peer("sme", false))
                    .run(options.args(false));
            try {
                smePeer.getBean(AgentSpaces.class).bind(sme);
            } catch (RuntimeException e) {
                smePeer.close();
                throw e;
            }
            return new Running(planner, smePeer);
        } catch (RuntimeException e) {
            planner.close();
            throw e;
        }
    }

    /** Both running peers; closing stops the SME's first, then the planner's. */
    public static final class Running implements AutoCloseable {

        private final ConfigurableApplicationContext planner;
        private final ConfigurableApplicationContext sme;

        Running(ConfigurableApplicationContext planner, ConfigurableApplicationContext sme) {
            this.planner = planner;
            this.sme = sme;
        }

        public ConfigurableApplicationContext planner() {
            return planner;
        }

        public ConfigurableApplicationContext sme() {
            return sme;
        }

        @Override
        public synchronized void close() {
            try {
                if (sme.isActive()) {
                    sme.close();
                }
            } finally {
                if (planner.isActive()) {
                    planner.close();
                }
            }
        }
    }

    /**
     * What the child was started with.
     *
     * @param join       the home group's address, {@code aspace://<id>}, or null with a founding
     * @param beacon     the PWS beacon's URL, with {@code join}
     * @param founding   the group's founding text, for tests, or null
     * @param seed       a member to dial, {@code host:port}, with {@code founding}
     * @param home       the child's directory
     * @param watchStdin whether the child leaves when standard input closes
     * @param extra      more Spring properties, as {@code --name=value}
     */
    public record Options(String join, String beacon, String founding, String seed, Path home, boolean watchStdin,
                          List<String> extra) {

        public Options {
            if ((join == null) == (founding == null)) {
                throw new IllegalArgumentException("give --sfs.join (with --sfs.beacon) or --sfs.founding (with"
                        + " --sfs.seed)");
            }
            if (join != null && !join.startsWith("aspace://")) {
                throw new IllegalArgumentException("--sfs.join names aspace://<home id>: " + join);
            }
            if (join != null && beacon == null) {
                throw new IllegalArgumentException("--sfs.join needs --sfs.beacon");
            }
            Objects.requireNonNull(home, "--sfs.home");
            extra = extra == null ? List.of() : List.copyOf(extra);
        }

        static Options parse(String[] args) {
            Map<String, String> sfs = new LinkedHashMap<>();
            List<String> extra = new ArrayList<>();
            for (String arg : args) {
                if (arg.startsWith("--sfs.") && arg.contains("=")) {
                    int eq = arg.indexOf('=');
                    sfs.put(arg.substring(6, eq), arg.substring(eq + 1));
                } else {
                    extra.add(arg);
                }
            }
            String home = sfs.getOrDefault("home",
                    Path.of(System.getProperty("user.home"), ".agentspaces", "pws", "sfs").toString());
            return new Options(sfs.get("join"), sfs.get("beacon"), sfs.get("founding"), sfs.get("seed"),
                    Path.of(home), !"false".equals(sfs.get("watch-stdin")), extra);
        }

        /** The properties one peer runs with. */
        Map<String, Object> peer(String name, boolean planner) {
            Map<String, Object> p = new LinkedHashMap<>();
            p.put("spring.main.web-application-type", "none");
            p.put("spring.main.banner-mode", "off");
            p.put("spring.application.name", "sfs-" + name);
            p.put("agentspaces.security.profile", "dev-local");
            p.put("agentspaces.keystore", home.resolve("keys").resolve(name).toString());
            // No agentspaces.bind: both peers dial out only, as the resident does, and reach each other through the
            // PWS, so the child listens on no port (§6.10; the phase 0 spike proved it).
            p.put("agentspaces.tick-millis", "200");
            p.put("agentspaces.groups[0].name", GROUP);
            if (join != null) {
                p.put("agentspaces.groups[0].join", join);
                p.put("agentspaces.groups[0].bootstrap.url", beacon);
                p.put("agentspaces.groups[0].bootstrap.url-allow-plain", "true");
                p.put("agentspaces.groups[0].bootstrap.url-allow-private", "true");
            } else {
                p.put("agentspaces.groups[0].founding", founding);
                p.put("agentspaces.groups[0].seeds[0]", seed);
            }
            p.put("agentspaces.groups[0].spaces[0].name", PLANS);
            if (planner) {
                p.put("agentspaces.embabel.deploy-poll-millis", "250");
            }
            return p;
        }

        /** The command line one context runs with; Embabel's own default model yields only to a command-line value. */
        String[] args(boolean planner) {
            List<String> args = new ArrayList<>(extra);
            if (planner && extra.stream().noneMatch(a -> a.startsWith("--embabel.models.default-llm="))) {
                args.add("--embabel.models.default-llm=" + PlannerApp.SCRIPTED);
            }
            return args.toArray(String[]::new);
        }
    }
}
