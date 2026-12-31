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

import ai.badmonkey.agentspaces.beacon.BeaconDocumentSource;
import ai.badmonkey.agentspaces.bootstrap.BeaconDocument;
import ai.badmonkey.agentspaces.identity.PeerIdentity;
import ai.badmonkey.agentspaces.peering.node.GroupRuntime;
import ai.badmonkey.agentspaces.peering.node.PeerNode;
import ai.badmonkey.agentspaces.agent.AgentSpaces;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;
import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpServer;
import org.springframework.context.SmartLifecycle;

import java.io.IOException;
import java.io.OutputStream;
import java.io.UncheckedIOException;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.time.Duration;
import java.time.Instant;
import java.util.Base64;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Function;
import java.util.stream.Collectors;

/**
 * The PWS's HTTP server on loopback (agentspaces-pws.md {@code PwsHttp}, PWS-P-04, PWS-Q-SEC-01,
 * PWS-Q-SEC-02): the beacon document for anyone, and the API for holders of the install token. It
 * answers only a loopback {@code Host} (no DNS rebinding). When it is up it writes {@code pws.json},
 * and it removes the file when it stops.
 */
final class PwsHttp implements SmartLifecycle {

    static final String API = "/pws/api/v1/";
    static final String STATUS = API + "status";
    static final String SESSION = API + "session";

    private static final System.Logger LOG = System.getLogger(PwsHttp.class.getName());
    private static final ObjectMapper JSON = new ObjectMapper();

    private final PwsProperties properties;
    private final BeaconDocumentSource beacon;
    private final PeerNode node;
    private final PeerIdentity identity;
    private final FoundingStore foundings;
    private final AddressFile address;
    private final PwsAuth auth;
    private final PwsApi api;
    private final PwsEvents events;
    private final PwsActions actions;
    private final PwsControl control;
    private final PwsAccess access;
    private final AccessRoutes routes;
    private final Instant started = Instant.now();

    private volatile HttpServer server;
    private volatile ExecutorService executor;

    PwsHttp(PwsProperties properties, BeaconDocumentSource beacon, PeerNode node, PeerIdentity identity,
            FoundingStore foundings, AddressFile address, PwsAuth auth, PwsApi api, PwsEvents events,
            PwsActions actions, PwsControl control, PwsAccess access, AccessRoutes routes) {
        this.properties = properties;
        this.beacon = beacon;
        this.node = node;
        this.identity = identity;
        this.foundings = foundings;
        this.address = address;
        this.auth = auth;
        this.api = api;
        this.events = events;
        this.actions = actions;
        this.control = control;
        this.access = access;
        this.routes = routes;
    }

    @Override
    public void start() {
        try {
            HttpServer http = HttpServer.create(
                    new InetSocketAddress(InetAddress.getLoopbackAddress(), properties.getHttp().getPort()), 0);
            executor = Executors.newVirtualThreadPerTaskExecutor();
            http.setExecutor(executor);
            http.createContext("/", this::route);
            http.start();
            server = http;
        } catch (IOException e) {
            throw new UncheckedIOException("cannot listen on 127.0.0.1:" + properties.getHttp().getPort()
                    + " (pws.http.port)", e);
        }
        access.writeLocalInvites(port());
        access.reapplyRevocations();
        var founded = foundings.read(FoundingStore.HOME);
        String home = founded.map(FoundingStore.Founded::id).orElse("");
        address.write(url(), identity.peerId().value(), home, started, properties.resolvedDirectory().root());
        LOG.log(System.Logger.Level.INFO, "PWS on {0}, home {1}, address in {2}", url(), home, address.file());
        System.out.print(banner(home, founded.map(FoundingStore.Founded::admission).orElse(Admission.OPEN)).render());
        System.out.flush();
    }

