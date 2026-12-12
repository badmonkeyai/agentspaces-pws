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

import com.sun.net.httpserver.HttpServer;
import org.springframework.context.SmartLifecycle;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.UncheckedIOException;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * The network listeners (agentspaces-pws.md PWS-N-02, PWS-N-03): a TCP forwarder from
 * {@code <address>:7672} to the TLS listener on loopback, which closes a connection from outside the
 * allowed ranges before it reads a byte, and an HTTP server on {@code <address>:7670} that answers the
 * public routes only, to allowed sources only. The TLS handshake runs end to end through the
 * forwarder, so the channel certificate still binds the PWS's PeerID.
 */
final class PwsNetwork implements SmartLifecycle {

    private static final System.Logger LOG = System.getLogger(PwsNetwork.class.getName());

    private final NetworkPlan plan;
    private final AccessRoutes routes;
    private final PwsLog log;
    private volatile ServerSocket forwarder;
    private volatile HttpServer http;
    private volatile ExecutorService executor;

    PwsNetwork(NetworkPlan plan, AccessRoutes routes, PwsLog log) {
        this.plan = plan;
        this.routes = routes;
        this.log = log;
    }

    @Override
    public void start() {
        if (!plan.network()) {
            return;
        }
        executor = Executors.newVirtualThreadPerTaskExecutor();
        InetAddress address = plan.bound();
        try {
            ServerSocket socket = new ServerSocket();
            socket.bind(new InetSocketAddress(address, plan.exposure().peerPort()));
            forwarder = socket;
            executor.submit(() -> accept(socket));
            HttpServer server = HttpServer.create(new InetSocketAddress(address, plan.exposure().httpPort()), 0);
            server.setExecutor(executor);
            server.createContext("/", exchange -> {
                try (exchange) {
                    if (!plan.allows(exchange.getRemoteAddress().getAddress())) {
                        return; // closed with no answer: outside the allowed ranges
                    }
                    if (!routes.handle(exchange, true)) {
                        exchange.sendResponseHeaders(404, -1);
                    }
                }
            });
            server.start();
            http = server;
        } catch (IOException e) {
            stop();
            throw new UncheckedIOException("cannot listen on the network at " + address.getHostAddress() + " (ports "
                    + plan.exposure().peerPort() + " and " + plan.exposure().httpPort() + ")", e);
        }
        LOG.log(System.Logger.Level.INFO, "network exposure on {0}: peer {1}, http {2}, allowed {3}",
                address.getHostAddress(), plan.exposure().peerPort(), plan.exposure().httpPort(), plan.allowed());
        log.write("exposure.network", null, null, "listening on the network at " + address.getHostAddress()
                + " for " + plan.allowed(), java.util.Map.of());
    }

    private void accept(ServerSocket socket) {
        while (!socket.isClosed()) {
            Socket client;
            try {
                client = socket.accept();
            } catch (IOException closed) {
                return;
            }
            if (!plan.allows(client.getInetAddress())) {
                close(client);
                continue;
            }
            executor.submit(() -> forward(client));
        }
    }

    private void forward(Socket client) {
        try (client; Socket peer = new Socket(InetAddress.getLoopbackAddress(), plan.internalPort())) {
            var up = executor.submit(() -> pipe(client.getInputStream(), peer.getOutputStream(), peer));
            pipe(peer.getInputStream(), client.getOutputStream(), client);
            up.cancel(true);
        } catch (IOException ignored) {
            // either side went away
        }
    }

    private static Void pipe(InputStream in, OutputStream out, Socket target) {
        byte[] buffer = new byte[16 * 1024];
        try {
            int n;
            while ((n = in.read(buffer)) >= 0) {
                out.write(buffer, 0, n);
                out.flush();
            }
            target.shutdownOutput();
        } catch (IOException ignored) {
            // the stream closed
        }
        return null;
    }

    private static void close(Socket socket) {
        try {
            socket.setSoLinger(true, 0); // reset, so the dialer sees a refusal at once
            socket.close();
        } catch (IOException ignored) {
            // already gone
        }
    }

    @Override
    public void stop() {
        ServerSocket socket = forwarder;
        forwarder = null;
        if (socket != null) {
            try {
                socket.close();
            } catch (IOException ignored) {
                // closing
            }
        }
        HttpServer server = http;
        http = null;
        if (server != null) {
            server.stop(0);
        }
        if (executor != null) {
            executor.shutdownNow();
        }
    }

    @Override
    public boolean isRunning() {
        return forwarder != null;
    }

    @Override
    public int getPhase() {
        return Integer.MAX_VALUE - 600;
    }
}
