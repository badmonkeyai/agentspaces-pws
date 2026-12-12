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

import java.io.IOException;
import java.io.UncheckedIOException;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.util.List;

/**
 * The network exposure as this start applies it (agentspaces-pws.md PWS-N-02): the address it binds,
 * the ranges it allows, and the loopback port of the TLS listener the network forwarder feeds.
 *
 * @param exposure     the setting
 * @param bound        the address the network listeners bind, or null on loopback
 * @param allowed      the ranges a network connection must come from
 * @param internalPort the TLS listener's loopback port, or 0 on loopback
 */
record NetworkPlan(Exposure exposure, InetAddress bound, List<Exposure.Cidr> allowed, int internalPort) {

    static NetworkPlan of(Exposure exposure) {
        if (!exposure.network()) {
            return new NetworkPlan(exposure, null, List.of(), 0);
        }
        InetAddress bound = exposure.bindAddress();
        try (ServerSocket free = new ServerSocket()) {
            free.bind(new InetSocketAddress(InetAddress.getLoopbackAddress(), 0));
            return new NetworkPlan(exposure, bound, exposure.allowed(bound), free.getLocalPort());
        } catch (IOException e) {
            throw new UncheckedIOException("cannot find a loopback port for the TLS listener", e);
        }
    }

    boolean network() {
        return exposure.network();
    }

    boolean allows(InetAddress address) {
        return allowed.stream().anyMatch(c -> c.contains(address));
    }
}