    /** What this start prints for the developer to copy into other tools. */
    StartupBanner banner(String home, Admission admission) {
        NetworkPlan plan = access.plan();
        String networkBeacon = plan.network()
                ? "http://" + plan.bound().getHostAddress() + ":" + plan.exposure().httpPort() + BeaconDocument.WELL_KNOWN
                : null;
        return new StartupBanner(Version.current(), url(), properties.getPeer().getPort(), identity.peerId().value(),
                home, admission, properties.getConsole().isEnabled() ? properties.getConsole().getPort() : 0,
                networkBeacon, address.file(), properties.resolvedDirectory().root());
    }

    @Override
    public void stop() {
        address.removeIfOurs();
        events.closeAll();
        HttpServer http = server;
        server = null;
        if (http != null) {
            http.stop(0);
        }
        if (executor != null) {
            executor.shutdownNow();
        }
    }

    @Override
    public boolean isRunning() {
        return server != null;
    }

    @Override
    public int getPhase() {
        return Integer.MAX_VALUE - 512;
    }

    /** The bound port, which differs from the configured one when that is 0. */
    int port() {
        HttpServer http = server;
        return http == null ? -1 : http.getAddress().getPort();
    }

    String url() {
        return "http://127.0.0.1:" + port();
    }

    private void route(HttpExchange exchange) throws IOException {
        try (exchange) {
            if (!loopbackHost(exchange.getRequestHeaders().getFirst("Host"))) {
                send(exchange, 403, error("the PWS answers only a loopback Host"));
                return;
            }
            String method = exchange.getRequestMethod();
            String path = exchange.getRequestURI().getPath();
            boolean read = method.equals("GET") || method.equals("HEAD");
            if (!read && !sameOrigin(exchange)) {
                send(exchange, 403, error("a request that changes state must come from the PWS's own page"));
                return;
            }
            if (path.equals(BeaconDocument.WELL_KNOWN)) {
                if (!read) {
                    send(exchange, 405, error("GET or HEAD"));
                    return;
                }
                beacon(exchange);
                return;
            }
            if (path.equals("/") || path.equals("/index.html") || path.startsWith(Ui.PREFIX)) {
                if (!read) {
                    send(exchange, 405, error("GET"));
                    return;
                }
                Ui.serve(exchange, path);
                return;
            }
            if (routes.handle(exchange, false)) {
                return;
            }
            if (path.equals("/pws/login")) {
                login(exchange);
                return;
            }
            if (path.equals(SESSION)) {
                session(exchange);
                return;
            }
            if (path.startsWith(API)) {
                if (!auth.authorized(exchange)) {
                    send(exchange, 401, error("the PWS API needs the install token or a signed-in session"));
                    return;
                }
                try {
                    if (read) {
                        api(exchange, path.substring(API.length()), query(exchange));
                    } else {
                        change(exchange, path.substring(API.length()), method);
                    }
                } catch (IllegalArgumentException e) {
                    send(exchange, 400, error(e.getMessage()));
                } catch (IllegalStateException e) {
                    send(exchange, 409, error(e.getMessage()));
                }
                return;
            }
            send(exchange, 404, error("no such route: " + path));
        } catch (RuntimeException e) {
            LOG.log(System.Logger.Level.WARNING, "request failed", e);
            try {
                send(exchange, 500, error("the PWS failed to answer: " + e.getClass().getSimpleName()));
            } catch (IOException ignored) {
                // the client went away
            }
        }
    }

