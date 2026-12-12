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

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Instant;
import java.util.Optional;

/**
 * {@code ~/.agentspaces/pws.json} (agentspaces-pws.md section 3.2, PWS-P-05): where local clients
 * find a running PWS. A client trusts it only while the process it names is alive.
 */
final class AddressFile {

    /** The format version (PWS-F-01). */
    static final int VERSION = 1;

    private static final ObjectMapper JSON = new ObjectMapper();

    private final Path file;
    private final long pid = ProcessHandle.current().pid();

    AddressFile(Path file) {
        this.file = file;
    }

    Path file() {
        return file;
    }

    /** Writes the address of this PWS, replacing a file a dead PWS left behind. */
    /** Writes the address, with the PWS's directory, where local clients find {@code local/<group>.invite} (PWS-N-09). */
    void write(String url, String peer, String home, Instant started, java.nio.file.Path directory) {
        ObjectNode node = JSON.createObjectNode();
        node.put("version", VERSION);
        node.put("url", url);
        node.put("pid", pid);
        node.put("peer", peer);
        node.put("home", home);
        node.put("started", started.toString());
        if (directory != null) {
            node.put("directory", directory.toAbsolutePath().toString());
        }
        node.put("pws", Version.current());
        OwnerFiles.write(file, node.toPrettyString() + "\n");
    }

    /** Removes the file when it still names this process. */
    void removeIfOurs() {
        read(file).filter(a -> a.pid() == pid).ifPresent(a -> {
            try {
                Files.deleteIfExists(file);
            } catch (IOException ignored) {
                // a stale file names a dead pid, and clients ignore it
            }
        });
    }

    /**
     * The address in {@code file}, whatever process wrote it.
     *
     * @return empty when the file is absent or unreadable
     */
    static Optional<Address> read(Path file) {
        try {
            if (!Files.exists(file)) {
                return Optional.empty();
            }
            JsonNode node = JSON.readTree(file.toFile());
            return Optional.of(new Address(node.path("version").asInt(), node.path("url").asText(),
                    node.path("pid").asLong(), node.path("peer").asText(), node.path("home").asText()));
        } catch (IOException e) {
            return Optional.empty();
        }
    }

    /**
     * One address.
     *
     * @param version the format version
     * @param url     the PWS's HTTP address
     * @param pid     the PWS's process
     * @param peer    the PWS peer's PeerID
     * @param home    the home group's {@code aspace://} id
     */
    record Address(int version, String url, long pid, String peer, String home) {

        /** Whether the process that wrote the address is still running. */
        boolean alive() {
            return ProcessHandle.of(pid).map(ProcessHandle::isAlive).orElse(false);
        }
    }
}
