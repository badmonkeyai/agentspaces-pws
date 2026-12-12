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
package ai.badmonkey.agentspaces.harness.records;

import org.junit.jupiter.api.Test;

import java.util.Collections;
import java.util.List;
import java.util.Map;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

class RecordsTest {

    /** A null list reads as empty, and a list is copied, so a record never changes under its reader. */
    @Test
    void listsAreCopiedAndNullReadsAsEmpty() {
        java.util.ArrayList<String> caps = new java.util.ArrayList<>(List.of("review"));
        Presence presence = new Presence("codex", "thr_1", null, null, null, caps, 0, null, null);
        caps.add("implement");
        assertThat(presence.capabilities()).containsExactly("review");
        assertThat(presence.live()).isEmpty();
    }

    /** Required fields refuse null and blank values. */
    @Test
    void requiredFieldsRefuseBlank() {
        assertThatThrownBy(() -> new Presence(" ", "s", null, null, null, List.of(), 0, null, List.of()))
                .isInstanceOf(IllegalArgumentException.class).hasMessageContaining("harness");
        assertThatThrownBy(() -> new Note(null, null, "t", List.of(), List.of(), null, null, null, null))
                .isInstanceOf(NullPointerException.class).hasMessageContaining("title");
    }

    /** Text, list items, and list sizes are bounded. */
    @Test
    void lengthsAndSizesAreBounded() {
        String long1 = "x".repeat(Checks.MAX_TEXT + 1);
        assertThatThrownBy(() -> new Note(null, "t", long1, List.of(), List.of(), null, null, null, null))
                .isInstanceOf(IllegalArgumentException.class).hasMessageContaining("text");
        List<String> many = Collections.nCopies(Checks.MAX_ITEMS + 1, "a");
        assertThatThrownBy(() -> new Task("t", "b", many, null, null, null, null, List.of(), null))
                .isInstanceOf(IllegalArgumentException.class).hasMessageContaining("requires");
        assertThatThrownBy(() -> new Task("t", "b", java.util.Arrays.asList("a", null), null, null, null, null,
                List.of(), null)).isInstanceOf(NullPointerException.class);
    }

    /** A result's status and a reservation's resource have fixed forms; a percent is -1 or 0 to 100. */
    @Test
    void enumeratedFieldsHoldTheirForms() {
        assertThatThrownBy(() -> new Result("t", "done", null, List.of(), List.of(), null, null))
                .isInstanceOf(IllegalArgumentException.class).hasMessageContaining("status");
        assertThat(new Result("t", Result.FAILED, null, null, null, null, null).status()).isEqualTo("failed");
        assertThatThrownBy(() -> new Reservation("src/A.java", null, "s"))
                .isInstanceOf(IllegalArgumentException.class).hasMessageContaining("resource");
        assertThat(new Reservation("file:src/A.java", null, "s").resource()).isEqualTo("file:src/A.java");
        assertThatThrownBy(() -> new Progress("t", null, 101, List.of()))
                .isInstanceOf(IllegalArgumentException.class);
        assertThat(new Progress("t", null, -1, null).percent()).isEqualTo(-1);
    }

    /** D11: the artifact attributes leave out absent values and refuse an unknown kind. */
    @Test
    void artifactAttrsLeaveOutAbsentValues() {
        assertThat(ArtifactAttrs.of("task-1", null, ArtifactAttrs.LOG, "git@x:y.git"))
                .containsExactly(Map.entry(ArtifactAttrs.KIND, "log"), Map.entry(ArtifactAttrs.REPO, "git@x:y.git"),
                        Map.entry(ArtifactAttrs.TASK, "task-1"));
        assertThatThrownBy(() -> ArtifactAttrs.of(null, null, "video", null))
                .isInstanceOf(IllegalArgumentException.class);
    }
}