    private void api(HttpExchange exchange, String route, Map<String, String> query) throws IOException {
        String[] parts = route.isEmpty() ? new String[0] : route.split("/");
        if (parts.length == 1 && parts[0].equals("status")) {
            send(exchange, 200, status());
            return;
        }
        if (parts.length == 1 && parts[0].equals("events")) {
            events.stream(exchange);
            return;
        }
        if (parts.length == 1 && parts[0].equals("access")) {
            send(exchange, 200, accessView());
            return;
        }
        if (parts.length == 1 && parts[0].equals("join-requests")) {
            com.fasterxml.jackson.databind.node.ArrayNode list = JSON.createArrayNode();
            access.requests().forEach(r -> list.add(request(r)));
            send(exchange, 200, list);
            return;
        }
        if (parts.length == 1 && parts[0].equals("groups")) {
            send(exchange, 200, api.groups());
            return;
        }
        if (parts.length == 1 && parts[0].equals("log")) {
            send(exchange, 200, api.log(query.get("day"), query.get("kind"), query.get("group"), query.get("actor"),
                    query.get("q")));
            return;
        }
        if (parts.length >= 3 && parts[0].equals("groups")) {
            var group = api.group(parts[1]);
            if (group.isEmpty()) {
                send(exchange, 404, error("the PWS holds no group " + parts[1]));
                return;
            }
            var context = group.get();
            switch (parts[2]) {
                case "founding" -> {
                    var founding = api.founding(context);
                    if (founding.isPresent()) {
                        send(exchange, 200, founding.get());
                    } else {
                        send(exchange, 404, error("the PWS holds no signed founding for this group"));
                    }
                    return;
                }
                case "spaces" -> {
                    if (parts.length == 3) {
                        send(exchange, 200, api.spaces(context));
                        return;
                    }
                    if (parts.length == 5 && parts[4].equals("entries")) {
                        if (!context.spaceNames().contains(parts[3])) {
                            send(exchange, 404, error("the group has no space " + parts[3]));
                            return;
                        }
                        int page = 0;
                        try {
                            page = Math.max(0, Integer.parseInt(query.getOrDefault("page", "0")));
                        } catch (NumberFormatException ignored) {
                            // page 0
                        }
                        send(exchange, 200, api.entries(context, parts[3], page));
                        return;
                    }
                }
                case "members" -> {
                    send(exchange, 200, api.members(context));
                    return;
                }
                case "repos" -> {
                    String id = parts.length >= 4 ? parts[3] : null;
                    String view = parts.length >= 5 ? parts[4] : null;
                    int limit = Integer.parseInt(query.getOrDefault("limit", "100"));
                    send(exchange, 200, api.repos(context, id, view, query.get("path"), query.get("version"), limit));
                    return;
                }
                case "cards" -> {
                    send(exchange, 200, api.cards(context));
                    return;
                }
                case "files" -> {
                    if (parts.length == 4 && parts[3].equals("content")) {
                        download(exchange, context, query.getOrDefault("key", ""));
                        return;
                    }
                    send(exchange, 200, api.files(context));
                    return;
                }
                case "invites" -> {
                    com.fasterxml.jackson.databind.node.ArrayNode list = JSON.createArrayNode();
                    for (Invites.Invite invite : access.invitesOf(parts[1])) {
                        list.add(invite(access.minted(invite, port())));
                    }
                    send(exchange, 200, list);
                    return;
                }
                case "activity" -> {
                    send(exchange, 200, ActivityView.of(context));
                    return;
                }
                case "command" -> {
                    send(exchange, 200, CommandView.of(context, CommandView.Thresholds.of(properties.getCommand())));
                    return;
                }
                case "inbox" -> {
                    send(exchange, 200, InboxView.of(context));
                    return;
                }
                case "sessions" -> {
                    send(exchange, 200, SessionsView.of(context,
                            properties.getAddressFile().resolveSibling("resident.json")));
                    return;
                }
                default -> {
                    // falls through to 404
                }
            }
        }
        send(exchange, 404, error("no such API route: " + route));
    }

