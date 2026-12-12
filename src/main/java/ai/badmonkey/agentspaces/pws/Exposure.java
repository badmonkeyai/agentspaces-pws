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

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.net.Inet4Address;
import java.net.InetAddress;
import java.net.InterfaceAddress;
import java.net.NetworkInterface;
import java.net.SocketException;
import java.net.UnknownHostException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Locale;

/**
 * Where the PWS accepts connections (agentspaces-pws.md section 3.5, PWS-N-01, PWS-N-02):
 * {@code loopback} only, or {@code network} as well, on one address and only from the allowed CIDR
 * ranges. The developer sets it in the UI, which writes {@code exposure.json}; the PWS reads it at
 * each start.
 *
 * @param mode     {@code loopback} or {@code network}
 * @param address  the address to listen on with {@code network}: an IP or an interface name
 * @param allow    the CIDR ranges allowed to connect; empty means the address's own subnet
 * @param peerPort the TLS peer port on the network (7672)
 * @param httpPort the network HTTP port (7670): the beacon document, invites, join requests
 */
record Exposure(String mode, String address, List<String> allow, int peerPort, int httpPort) {

    static final String LOOPBACK = "loopback";
    static final String NETWORK = "network";
    static final String FILE = "exposure.json";
    private static final ObjectMapper JSON = new ObjectMapper();

    Exposure {
        mode = mode == null || mode.isBlank() ? LOOPBACK : mode.strip().toLowerCase(Locale.ROOT);
        if (!mode.equals(LOOPBACK) && !mode.equals(NETWORK)) {
            throw new IllegalArgumentException("exposure is loopback or network, not '" + mode + "'");
        }
        address = address == null ? "" : address.strip();
        allow = List.copyOf(allow == null ? List.of() : allow);
        for (String range : allow) {
            Cidr.parse(range);
        }
    }

    boolean network() {
        return mode.equals(NETWORK);
    }

    /** The exposure in {@code exposure.json}, else the defaults with the given ports. */
    static Exposure read(Path dir, int peerPort, int httpPort) {
        Path file = dir.resolve(FILE);
        if (!Files.exists(file)) {
            return new Exposure(LOOPBACK, "", List.of(), peerPort, httpPort);
        }
        try {
            JsonNode node = JSON.readTree(file.toFile());
            List<String> allow = new ArrayList<>();
            node.path("allow").forEach(a -> allow.add(a.asText()));
            return new Exposure(node.path("mode").asText(LOOPBACK), node.path("address").asText(""), allow,
                    peerPort, httpPort);
        } catch (IOException e) {
            throw new UncheckedIOException("cannot read " + file, e);
        }
    }

    void write(Path dir) {
        ObjectNode node = JSON.createObjectNode();
        node.put("mode", mode);
        node.put("address", address);
        ArrayNode list = node.putArray("allow");
        allow.forEach(list::add);
        OwnerFiles.write(dir.resolve(FILE), node.toPrettyString() + "\n");
    }

    /** The IPv4 address to bind: the literal, the named interface's, or the first site-local one. */
    InetAddress bindAddress() {
        try {
            if (!address.isEmpty() && address.matches("[0-9.]+")) {
                return InetAddress.getByName(address);
            }
            if (!address.isEmpty()) {
                NetworkInterface named = NetworkInterface.getByName(address);
                if (named == null) {
                    throw new IllegalArgumentException("no network interface named " + address);
                }
                return ipv4(named).orElseThrow(() ->
                        new IllegalArgumentException("the interface " + address + " has no IPv4 address"));
            }
            for (NetworkInterface each : Collections.list(NetworkInterface.getNetworkInterfaces())) {
                if (each.isUp() && !each.isLoopback()) {
                    for (InterfaceAddress a : each.getInterfaceAddresses()) {
                        if (a.getAddress() instanceof Inet4Address v4 && v4.isSiteLocalAddress()) {
                            return v4;
                        }
                    }
                }
            }
            throw new IllegalArgumentException("no site-local IPv4 address to listen on; name one");
        } catch (UnknownHostException | SocketException e) {
            throw new IllegalArgumentException("cannot resolve the network address " + address + ": " + e.getMessage());
        }
    }

    /** The allowed ranges: the configured ones, or the bind address's own subnet. */
    List<Cidr> allowed(InetAddress bound) {
        if (!allow.isEmpty()) {
            return allow.stream().map(Cidr::parse).toList();
        }
        try {
            NetworkInterface owner = NetworkInterface.getByInetAddress(bound);
            if (owner != null) {
                for (InterfaceAddress a : owner.getInterfaceAddresses()) {
                    if (a.getAddress().equals(bound)) {
                        return List.of(Cidr.of(bound, a.getNetworkPrefixLength()));
                    }
                }
            }
        } catch (SocketException ignored) {
            // the single address, below
        }
        return List.of(Cidr.of(bound, 32));
    }

    private static java.util.Optional<InetAddress> ipv4(NetworkInterface named) {
        for (InterfaceAddress a : named.getInterfaceAddresses()) {
            if (a.getAddress() instanceof Inet4Address v4) {
                return java.util.Optional.of(v4);
            }
        }
        return java.util.Optional.empty();
    }

    /** An IPv4 CIDR range. */
    record Cidr(int network, int prefix) {

        static Cidr parse(String text) {
            String[] parts = text.strip().split("/", -1);
            try {
                // Four dotted parts and at most one prefix: "10/8" would otherwise read as 0.0.0.10/8.
                if (parts.length > 2 || !parts[0].matches("[0-9]{1,3}(\\.[0-9]{1,3}){3}")
                        || (parts.length == 2 && !parts[1].matches("[0-9]{1,2}"))) {
                    throw new IllegalArgumentException("an allowed range is IPv4 CIDR, like 192.168.1.0/24: " + text);
                }
                InetAddress address = InetAddress.getByName(parts[0]);
                if (!(address instanceof Inet4Address)) {
                    throw new IllegalArgumentException("an allowed range is IPv4 CIDR, like 192.168.1.0/24: " + text);
                }
                return of(address, parts.length > 1 ? Integer.parseInt(parts[1]) : 32);
            } catch (UnknownHostException | NumberFormatException e) {
                throw new IllegalArgumentException("an allowed range is IPv4 CIDR, like 192.168.1.0/24: " + text);
            }
        }

        static Cidr of(InetAddress address, int prefix) {
            if (prefix < 0 || prefix > 32) {
                throw new IllegalArgumentException("a prefix is 0 to 32: " + prefix);
            }
            return new Cidr(toInt(address) & mask(prefix), prefix);
        }

        boolean contains(InetAddress address) {
            return address instanceof Inet4Address && (toInt(address) & mask(prefix)) == network;
        }

        @Override
        public String toString() {
            return ((network >>> 24) & 255) + "." + ((network >>> 16) & 255) + "." + ((network >>> 8) & 255) + "."
                    + (network & 255) + "/" + prefix;
        }

        private static int mask(int prefix) {
            return prefix == 0 ? 0 : -1 << (32 - prefix);
        }

        private static int toInt(InetAddress address) {
            byte[] b = address.getAddress();
            return ((b[0] & 255) << 24) | ((b[1] & 255) << 16) | ((b[2] & 255) << 8) | (b[3] & 255);
        }
    }
}
