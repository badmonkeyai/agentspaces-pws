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
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;
import com.sun.net.httpserver.HttpExchange;

import java.io.IOException;
import java.io.OutputStream;

/**
 * The routes anyone who reaches the PWS may call, on loopback and on the network (agentspaces-pws.md
 * PWS-N-03, PWS-N-04, PWS-N-06): the beacon document (on the network, with the TLS seeds only), an
 * invite key's document at {@code /j/<code>}, and join requests.
 */
final class AccessRoutes {

    static final String REQUESTS = "/pws/join/requests";
    private static final ObjectMapper JSON = new ObjectMapper();

    private final PwsAccess access;

    AccessRoutes(PwsAccess access) {
        this.access = access;
    }

    /**
     * Answers a public route.
     *
     * @param network whether the request came over the network listener
     * @return false when the path is not a public route
     */
    boolean handle(HttpExchange exchange, boolean network) throws IOException {
        String path = exchange.getRequestURI().getPath();
        String method = exchange.getRequestMethod();
        try {
            if (network && path.equals(BeaconDocument.WELL_KNOWN) && method.equals("GET")) {
                document(exchange, access.networkDocument());
                return true;
            }
            if (path.startsWith("/j/") && method.equals("GET")) {
                var document = access.inviteDocument(path.substring(3), network);
                if (document.isEmpty()) {
                    send(exchange, 404, JSON.createObjectNode().put("error", "no live invite with that code"));
                } else {
                    document(exchange, document.get());
                }
                return true;
            }
            if (path.equals(REQUESTS) && method.equals("POST")) {
                JsonNode body = body(exchange);
                JoinRequests.Request request = access.request(body.path("group").asText(""), body.path("peer").asText(""),
                        body.path("publicKey").asText(""), body.path("name").asText(""), body.path("note").asText(""),
                        exchange.getRemoteAddress().getAddress().getHostAddress());
                send(exchange, 202, view(request));
                return true;
            }
            if (path.startsWith(REQUESTS + "/") && method.equals("GET")) {
                var request = access.requestById(path.substring(REQUESTS.length() + 1));
                if (request.isEmpty()) {
                    send(exchange, 404, JSON.createObjectNode().put("error", "no such request"));
                } else {
                    send(exchange, 200, view(request.get()));
                }
                return true;
            }
        } catch (IllegalArgumentException e) {
            send(exchange, 400, JSON.createObjectNode().put("error", e.getMessage()));
            return true;
        } catch (IllegalStateException e) {
            send(exchange, 429, JSON.createObjectNode().put("error", e.getMessage()));
            return true;
        }
        return false;
    }

    /** What a requester sees: its status, the code, and once approved, the credential and how to join. */
    private ObjectNode view(JoinRequests.Request request) {
        ObjectNode out = JSON.createObjectNode().put("id", request.id()).put("group", request.groupId())
                .put("status", request.status()).put("code", request.code());
        if (request.status().equals("approved")) {
            out.put("credential", request.credential());
        }
        if (request.status().equals("denied") && !request.reason().isEmpty()) {
            out.put("reason", request.reason());
        }
        return out;
    }

    private static JsonNode body(HttpExchange exchange) throws IOException {
        String type = exchange.getRequestHeaders().getFirst("Content-Type");
        if (type == null || !type.toLowerCase(java.util.Locale.ROOT).startsWith("application/json")) {
            throw new IllegalArgumentException("send the request as Content-Type: application/json");
        }
        byte[] bytes = exchange.getRequestBody().readNBytes(8 * 1024 + 1);
        if (bytes.length > 8 * 1024) {
            throw new IllegalArgumentException("a join request is at most 8 KiB");
        }
        try {
            JsonNode node = JSON.readTree(bytes);
            if (node == null || !node.isObject()) {
                throw new IllegalArgumentException("a join request is a JSON object");
            }
            return node;
        } catch (com.fasterxml.jackson.core.JsonProcessingException e) {
            throw new IllegalArgumentException("a join request is JSON");
        }
    }

    private static void document(HttpExchange exchange, BeaconDocument document) throws IOException {
        byte[] body = document.toBytes();
        exchange.getResponseHeaders().set("Content-Type", "application/json");
        exchange.getResponseHeaders().set("Cache-Control", "no-store");
        exchange.getResponseHeaders().set("Access-Control-Allow-Origin", "*");
        exchange.sendResponseHeaders(200, body.length);
        try (OutputStream out = exchange.getResponseBody()) {
            out.write(body);
        }
    }

    private static void send(HttpExchange exchange, int status, ObjectNode body) throws IOException {
        byte[] bytes = JSON.writeValueAsBytes(body);
        exchange.getResponseHeaders().set("Content-Type", "application/json");
        exchange.getResponseHeaders().set("Cache-Control", "no-store");
        exchange.sendResponseHeaders(status, bytes.length);
        try (OutputStream out = exchange.getResponseBody()) {
            out.write(bytes);
        }
    }
}