    /** The routes that change something (agentspaces-pws.md phase 2). */
    private void change(HttpExchange exchange, String route, String method) throws IOException {
        String[] parts = route.split("/");
        if (method.equals("POST") && route.equals("groups")) {
            JsonNode body = jsonBody(exchange);
            PwsActions.Changed changed = actions.found(body.path("name").asText(""), body.path("admission").asText("open"));
            send(exchange, 202, changed(changed));
            return;
        }
        if (method.equals("POST") && route.equals("groups/join")) {
            JsonNode body = jsonBody(exchange);
            PwsActions.Changed changed;
            if (body.hasNonNull("invite")) {
                changed = actions.joinByInvite(body.path("invite").asText(""), body.path("name").asText(""));
            } else if (body.hasNonNull("founding")) {
                java.util.List<String> seeds = new java.util.ArrayList<>();
                body.path("seeds").forEach(s -> seeds.add(s.asText().strip()));
                changed = actions.joinByFounding(body.path("founding").asText(), seeds, body.path("name").asText(""));
            } else {
                changed = actions.joinByBeacon(body.path("beacon").asText(""), body.path("group").asText(""),
                        body.path("name").asText(""));
            }
            send(exchange, 202, changed(changed));
            return;
        }
        if (method.equals("POST") && route.equals("exposure")) {
            JsonNode body = jsonBody(exchange);
            java.util.List<String> allow = new java.util.ArrayList<>();
            body.path("allow").forEach(a -> allow.add(a.asText().strip()));
            Exposure next = new Exposure(body.path("mode").asText("loopback"), body.path("address").asText(""), allow,
                    properties.getExposure().getPeerPort(), properties.getExposure().getHttpPort());
            Runnable undo = access.setExposure(next);
            control.restart("exposure " + next.mode(), undo);
            send(exchange, 202, JSON.createObjectNode().put("restarting", true).put("mode", next.mode()));
            return;
        }
        if (method.equals("POST") && parts.length == 3 && parts[0].equals("groups") && parts[2].equals("invites")) {
            JsonNode body = jsonBody(exchange);
            java.time.Duration expiry = java.time.Duration.ofDays(body.path("days").asLong(7));
            PwsAccess.Minted minted = access.mint(parts[1], body.path("label").asText(""), expiry, port());
            send(exchange, 201, invite(minted));
            return;
        }
        if (method.equals("DELETE") && parts.length == 2 && parts[0].equals("invites")) {
            Invites.Invite revoked = access.revokeInvite(parts[1]);
            send(exchange, 200, JSON.createObjectNode().put("code", revoked.code()).put("revoked", true));
            return;
        }
        if (method.equals("POST") && parts.length == 3 && parts[0].equals("join-requests")) {
            JoinRequests.Request request = switch (parts[2]) {
                case "approve" -> access.approve(parts[1]);
                case "deny" -> access.deny(parts[1], jsonBody(exchange).path("reason").asText(""));
                case "revoke" -> access.revokeApproval(parts[1]);
                default -> throw new IllegalArgumentException("approve, deny, or revoke");
            };
            send(exchange, 200, request(request));
            return;
        }
        if (method.equals("DELETE") && parts.length == 2 && parts[0].equals("groups")) {
            send(exchange, 202, changed(actions.leave(parts[1])));
            return;
        }
        if (method.equals("POST") && parts.length == 3 && parts[0].equals("groups") && parts[2].equals("inbox")) {
            var group = api.group(parts[1]).orElseThrow(() -> new IllegalArgumentException("no group " + parts[1]));
            send(exchange, 201, InboxView.issue(group, jsonBody(exchange), api.peerId()));
            return;
        }
        if (method.equals("POST") && parts.length == 5 && parts[0].equals("groups") && parts[2].equals("inbox")) {
            var group = api.group(parts[1]).orElseThrow(() -> new IllegalArgumentException("no group " + parts[1]));
            send(exchange, 202, InboxView.order(group, parts[3], parts[4], jsonBody(exchange)));
            return;
        }
        if (method.equals("POST") && parts.length == 4 && parts[0].equals("groups") && parts[2].equals("command")
                && parts[3].equals("order")) {
            var group = api.group(parts[1]).orElseThrow(() -> new IllegalArgumentException("no group " + parts[1]));
            send(exchange, 202, CommandView.order(group, jsonBody(exchange)));
            return;
        }
        if (method.equals("POST") && parts.length == 3 && parts[0].equals("groups") && parts[2].equals("files")) {
            if (!"1".equals(exchange.getRequestHeaders().getFirst("X-PWS-Upload"))) {
                send(exchange, 400, error("an upload carries the header X-PWS-Upload: 1"));
                return;
            }
            var group = api.group(parts[1]).orElseThrow(() -> new IllegalArgumentException("no group " + parts[1]));
            String name = java.net.URLDecoder.decode(String.valueOf(exchange.getRequestHeaders().getFirst("X-File-Name")),
                    StandardCharsets.UTF_8);
            FileShare.Shared shared = actions.share(group, name, exchange.getRequestHeaders().getFirst("Content-Type"),
                    exchange.getRequestBody());
            send(exchange, 201, JSON.createObjectNode().put("key", shared.key()).put("name", shared.name())
                    .put("root", shared.root()).put("bytes", shared.size()).put("mediaType", shared.mediaType()));
            return;
        }
        send(exchange, 405, error("no such change: " + method + " " + route));
    }

