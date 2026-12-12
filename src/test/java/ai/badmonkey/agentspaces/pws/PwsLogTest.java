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

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.time.Instant;
import java.time.InstantSource;
import java.util.Map;

import static org.assertj.core.api.Assertions.assertThat;

/** The log's files: retention (PWS-L-04), a line a crash cut short (PWS-Q-REL-03), and the filters (PWS-L-03). */
class PwsLogTest {

    @TempDir
    Path dir;

    @Test
    void oldDaysGoAShortLineIsSkippedAndTheFiltersNarrow() throws Exception {
        Instant now = Instant.parse("2026-11-25T12:00:00Z");
        Files.createDirectories(dir);
        Files.writeString(dir.resolve("2026-10-01.jsonl"), "{\"t\":\"2026-10-01T00:00:00Z\",\"kind\":\"old\"}\n");
        Files.writeString(dir.resolve("2026-11-20.jsonl"), "{\"t\":\"2026-11-20T00:00:00Z\",\"kind\":\"recent\"}\n");
        PwsLog log = new PwsLog(dir, null, InstantSource.fixed(now), Duration.ofDays(30), Duration.ZERO,
                g -> java.util.Optional.empty(), null);

        log.prune();
        assertThat(log.days()).containsExactly("2026-11-20");

        log.write("member.joined", "aspace://g1", "peer-a", "member peer-a", Map.of());
        log.write("entry.written", "aspace://g1", "peer-a/app", "entry in notes x", Map.of("type", "Note"));
        log.write("member.joined", "aspace://g2", "peer-b", "member peer-b", Map.of());
        Files.writeString(dir.resolve("2026-11-25.jsonl"), "{\"t\":\"2026-11-25T12:00:00Z\",\"kind\":\"cut",
                java.nio.file.StandardOpenOption.APPEND);

        assertThat(log.query(null, null, null, null, 100)).hasSize(3);
        assertThat(log.query(null, "member", null, null, 100)).hasSize(2)
                .first().satisfies(l -> assertThat(l.path("actor").asText()).isEqualTo("peer-b"));
        assertThat(log.query(null, null, "aspace://g1", null, 100)).hasSize(2);
        assertThat(log.query(null, null, null, "NOTE", 100)).singleElement()
                .satisfies(l -> assertThat(l.path("type").asText()).isEqualTo("Note"));
        assertThat(log.query(null, null, null, "peer-a", null, 100)).hasSize(2);
        assertThat(log.query(null, null, null, "peer-a/app", null, 100)).singleElement()
                .satisfies(l -> assertThat(l.path("kind").asText()).isEqualTo("entry.written"));
        assertThat(log.query(null, null, null, "peer", null, 100)).isEmpty();
        assertThat(log.query(java.time.LocalDate.parse("2026-11-20"), null, null, null, 100)).hasSize(1);
        assertThat(log.days()).containsExactly("2026-11-25", "2026-11-20");
    }
}
