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

import ai.badmonkey.agentspaces.harness.records.SpaceInfo;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/**
 * The spaces agents created in each group (agentspaces-harness.md D13): {@code groups/<group>.spaces}, one
 * name a line, owner-only. The PWS declares them beside the harness spaces, so it holds what is written in
 * them while the agents that use them are away.
 */
final class CreatedSpaces {

    /** The most created spaces a group may have. */
    static final int MAX_PER_GROUP = 16;

    private final Path dir;

    CreatedSpaces(Path dir) {
        this.dir = dir;
    }

    private Path file(String group) {
        if (!group.matches("[A-Za-z0-9._-]{1,64}")) {
            throw new IllegalArgumentException("not a group name: " + group);
        }
        return dir.resolve(group + ".spaces");
    }

    /** The created spaces of {@code group}, in the order they were created; names that fail the rule are skipped. */
    synchronized List<String> of(String group) {
        Path file = file(group);
        if (!Files.exists(file)) {
            return List.of();
        }
        try {
            List<String> out = new ArrayList<>();
            for (String line : Files.readAllLines(file, StandardCharsets.UTF_8)) {
                String name = line.strip();
                if (SpaceInfo.NAME.matcher(name).matches() && !out.contains(name) && out.size() < MAX_PER_GROUP) {
                    out.add(name);
                }
            }
            return List.copyOf(out);
        } catch (IOException e) {
            throw new UncheckedIOException("cannot read " + file, e);
        }
    }

    /** Sets the created spaces of {@code group}. */
    synchronized void set(String group, List<String> names) {
        OwnerFiles.directory(dir);
        OwnerFiles.write(file(group), names.isEmpty() ? "" : String.join("\n", names) + "\n");
    }
}