    private ObjectNode invite(PwsAccess.Minted minted) {
        Invites.Invite i = minted.invite();
        return JSON.createObjectNode().put("code", i.code()).put("group", i.group()).put("label", i.label())
                .put("created", i.created().toString()).put("notAfter", i.notAfter().toString())
                .put("revoked", i.revoked()).put("local", i.local())
                .put("live", i.live(java.time.Instant.now())).put("key", minted.key()).put("url", minted.url());
    }

    private ObjectNode request(JoinRequests.Request r) {
        return JSON.createObjectNode().put("id", r.id()).put("group", r.group()).put("groupId", r.groupId())
                .put("peer", r.peer()).put("code", r.code()).put("name", r.name()).put("note", r.note())
                .put("source", r.source()).put("created", r.created().toString()).put("status", r.status())
                .put("reason", r.reason());
    }

    private ObjectNode accessView() {
        NetworkPlan plan = access.plan();
        ObjectNode out = JSON.createObjectNode();
        ObjectNode exposure = out.putObject("exposure");
        exposure.put("mode", plan.exposure().mode()).put("address", plan.exposure().address())
                .put("peerPort", plan.exposure().peerPort()).put("httpPort", plan.exposure().httpPort());
        com.fasterxml.jackson.databind.node.ArrayNode allow = exposure.putArray("allow");
        plan.exposure().allow().forEach(allow::add);
        if (plan.network()) {
            exposure.put("bound", plan.bound().getHostAddress());
            com.fasterxml.jackson.databind.node.ArrayNode allowed = exposure.putArray("allowed");
            plan.allowed().forEach(c -> allowed.add(c.toString()));
            exposure.put("beacon", "http://" + plan.bound().getHostAddress() + ":" + plan.exposure().httpPort()
                    + BeaconDocument.WELL_KNOWN);
        }
        return out;
    }

    private ObjectNode changed(PwsActions.Changed changed) {
        return JSON.createObjectNode().put("restarting", true).put("name", changed.name()).put("id", changed.id());
    }

    private static JsonNode jsonBody(HttpExchange exchange) throws IOException {
        String type = exchange.getRequestHeaders().getFirst("Content-Type");
        if (type == null || !type.toLowerCase(java.util.Locale.ROOT).startsWith("application/json")) {
            throw new IllegalArgumentException("send the change as Content-Type: application/json");
        }
        byte[] bytes = exchange.getRequestBody().readNBytes(64 * 1024 + 1);
        if (bytes.length > 64 * 1024) {
            throw new IllegalArgumentException("the request is over 64 KiB");
        }
        try {
            JsonNode node = JSON.readTree(bytes);
            if (node == null || !node.isObject()) {
                throw new IllegalArgumentException("the request is not a JSON object");
            }
            return node;
        } catch (com.fasterxml.jackson.core.JsonProcessingException e) {
            throw new IllegalArgumentException("the request is not JSON");
        }
    }

