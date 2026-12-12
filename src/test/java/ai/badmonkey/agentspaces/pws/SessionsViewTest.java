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

import static org.assertj.core.api.Assertions.assertThat;

/** The Sessions page names this machine's harness resident (phase 5): from its address file, while it runs. */
class SessionsViewTest {

    @TempDir
    Path dir;

    @Test
    void theResidentIsShownWhileItRunsWithWhetherItIsInThisGroup() throws Exception {
        Path file = dir.resolve("resident.json");
        assertThat(SessionsView.resident(file, "zHome")).as("no file").isNull();
        Files.writeString(file, "{\"version\":1,\"pid\":" + ProcessHandle.current().pid()
                + ",\"group\":\"home\",\"groupId\":\"zHome\",\"peer\":\"zPeer\","
                + "\"through\":\"the personal workspace at http://127.0.0.1:7670\",\"started\":\"2026-11-26T15:00:00Z\"}");
        var here = SessionsView.resident(file, "zHome");
        assertThat(here.path("inThisGroup").asBoolean()).isTrue();
        assertThat(here.path("through").asText()).contains("personal workspace");
        assertThat(SessionsView.resident(file, "zOther").path("inThisGroup").asBoolean()).isFalse();
        Files.writeString(file, Files.readString(file).replace("\"pid\":" + ProcessHandle.current().pid(), "\"pid\":999999999"));
        assertThat(SessionsView.resident(file, "zHome")).as("a resident whose process is gone").isNull();
        Files.writeString(file, "not json");
        assertThat(SessionsView.resident(file, "zHome")).isNull();
    }
}
