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

import ai.badmonkey.agentspaces.api.ad.GroupAdvertisement;
import ai.badmonkey.agentspaces.api.space.ConflictStrategyType;
import ai.badmonkey.agentspaces.common.codec.CborCodec;
import ai.badmonkey.agentspaces.identity.PeerIdentity;
import ai.badmonkey.agentspaces.peering.node.GroupFounding;
import ai.badmonkey.agentspaces.peering.node.SignedGroupAdvertisement;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Base64;
import java.util.Comparator;
import java.util.List;
import java.util.Optional;
import java.util.regex.Pattern;
import java.util.stream.Stream;

/**
 * The signed foundings of the groups the PWS founded (agentspaces-pws.md PWS-P-02, PWS-G-01):
 * {@code groups/<name>.founding} holds the base64 CBOR of each one, the value of the starter's
 * {@code founding-document} property. A founding never changes once written, so the group's id
 * never changes either.
 */
final class FoundingStore {

    /** The home group's name. */
    static final String HOME = "home";

    /** A group name: lowercase letters, digits, and dashes, 1 to 64 characters, starting with a letter. */
    static final Pattern NAME = Pattern.compile("[a-z][a-z0-9-]{0,63}");

    /**
     * How long a newcomer's cache keeps the founding advertisement. The founding's signature has no
     * expiry ({@link GroupFounding#verify}), so the group outlives it.
     */
    static final Duration TTL = Duration.ofDays(365);

    private static final String SUFFIX = ".founding";
    private static final CborCodec CODEC = CborCodec.defaultCodec();

    private final Path dir;

    FoundingStore(Path dir) {
        this.dir = dir;
    }

    /** The group named {@code name}, when the PWS founded it. */
    Optional<Founded> read(String name) {
        Path file = dir.resolve(name + SUFFIX);
        if (!Files.exists(file)) {
            return Optional.empty();
        }
        try {
            return Optional.of(Founded.decode(name, Files.readString(file, StandardCharsets.UTF_8).strip()));
        } catch (IOException e) {
            throw new UncheckedIOException("cannot read " + file, e);
        } catch (RuntimeException e) {
            throw new IllegalStateException(file + " is not the base64 CBOR of a signed founding", e);
        }
    }

    /** Every group the PWS founded, the home group first, then by name. */
    List<Founded> all() {
        if (!Files.isDirectory(dir)) {
            return List.of();
        }
        List<Founded> all = new ArrayList<>();
        try (Stream<Path> files = Files.list(dir)) {
            files.map(f -> f.getFileName().toString())
                    .filter(f -> f.endsWith(SUFFIX))
                    .map(f -> f.substring(0, f.length() - SUFFIX.length()))
                    .filter(n -> NAME.matcher(n).matches())
                    .forEach(n -> read(n).ifPresent(all::add));
        } catch (IOException e) {
            throw new UncheckedIOException("cannot list " + dir, e);
        }
        all.sort(Comparator.comparing((Founded f) -> !f.name().equals(HOME)).thenComparing(Founded::name));
        return all;
    }

    /**
     * Founds a group and stores its founding.
     *
     * @throws IllegalArgumentException when the name is not a group name
     * @throws IllegalStateException    when the PWS already founded a group by that name
     */
    Founded found(PeerIdentity founder, String name, Admission admission, Instant now) {
        if (name == null || !NAME.matcher(name).matches()) {
            throw new IllegalArgumentException("a group name is 1 to 64 lowercase letters, digits, and dashes,"
                    + " starting with a letter: '" + name + "'");
        }
        if (read(name).isPresent()) {
            throw new IllegalStateException("the PWS already founded a group named " + name);
        }
        SignedGroupAdvertisement founding = GroupFounding.found(founder, name, admission.policy(),
                ConflictStrategyType.LEASE_RACE, GroupAdvertisement.GossipParameters.defaults(), now, TTL);
        Founded founded = new Founded(name, founding);
        OwnerFiles.directory(dir);
        OwnerFiles.write(dir.resolve(name + SUFFIX), founded.encoded() + "\n");
        return founded;
    }

    /** Moves a founding to {@code groups/archive/} when the PWS leaves the group; returns what undoes it. */
    Runnable archive(String name) {
        if (HOME.equals(name)) {
            throw new IllegalArgumentException("the PWS never leaves its home group");
        }
        return JoinStore.Archive.move(dir, name + SUFFIX);
    }

    /** The home group, founded now with {@code admission} when the PWS has none yet. */
    Founded home(PeerIdentity founder, Admission admission, Instant now) {
        return read(HOME).orElseGet(() -> found(founder, HOME, admission, now));
    }

    /**
     * A group the PWS founded.
     *
     * @param name     the name it was founded with
     * @param founding the signed founding advertisement
     */
    record Founded(String name, SignedGroupAdvertisement founding) {

        static Founded decode(String name, String base64) {
            SignedGroupAdvertisement founding = CODEC.fromWire(Base64.getDecoder().decode(base64),
                    SignedGroupAdvertisement.class);
            if (!GroupFounding.verify(founding)) {
                throw new IllegalStateException("the founding of " + name + " does not verify");
            }
            return new Founded(name, founding);
        }

        /** The base64 CBOR, the starter's {@code founding-document} value. */
        String encoded() {
            return Base64.getEncoder().encodeToString(CODEC.toBytes(founding));
        }

        /** The group's {@code aspace://} id. */
        String id() {
            return founding.advertisement().id();
        }

        Admission admission() {
            return Admission.of(founding.advertisement().membershipPolicy());
        }
    }
}