    private void download(HttpExchange exchange, AgentSpaces.GroupContext group, String key) throws IOException {
        byte[] bytes = actions.fetch(group, key);
        String name = key.substring(key.lastIndexOf('/') + 1);
        var headers = exchange.getResponseHeaders();
        headers.set("Content-Type", "application/octet-stream");
        headers.set("Content-Disposition", "attachment; filename=\"" + name.replaceAll("[^A-Za-z0-9._-]", "_")
                + "\"; filename*=UTF-8''" + java.net.URLEncoder.encode(name, StandardCharsets.UTF_8).replace("+", "%20"));
        headers.set("X-Content-Type-Options", "nosniff");
        headers.set("Cache-Control", "no-store");
        exchange.sendResponseHeaders(200, bytes.length);
        try (OutputStream out = exchange.getResponseBody()) {
            out.write(bytes);
        }
    }

    private void login(HttpExchange exchange) throws IOException {
        Map<String, String> query = query(exchange);
        if (auth.redeemLink(query.get("t"), query.get("c"))) {
            exchange.getResponseHeaders().add("Set-Cookie", auth.newSessionCookie());
            String next = query.getOrDefault("n", "");
            exchange.getResponseHeaders().set("Location", next.matches("/[a-z]{1,16}") ? "/#" + next : "/");
            exchange.sendResponseHeaders(303, -1);
            return;
        }
        exchange.getResponseHeaders().set("Location", "/#/signin?link=expired");
        exchange.sendResponseHeaders(303, -1);
    }

    private void session(HttpExchange exchange) throws IOException {
        switch (exchange.getRequestMethod()) {
            case "POST" -> {
                byte[] body = exchange.getRequestBody().readNBytes(4096);
                String token;
                try {
                    token = JSON.readTree(body).path("token").asText("");
                } catch (IOException e) {
                    token = "";
                }
                if (!auth.tokenMatches(token.strip())) {
                    send(exchange, 401, error("that is not this PWS's install token"));
                    return;
                }
                exchange.getResponseHeaders().add("Set-Cookie", auth.newSessionCookie());
                send(exchange, 200, JSON.createObjectNode().put("signedIn", true));
            }
            case "DELETE" -> {
                exchange.getResponseHeaders().add("Set-Cookie", auth.endSession(exchange));
                send(exchange, 200, JSON.createObjectNode().put("signedIn", false));
            }
            case "GET", "HEAD" -> send(exchange, 200, JSON.createObjectNode().put("signedIn", auth.authorized(exchange)));
            default -> send(exchange, 405, error("GET, POST, or DELETE"));
        }
    }

    /** A browser's state-changing request must name the PWS's own origin; a request without one is not a browser's. */
    private boolean sameOrigin(HttpExchange exchange) {
        String origin = exchange.getRequestHeaders().getFirst("Origin");
        if (origin == null) {
            return true;
        }
        int port = port();
        return origin.equals("http://127.0.0.1:" + port) || origin.equals("http://localhost:" + port)
                || origin.equals("http://[::1]:" + port);
    }

    private static Map<String, String> query(HttpExchange exchange) {
        Map<String, String> out = new java.util.HashMap<>();
        String raw = exchange.getRequestURI().getRawQuery();
        if (raw == null) {
            return out;
        }
        for (String pair : raw.split("&")) {
            int eq = pair.indexOf('=');
            String key = java.net.URLDecoder.decode(eq < 0 ? pair : pair.substring(0, eq), StandardCharsets.UTF_8);
            String value = eq < 0 ? "" : java.net.URLDecoder.decode(pair.substring(eq + 1), StandardCharsets.UTF_8);
            out.put(key, value);
        }
        return out;
    }

