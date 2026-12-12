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

import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.time.Duration;
import java.time.Instant;
import java.time.InstantSource;
import java.util.Base64;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Who may use the UI and the API (agentspaces-pws.md PWS-Q-SEC-02): a caller with the install token
 * as a bearer token, or a browser holding a session cookie. A browser gets the cookie from a one-time
 * sign-in link ({@code agentspaces-pws open} computes it from the token file, which only the owner
 * can read) or by pasting the token into the sign-in page.
 */
final class PwsAuth {

    static final String COOKIE = "pws_session";

    /** How long a sign-in link stays good. */
    static final Duration LINK_WINDOW = Duration.ofSeconds(60);

    /** How long a session lasts. */
    static final Duration SESSION = Duration.ofHours(12);

    private final byte[] token;
    private final InstantSource clock;
    private final SecureRandom random = new SecureRandom();
    private final Map<String, Instant> sessions = new ConcurrentHashMap<>();
    private final Map<String, Instant> usedLinks = new ConcurrentHashMap<>();

    PwsAuth(String token, InstantSource clock) {
        this.token = token.getBytes(StandardCharsets.UTF_8);
        this.clock = clock;
    }

    /** Whether the request carries the token or a live session. */
    boolean authorized(HttpExchange exchange) {
        String header = exchange.getRequestHeaders().getFirst("Authorization");
        if (header != null && header.startsWith("Bearer ")) {
            return tokenMatches(header.substring(7).strip());
        }
        String session = cookie(exchange, COOKIE);
        if (session == null) {
            return false;
        }
        Instant expires = sessions.get(session);
        if (expires == null || clock.instant().isAfter(expires)) {
            sessions.remove(session);
            return false;
        }
        return true;
    }

    boolean tokenMatches(String candidate) {
        return MessageDigest.isEqual(token, candidate.getBytes(StandardCharsets.UTF_8));
    }

    /** A new session, and the {@code Set-Cookie} value that carries it. */
    String newSessionCookie() {
        byte[] bytes = new byte[32];
        random.nextBytes(bytes);
        String id = Base64.getUrlEncoder().withoutPadding().encodeToString(bytes);
        sessions.put(id, clock.instant().plus(SESSION));
        return COOKIE + "=" + id + "; Path=/; HttpOnly; SameSite=Strict; Max-Age=" + SESSION.toSeconds();
    }

    /** Ends the request's session; the value clears the cookie. */
    String endSession(HttpExchange exchange) {
        String session = cookie(exchange, COOKIE);
        if (session != null) {
            sessions.remove(session);
        }
        return COOKIE + "=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0";
    }

    /**
     * Checks a sign-in link's time and code: good within {@link #LINK_WINDOW} of its time, once.
     *
     * @param time the link's epoch second
     * @param code the link's code
     */
    boolean redeemLink(String time, String code) {
        if (time == null || code == null) {
            return false;
        }
        long seconds;
        try {
            seconds = Long.parseLong(time);
        } catch (NumberFormatException e) {
            return false;
        }
        Instant at = Instant.ofEpochSecond(seconds);
        Instant now = clock.instant();
        if (at.isAfter(now.plusSeconds(5)) || at.isBefore(now.minus(LINK_WINDOW))) {
            return false;
        }
        if (!MessageDigest.isEqual(linkCode(token, seconds).getBytes(StandardCharsets.UTF_8),
                code.getBytes(StandardCharsets.UTF_8))) {
            return false;
        }
        usedLinks.entrySet().removeIf(e -> e.getValue().isBefore(now.minus(LINK_WINDOW)));
        return usedLinks.putIfAbsent(code, at) == null;
    }

    /** The path and query of a sign-in link made at {@code now} from the token. */
    static String link(String token, Instant now) {
        long seconds = now.getEpochSecond();
        return "/pws/login?t=" + seconds + "&c=" + linkCode(token.getBytes(StandardCharsets.UTF_8), seconds);
    }

    private static String linkCode(byte[] key, long seconds) {
        try {
            Mac mac = Mac.getInstance("HmacSHA256");
            mac.init(new SecretKeySpec(key, "HmacSHA256"));
            byte[] code = mac.doFinal(("pws-login:" + seconds).getBytes(StandardCharsets.UTF_8));
            return Base64.getUrlEncoder().withoutPadding().encodeToString(code);
        } catch (GeneralSecurityException e) {
            throw new IllegalStateException(e);
        }
    }

    static String cookie(HttpExchange exchange, String name) {
        for (String header : exchange.getRequestHeaders().getOrDefault("Cookie", java.util.List.of())) {
            for (String part : header.split(";")) {
                String trimmed = part.strip();
                if (trimmed.startsWith(name + "=")) {
                    return trimmed.substring(name.length() + 1);
                }
            }
        }
        return null;
    }
}
