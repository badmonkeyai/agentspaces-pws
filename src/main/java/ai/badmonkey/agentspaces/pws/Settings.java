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

import org.yaml.snakeyaml.LoaderOptions;
import org.yaml.snakeyaml.Yaml;
import org.yaml.snakeyaml.constructor.SafeConstructor;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;

/**
 * The settings the PWS needs before Spring starts: the ports it checks and the home group's
 * admission, read from {@code pws.yml} with {@code --pws.*} arguments winning, as Spring reads them
 * later. Everything else is bound by {@link PwsProperties}.
 *
 * @param httpPort  the HTTP port (7670)
 * @param peerPort  the peer's loopback port (7671)
 * @param admission   the home group's admission, read once, when the PWS founds it
 * @param console     whether the core console runs beside the PWS
 * @param consolePort the console's loopback port (7673)
 */
record Settings(int httpPort, int peerPort, Admission admission, boolean console, int consolePort) {

    static final int HTTP_PORT = 7670;
    static final int PEER_PORT = 7671;
    static final int CONSOLE_PORT = 7673;

    static Settings read(Path file, List<String> args) {
        Map<String, Object> yaml = Map.of();
        if (Files.exists(file)) {
            try {
                Object loaded = new Yaml(new SafeConstructor(new LoaderOptions()))
                        .load(Files.readString(file, StandardCharsets.UTF_8));
                if (loaded instanceof Map<?, ?> map) {
                    @SuppressWarnings("unchecked")
                    Map<String, Object> typed = (Map<String, Object>) map;
                    yaml = typed;
                }
            } catch (IOException e) {
                throw new UncheckedIOException("cannot read " + file, e);
            }
        }
        int http = Integer.parseInt(value(yaml, args, "pws.http.port", String.valueOf(HTTP_PORT)));
        int peer = Integer.parseInt(value(yaml, args, "pws.peer.port", String.valueOf(PEER_PORT)));
        Admission admission = Admission.parse(value(yaml, args, "pws.home.admission", "open"));
        boolean console = Boolean.parseBoolean(value(yaml, args, "pws.console.enabled", "true"));
        int consolePort = Integer.parseInt(value(yaml, args, "pws.console.port", String.valueOf(CONSOLE_PORT)));
        return new Settings(http, peer, admission, console, consolePort);
    }

    /** The first-start {@code pws.yml}. */
    static String firstStart() {
        return """
                # Written by agentspaces-pws on first start (agentspaces-pws.md section 7.2). The PWS never
                # overwrites it; delete it to get a fresh one. Groups are managed by the PWS, not here.
                pws:
                  http:
                    port: %d                  # the web UI, the API (loopback only), and the beacon document
                  peer:
                    port: %d                  # the PWS peer, tcp on 127.0.0.1
                  home:
                    admission: open             # open or invite; read once, when the PWS founds the home group
                  console:
                    enabled: true               # the core console: your beacon and every member, on loopback, no sign-in
                    port: %d
                """.formatted(HTTP_PORT, PEER_PORT, CONSOLE_PORT);
    }

    private static String value(Map<String, Object> yaml, List<String> args, String key, String fallback) {
        String prefix = "--" + key + "=";
        for (String arg : args) {
            if (arg.startsWith(prefix)) {
                return arg.substring(prefix.length());
            }
        }
        Object node = yaml;
        for (String part : key.split("\\.")) {
            node = node instanceof Map<?, ?> map ? map.get(part) : null;
        }
        return node == null ? fallback : node.toString();
    }
}