    private void beacon(HttpExchange exchange) throws IOException {
        byte[] body = beacon.get().toBytes();
        String etag = "\"" + Base64.getUrlEncoder().withoutPadding().encodeToString(sha256(body)) + "\"";
        exchange.getResponseHeaders().set("ETag", etag);
        exchange.getResponseHeaders().set("Cache-Control",
                "max-age=" + Math.max(0, properties.getBeacon().getTtl().toSeconds()));
        exchange.getResponseHeaders().set("Access-Control-Allow-Origin", "*");
        if (etag.equals(exchange.getRequestHeaders().getFirst("If-None-Match"))) {
            exchange.sendResponseHeaders(304, -1);
            return;
        }
        exchange.getResponseHeaders().set("Content-Type", "application/json");
        if (exchange.getRequestMethod().equals("HEAD")) {
            exchange.sendResponseHeaders(200, -1);
            return;
        }
        exchange.sendResponseHeaders(200, body.length);
        try (OutputStream out = exchange.getResponseBody()) {
            out.write(body);
        }
    }

    private ObjectNode status() {
        ObjectNode status = JSON.createObjectNode();
        status.put("pws", Version.current());
        status.put("url", url());
        status.put("peer", identity.peerId().value());
        status.put("peerEndpoint", "tcp://127.0.0.1:" + properties.getPeer().getPort());
        status.put("restarting", control.restarting());
        PwsControl.Outcome last = control.last();
        if (last != null) {
            status.putObject("lastRestart").put("reason", last.reason()).put("at", last.at().toString())
                    .put("ok", last.ok()).put("error", last.error());
        }
        if (properties.getConsole().isEnabled()) {
            status.put("console", "http://127.0.0.1:" + properties.getConsole().getPort());
        }
        status.put("started", started.toString());
        status.put("uptime", Duration.between(started, Instant.now()).toSeconds());
        Map<String, FoundingStore.Founded> founded = foundings.all().stream()
                .collect(Collectors.toMap(FoundingStore.Founded::id, Function.identity()));
        ArrayNode groups = status.putArray("groups");
        for (GroupRuntime runtime : node.groups()) {
            String id = "aspace://" + runtime.id().value();
            ObjectNode group = groups.addObject();
            FoundingStore.Founded mine = founded.get(id);
            group.put("name", mine != null ? mine.name()
                    : runtime.founding().map(f -> f.advertisement().name()).orElse(""));
            group.put("id", id);
            group.put("founded", mine != null);
            runtime.founding().ifPresent(f -> group.put("admission",
                    Admission.of(f.advertisement().membershipPolicy()).word()));
            group.put("members", runtime.membership().allMembers().size());
        }
        return status;
    }

    private static void send(HttpExchange exchange, int status, com.fasterxml.jackson.databind.JsonNode body)
            throws IOException {
        byte[] bytes = JSON.writeValueAsBytes(body);
        exchange.getResponseHeaders().set("Content-Type", "application/json");
        exchange.getResponseHeaders().set("Cache-Control", "no-store");
        if (exchange.getRequestMethod().equals("HEAD")) {
            exchange.sendResponseHeaders(status, -1);
            return;
        }
        exchange.sendResponseHeaders(status, bytes.length);
        try (OutputStream out = exchange.getResponseBody()) {
            out.write(bytes);
        }
    }

    private static ObjectNode error(String message) {
        return JSON.createObjectNode().put("error", message);
    }

    private static byte[] sha256(byte[] bytes) {
        try {
            return MessageDigest.getInstance("SHA-256").digest(bytes);
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException(e);
        }
    }

    /** Whether a {@code Host} header names this machine; a missing header comes over loopback anyway. */
    static boolean loopbackHost(String host) {
        if (host == null) {
            return true;
        }
        String name = host.strip();
        if (name.startsWith("[")) {
            int close = name.indexOf(']');
            name = close < 0 ? name : name.substring(1, close);
        } else if (name.indexOf(':') >= 0 && name.indexOf(':') == name.lastIndexOf(':')) {
            name = name.substring(0, name.indexOf(':'));
        }
        // A literal 127.x.x.x only: "127.0.0.1.attacker.example" is a DNS name a rebinding page controls.
        return name.equalsIgnoreCase("localhost") || name.equals("::1")
                || name.matches("127\\.[0-9]{1,3}\\.[0-9]{1,3}\\.[0-9]{1,3}");
    }
}
