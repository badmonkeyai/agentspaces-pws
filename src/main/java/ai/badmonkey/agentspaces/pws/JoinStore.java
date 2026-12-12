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

import ai.badmonkey.agentspaces.peering.node.SignedGroupAdvertisement;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Optional;
import java.util.stream.Stream;

/**
 * The groups the PWS joined (agentspaces-pws.md PWS-G-02): {@code groups/<name>.joined} holds the
 * group's signed founding, which the PWS verified against its id when it joined, the seeds, and the
 * beacon URL it came from. Every later start joins with the founding, so a group whose members are all
 * offline never stops the PWS from starting; the seeds and the beacon find them when they return.
 */
final class JoinStore {

    private static final String SUFFIX = ".joined";
    private static final ObjectMapper JSON = new ObjectMapper();

    private final Path dir;

    JoinStore(Path dir) {
        this.dir = dir;
    }

    /**
     * One joined group.
     *
     * @param name   the PWS's name for it
     * @param founded the verified founding
     * @param seeds  {@code scheme://host:port} or {@code host:port}
     * @param beacon the beacon document URL, or empty
     */
    /**
     * A group the PWS joined.
     *
     * @param credential the join credential the PWS presents (an invite group: signed under the invite key's
     *                   delegation, or issued on an approved request), empty for an open group
     */
    record Joined(String name, FoundingStore.Founded founded, List<String> seeds, String beacon, String credential) {

        String id() {
            return founded.id();
        }
    }

    List<Joined> all() {
        if (!Files.isDirectory(dir)) {
            return List.of();
        }
        List<Joined> all = new ArrayList<>();
        try (Stream<Path> files = Files.list(dir)) {
            for (Path file : (Iterable<Path>) files::iterator) {
                String name = file.getFileName().toString();
                if (name.endsWith(SUFFIX)) {
                    read(name.substring(0, name.length() - SUFFIX.length())).ifPresent(all::add);
                }
            }
        } catch (IOException e) {
            throw new UncheckedIOException("cannot list " + dir, e);
        }
        all.sort(Comparator.comparing(Joined::name));
        return all;
    }

    Optional<Joined> read(String name) {
        Path file = dir.resolve(name + SUFFIX);
        if (!Files.exists(file)) {
            return Optional.empty();
        }
        try {
            JsonNode node = JSON.readTree(file.toFile());
            List<String> seeds = new ArrayList<>();
            node.path("seeds").forEach(s -> seeds.add(s.asText()));
            return Optional.of(new Joined(name, FoundingStore.Founded.decode(name, node.path("founding").asText()),
                    seeds, node.path("beacon").asText(""), node.path("credential").asText("")));
        } catch (IOException e) {
            throw new UncheckedIOException("cannot read " + file, e);
        }
    }

    Joined write(String name, SignedGroupAdvertisement founding, List<String> seeds, String beacon, String credential) {
        Joined joined = new Joined(name, new FoundingStore.Founded(name, founding), List.copyOf(seeds),
                beacon == null ? "" : beacon, credential == null ? "" : credential);
        ObjectNode node = JSON.createObjectNode();
        node.put("name", name);
        node.put("id", joined.id());
        node.put("founding", joined.founded().encoded());
        ArrayNode list = node.putArray("seeds");
        seeds.forEach(list::add);
        node.put("beacon", joined.beacon());
        if (!joined.credential().isEmpty()) {
            node.put("credential", joined.credential());
        }
        node.put("joined", Instant.now().toString());
        OwnerFiles.directory(dir);
        OwnerFiles.write(dir.resolve(name + SUFFIX), node.toPrettyString() + "\n");
        return joined;
    }

    /** Moves the group's file to {@code groups/archive/}; returns what undoes it. */
    Runnable archive(String name) {
        return Archive.move(dir, name + SUFFIX);
    }

    /** Moving a group's file aside, and back. */
    static final class Archive {

        private Archive() {
        }

        static Runnable move(Path dir, String fileName) {
            Path from = dir.resolve(fileName);
            Path to = OwnerFiles.directory(dir.resolve("archive")).resolve(Instant.now().toEpochMilli() + "-" + fileName);
            try {
                Files.move(from, to);
            } catch (IOException e) {
                throw new UncheckedIOException("cannot archive " + from, e);
            }
            return () -> {
                try {
                    Files.move(to, from);
                } catch (IOException e) {
                    throw new UncheckedIOException("cannot restore " + from, e);
                }
            };
        }
    }
}
