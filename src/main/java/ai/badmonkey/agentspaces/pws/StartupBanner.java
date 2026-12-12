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

import ai.badmonkey.agentspaces.bootstrap.BeaconDocument;

import java.nio.file.Path;

/**
 * What the PWS prints to stdout each time it comes up: the beacon URL, the home group's id, and a
 * starter snippet, so the developer can paste them into another tool. It holds no secret: the install
 * token and sign-in links never appear here.
 *
 * @param version       the PWS version
 * @param url           the loopback HTTP address, {@code http://127.0.0.1:<port>}
 * @param peerPort      the peer's loopback port
 * @param peerId        the PWS peer's PeerID
 * @param home          the home group's {@code aspace://} id
 * @param admission     the home group's admission
 * @param consolePort   the console's port, or 0 when the console is off
 * @param networkBeacon the beacon URL on the network, or null on loopback
 * @param addressFile   where local clients find this PWS
 * @param directory     the PWS's directory
 */
record StartupBanner(String version, String url, int peerPort, String peerId, String home, Admission admission,
                     int consolePort, String networkBeacon, Path addressFile, Path directory) {

    /** The beacon document's loopback URL. */
    String beacon() {
        return url + BeaconDocument.WELL_KNOWN;
    }

    /** The text, ending in a newline. */
    String render() {
        StringBuilder out = new StringBuilder();
        out.append('\n')
                .append("AgentSpaces PWS ").append(version).append(" is up\n")
                .append('\n')
                .append("  beacon          ").append(beacon()).append('\n')
                .append("  home group id   ").append(home).append('\n')
                .append("  home admission  ").append(admission.word()).append('\n')
                .append("  peer            127.0.0.1:").append(peerPort).append('\n')
                .append("  peer id         ").append(peerId).append('\n')
                .append("  web UI          ").append(url).append("   (sign in: java -jar agentspaces-pws-")
                .append(version).append("-exec.jar open)\n");
        if (consolePort > 0) {
            out.append("  console         http://127.0.0.1:").append(consolePort).append('\n');
        }
        if (networkBeacon != null) {
            out.append("  network beacon  ").append(networkBeacon).append('\n');
        }
        out.append("  address file    ").append(addressFile).append('\n')
                .append('\n')
                .append("  A Spring Boot starter peer joins home with:\n")
                .append('\n')
                .append("    agentspaces:\n")
                .append("      groups:\n")
                .append("        - name: home\n")
                .append("          join: ").append(home).append('\n')
                .append("          bootstrap:\n")
                .append("            order: [ url ]\n")
                .append("            url: ").append(beacon()).append('\n')
                .append("            url-allow-plain: true\n")
                .append("            url-allow-private: true\n");
        if (admission == Admission.INVITE) {
            out.append('\n')
                    .append("  home admits by invite: your own clients use ")
                    .append(directory.resolve("local").resolve("home.invite")).append(",\n")
                    .append("  other peers need an invite key or an approval from the web UI.\n");
        }
        return out.append('\n').toString();
    }
}
