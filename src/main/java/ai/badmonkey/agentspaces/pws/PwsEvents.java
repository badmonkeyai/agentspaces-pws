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
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.Set;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;

/**
 * Server-Sent Events for the open pages (agentspaces-pws.md PWS-V-07): every line the log writes
 * becomes one {@code change} event naming its kind, so a page redraws when something changed. Each
 * stream holds a bounded queue; a page too slow to drain it misses events and redraws on the next.
 */
final class PwsEvents {

    /** A comment line at least this often keeps proxies and the browser from closing an idle stream. */
    static final Duration KEEPALIVE = Duration.ofSeconds(25);
    static final int MAX_STREAMS = 32;
    private static final int QUEUE = 64;
    private static final String CLOSE = "\u0000close";

    private final Set<BlockingQueue<String>> streams = ConcurrentHashMap.newKeySet();

    /** Tells every open stream that a line of {@code kind} was written. */
    void publish(String kind) {
        for (BlockingQueue<String> stream : streams) {
            stream.offer(kind);
        }
    }

    int open() {
        return streams.size();
    }

    /** Ends every stream, for a stopping PWS. */
    void closeAll() {
        for (BlockingQueue<String> stream : streams) {
            stream.clear();
            stream.offer(CLOSE);
        }
    }

    /** Holds one stream open until the client goes away or the PWS stops. */
    void stream(HttpExchange exchange) throws IOException {
        if (streams.size() >= MAX_STREAMS) {
            exchange.sendResponseHeaders(503, -1);
            return;
        }
        BlockingQueue<String> queue = new LinkedBlockingQueue<>(QUEUE);
        streams.add(queue);
        try {
            var headers = exchange.getResponseHeaders();
            headers.set("Content-Type", "text/event-stream; charset=utf-8");
            headers.set("Cache-Control", "no-store");
            exchange.sendResponseHeaders(200, 0);
            OutputStream out = exchange.getResponseBody();
            write(out, "retry: 5000\n: connected\n\n");
            while (true) {
                String kind = queue.poll(KEEPALIVE.toMillis(), TimeUnit.MILLISECONDS);
                if (CLOSE.equals(kind)) {
                    return;
                }
                write(out, kind == null ? ": keepalive\n\n" : "event: change\ndata: " + kind + "\n\n");
            }
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        } catch (IOException gone) {
            // the page closed
        } finally {
            streams.remove(queue);
        }
    }

    private static void write(OutputStream out, String text) throws IOException {
        out.write(text.getBytes(StandardCharsets.UTF_8));
        out.flush();
    }
}
