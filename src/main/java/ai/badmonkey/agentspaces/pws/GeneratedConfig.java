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

import java.nio.file.Path;
import java.util.List;

/**
 * The starter configuration the PWS manages (agentspaces-pws.md section 7.2), rewritten on every
 * start: the keystore under the PWS's directory, the loopback listener, the rendezvous and relay
 * roles, the content swarm, and one group per founding the PWS holds, joined with its
 * {@code founding-document}. The developer's {@code pws.yml} loads after it and wins.
 */
final class GeneratedConfig {

    /**
     * The Groovy console's data space: its recipes and card-catalog notebooks write there, and a notebook that
     * joins the PWS declares it (the console's PwsAddress.SPACES).
     */
    static final String DATA_SPACE = "data";

    /** The missions, their plan steps, deviations and the SFS agents' requests (pws-sfs-planner.md §3.1). */
    static final String PLANS_SPACE = "plans";

    /** One Status per member on the active mission (pws-sfs-planner.md §3.3). */
    static final String STATUS_SPACE = "status";

    /**
     * The spaces each group the PWS holds declares: the harness's, the file-share notices, and the Groovy
     * console's data space, so what the agents and notebooks write is kept while they are away.
     */
    static final List<String> SPACES = List.of("harness-notes", "harness-tasks", "harness-reservations",
            "harness-presence", "harness-live", SpaceRegistrar.SPACES, "harness-checkpoints", "harness-reviews", FileShare.NOTICE_SPACE,
            DATA_SPACE, ActivityView.INBOX, ActivityView.OUTBOX, ActivityView.METRICS, PLANS_SPACE, STATUS_SPACE);

    private GeneratedConfig() {
    }

    static String render(PwsDirectory dir, Settings settings, List<FoundingStore.Founded> groups,
                         List<JoinStore.Joined> joined) {
        return render(dir, settings, groups, joined, new CreatedSpaces(dir.groups()));
    }

    static String render(PwsDirectory dir, Settings settings, List<FoundingStore.Founded> groups,
                         List<JoinStore.Joined> joined, CreatedSpaces created) {
        StringBuilder out = new StringBuilder();
        out.append("# Written by agentspaces-pws on every start. Do not edit: change pws.yml instead.\n")
                .append("agentspaces:\n")
                .append("  keystore: ").append(quote(dir.keys())).append('\n')
                .append("  bind: 127.0.0.1:").append(settings.peerPort()).append('\n')
                .append("  roles: [ rendezvous, relay ]\n")
                .append("  security:\n")
                .append("    profile: dev-local\n")
                .append("  content:\n")
                .append("    enabled: true\n")
                .append("    store:\n")
                .append("      path: ").append(quote(dir.content())).append('\n')
                .append("  pdt:\n")
                .append("    enabled: true\n")
                // No group the PWS holds has a content key yet, and group-key sealing without one is none;
                // phase 2n, which brings invites and content keys, sets group-key for keyed groups.
                .append("    sealing: none\n")
                // the harness file history keeps 500 versions or 7 days, whichever keeps more (harness-file-history D2)
                .append("    retain:\n")
                .append("      versions: 500\n")
                .append("      age: 7d\n")
                .append("    store:\n")
                .append("      store: file\n")
                .append("      path: ").append(quote(dir.root().resolve("pdt"))).append('\n')
                .append(settings.console() ? "  console:\n    enabled: true\n    port: " + settings.consolePort()
                        + "\n    fleet-name: PWS\n" : "")
                .append("  groups:\n");
        for (FoundingStore.Founded group : groups) {
            out.append("    - name: ").append(group.name()).append('\n')
                    .append("      founding-document: \"").append(group.encoded()).append("\"\n")
                    .append("      membership: ").append(group.admission().word()).append('\n')
                    .append("      spaces:\n");
            for (String space : SPACES) {
                out.append("        - name: ").append(space).append('\n');
            }
            for (String space : created.of(group.name())) {
                out.append("        - name: ").append(space).append('\n');
            }
        }
        for (JoinStore.Joined group : joined) {
            out.append("    - name: ").append(group.name()).append('\n')
                    .append("      founding-document: \"").append(group.founded().encoded()).append("\"\n")
                    .append("      membership: ").append(group.founded().admission().word()).append('\n');
            if (!group.credential().isEmpty()) {
                // Base64 only: no quote or escape can reach the YAML (checked when stored).
                out.append("      join-credential: \"").append(group.credential()).append("\"\n");
            }
            if (!group.seeds().isEmpty()) {
                out.append("      seeds:\n");
                for (String seed : group.seeds()) {
                    out.append("        - \"").append(seed.replace("\"", "")).append("\"\n");
                }
            }
            if (!group.beacon().isEmpty()) {
                out.append("      bootstrap:\n")
                        .append("        order: [ seeds, url ]\n")
                        .append("        url: \"").append(group.beacon().replace("\"", "")).append("\"\n")
                        .append("        url-allow-plain: ").append(group.beacon().startsWith("http:")).append('\n')
                        .append("        url-allow-private: true\n");
            }
            out.append("      spaces:\n");
            for (String space : SPACES) {
                out.append("        - name: ").append(space).append('\n');
            }
            for (String space : created.of(group.name())) {
                out.append("        - name: ").append(space).append('\n');
            }
        }
        return out.toString();
    }

    private static String quote(Path path) {
        return "\"" + path.toAbsolutePath().toString().replace("\\", "\\\\").replace("\"", "\\\"") + "\"";
    }
}
