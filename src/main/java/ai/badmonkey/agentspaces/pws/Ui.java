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

import com.sun.net.httpserver.HttpExchange;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Map;

/**
 * The web UI's files (agentspaces-pws.md {@code ui/}, PWS-Q-UX-01): static HTML, CSS, ES modules, and
 * the AgentSpaces marks, served from the jar's {@code pws-ui/} folder with no build step. The files
 * hold no data: every page draws from the API, which needs a session.
 */
final class Ui {

    static final String PREFIX = "/ui/";

    private static final Map<String, String> TYPES = Map.of(
            "html", "text/html; charset=utf-8",
            "css", "text/css; charset=utf-8",
            "js", "text/javascript; charset=utf-8",
            "svg", "image/svg+xml",
            "png", "image/png",
            "ico", "image/x-icon",
            "woff2", "font/woff2",
            "txt", "text/plain; charset=utf-8");

    private Ui() {
    }

    static void serve(HttpExchange exchange, String path) throws IOException {
        String name = path.equals("/") || path.equals("/index.html") ? "index.html" : path.substring(PREFIX.length());
        if (name.isEmpty() || name.contains("..") || name.contains("//") || name.startsWith("/")) {
            notFound(exchange);
            return;
        }
        try (InputStream in = Ui.class.getClassLoader().getResourceAsStream("pws-ui/" + name)) {
            if (in == null) {
                notFound(exchange);
                return;
            }
            byte[] body = in.readAllBytes();
            String extension = name.substring(name.lastIndexOf('.') + 1);
            var headers = exchange.getResponseHeaders();
            headers.set("Content-Type", TYPES.getOrDefault(extension, "application/octet-stream"));
            headers.set("Content-Security-Policy", "default-src 'self'; img-src 'self' data:; style-src 'self';"
                    + " script-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none';"
                    + " form-action 'self'");
            headers.set("X-Content-Type-Options", "nosniff");
            headers.set("Referrer-Policy", "no-referrer");
            headers.set("Cache-Control", "no-cache");
            if (exchange.getRequestMethod().equals("HEAD")) {
                exchange.sendResponseHeaders(200, -1);
                return;
            }
            exchange.sendResponseHeaders(200, body.length);
            try (OutputStream out = exchange.getResponseBody()) {
                out.write(body);
            }
        }
    }

    private static void notFound(HttpExchange exchange) throws IOException {
        exchange.sendResponseHeaders(404, -1);
    }
}
