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

import ai.badmonkey.agentspaces.common.crypto.Ed25519;

import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;
import java.io.ByteArrayOutputStream;
import java.security.GeneralSecurityException;
import java.net.URI;
import java.security.KeyPair;
import java.security.SecureRandom;
import java.util.Arrays;
import java.util.Base64;

/**
 * The {@code aspace-inv1} invite key (agentspaces-pws.md PWS-N-04), as the Rust, TypeScript, and
 * Python clients read it ({@code agentspaces-wire/src/social.rs}): a 128-bit group secret from which
 * HKDF-SHA-256 under the salt {@code aspace-inv1} derives the invite signing key ({@code invite-sign}),
 * the content key ({@code content-key}), and the 80-bit lookup code ({@code lookup}), rendered
 * {@code aspace-inv1-<code>-<secret>[-<delegation>][@host[:port]]} in Crockford base32. The golden
 * vector {@code social-golden.json} pins every byte.
 *
 * <p>The PWS gives each key its own secret, so a key is revoked by revoking its delegation alone, and
 * it seals nothing with the derived content key: its groups are admission-controlled, not sealed.
 */
final class InviteKeys {

    static final String SALT = "aspace-inv1";
    static final String PREFIX = "aspace-inv1-";
    static final int SECRET_LENGTH = 16;
    private static final String ALPHABET = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    private static final SecureRandom RANDOM = new SecureRandom();

    private InviteKeys() {
    }

    /**
     * What a secret derives.
     *
     * @param secret        the 16 secret bytes
     * @param inviteSeed    the invite signing key's Ed25519 seed
     * @param invitePublic  its raw public key
     * @param contentKey    the content key, epoch 0 (unused by the PWS)
     * @param code          the lookup code, 16 Crockford characters
     */
    record Secret(byte[] secret, byte[] inviteSeed, byte[] invitePublic, byte[] contentKey, String code) {

        KeyPair inviteKey() {
            return Ed25519.fromSeed(inviteSeed);
        }
    }

    static Secret random() {
        byte[] secret = new byte[SECRET_LENGTH];
        RANDOM.nextBytes(secret);
        return derive(secret);
    }

    static Secret derive(byte[] secret) {
        if (secret.length != SECRET_LENGTH) {
            throw new IllegalArgumentException("a group secret is 16 bytes");
        }
        byte[] seed = hkdf(secret, "invite-sign", 32);
        byte[] content = hkdf(secret, "content-key", 32);
        byte[] lookup = hkdf(secret, "lookup", 10);
        return new Secret(secret.clone(), seed, Ed25519.rawPublicKey(Ed25519.fromSeed(seed).getPublic()), content,
                base32(lookup));
    }

    /** The compact key: the delegation travels in it, so a client needs no beacon round trip for it. */
    /**
     * A key a person pastes: the compact form {@code aspace-inv1-<code>-<secret>[-<delegation>][@host]} or the link
     * form {@code <scheme>://<host>/j/<code>#<secret>[.<delegation>]}.
     *
     * @param secret     the derived secret, whose code the key's code must equal
     * @param delegation the founder's delegation, base64, or null when the key carries none
     * @param beacon     the base URL of the beacon the key names, or null when it names none
     */
    record Parsed(Secret secret, String delegation, String beacon) {
    }

    static Parsed parse(String text) {
        String key = text == null ? "" : text.strip();
        String code;
        String secret;
        String delegation;
        String beacon;
        int jPath = key.indexOf("/j/");
        if (key.startsWith(PREFIX)) {
            String body = key.substring(PREFIX.length());
            int at = body.indexOf('@');
            String host = at < 0 ? null : body.substring(at + 1);
            body = at < 0 ? body : body.substring(0, at);
            String[] parts = body.split("-", -1);
            if (parts.length < 2 || parts.length > 3) {
                throw new IllegalArgumentException("an invite key is aspace-inv1-<code>-<secret>[-<delegation>][@host]");
            }
            code = parts[0];
            secret = parts[1];
            delegation = parts.length == 3 ? parts[2] : null;
            beacon = host == null || host.isBlank() ? null : (loopbackHost(host) ? "http://" : "https://") + host;
        } else if (jPath > 0 && key.contains("#")) {
            URI uri = URI.create(key);
            String path = uri.getRawPath();
            code = path.substring(path.indexOf("/j/") + 3);
            String fragment = uri.getRawFragment();
            int dot = fragment.indexOf('.');
            secret = dot < 0 ? fragment : fragment.substring(0, dot);
            delegation = dot < 0 ? null : fragment.substring(dot + 1);
            beacon = uri.getScheme() + "://" + uri.getRawAuthority();
        } else {
            throw new IllegalArgumentException("not an invite key: it starts aspace-inv1- or is a /j/ link");
        }
        Secret derived = derive(base32Decode(secret));
        if (!derived.code().equalsIgnoreCase(code)) {
            throw new IllegalArgumentException("the invite key's code does not match its secret; was it copied whole?");
        }
        return new Parsed(derived, delegation == null || delegation.isBlank() ? null
                : Base64.getEncoder().encodeToString(base32Decode(delegation)), beacon);
    }

    private static boolean loopbackHost(String host) {
        return PwsHttp.loopbackHost(host);
    }

    static String compact(Secret secret, String delegationBase64, String host) {
        StringBuilder out = new StringBuilder(PREFIX).append(secret.code()).append('-').append(base32(secret.secret()));
        if (delegationBase64 != null && !delegationBase64.isBlank()) {
            out.append('-').append(base32(Base64.getDecoder().decode(delegationBase64)));
        }
        if (host != null && !host.isBlank()) {
            out.append('@').append(host.strip().toLowerCase(java.util.Locale.ROOT));
        }
        return out.toString();
    }

    /** The URL rendering for a phone; the server receives the path only. */
    static String url(Secret secret, String delegationBase64, String scheme, String host) {
        String fragment = base32(secret.secret()) + (delegationBase64 == null || delegationBase64.isBlank() ? ""
                : "." + base32(Base64.getDecoder().decode(delegationBase64)));
        return scheme + "://" + host + "/j/" + secret.code() + "#" + fragment;
    }

    /** RFC 5869 HKDF-SHA-256, extract and expand. */
    static byte[] hkdf(byte[] ikm, String info, int length) {
        try {
            Mac extract = Mac.getInstance("HmacSHA256");
            extract.init(new SecretKeySpec(SALT.getBytes(java.nio.charset.StandardCharsets.US_ASCII), "HmacSHA256"));
            byte[] prk = extract.doFinal(ikm);
            Mac expand = Mac.getInstance("HmacSHA256");
            expand.init(new SecretKeySpec(prk, "HmacSHA256"));
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] previous = new byte[0];
            for (int i = 1; out.size() < length; i++) {
                expand.update(previous);
                expand.update(info.getBytes(java.nio.charset.StandardCharsets.UTF_8));
                expand.update((byte) i);
                previous = expand.doFinal();
                out.write(previous, 0, previous.length);
            }
            return Arrays.copyOf(out.toByteArray(), length);
        } catch (GeneralSecurityException e) {
            throw new IllegalStateException(e);
        }
    }

    /** Crockford base32, no padding. */
    static String base32(byte[] data) {
        StringBuilder out = new StringBuilder((data.length * 8 + 4) / 5);
        int buffer = 0;
        int bits = 0;
        for (byte b : data) {
            buffer = (buffer << 8) | (b & 0xFF);
            bits += 8;
            while (bits >= 5) {
                out.append(ALPHABET.charAt((buffer >> (bits - 5)) & 31));
                bits -= 5;
            }
            buffer &= (1 << bits) - 1;
        }
        if (bits > 0) {
            out.append(ALPHABET.charAt((buffer << (5 - bits)) & 31));
        }
        return out.toString();
    }

    /** Crockford base32 decoded: case-insensitive, dashes ignored, O read as 0, I and L as 1. */
    static byte[] base32Decode(String text) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        int buffer = 0;
        int bits = 0;
        for (char c : text.toUpperCase(java.util.Locale.ROOT).toCharArray()) {
            if (c == '-' || c == ' ') {
                continue;
            }
            int value = c == 'O' ? 0 : c == 'I' || c == 'L' ? 1 : ALPHABET.indexOf(c);
            if (value < 0) {
                throw new IllegalArgumentException("not Crockford base32: " + c);
            }
            buffer = (buffer << 5) | value;
            bits += 5;
            if (bits >= 8) {
                out.write((buffer >> (bits - 8)) & 0xFF);
                bits -= 8;
                buffer &= (1 << bits) - 1;
            }
        }
        return out.toByteArray();
    }

    /** Six characters a requester and the developer compare before an approval (PWS-N-07). */
    static String verificationCode(byte[] rawPublicKey) {
        try {
            byte[] digest = java.security.MessageDigest.getInstance("SHA-256").digest(rawPublicKey);
            String code = base32(Arrays.copyOf(digest, 4)).substring(0, 6);
            return code.substring(0, 3) + "-" + code.substring(3);
        } catch (GeneralSecurityException e) {
            throw new IllegalStateException(e);
        }
    }
}
