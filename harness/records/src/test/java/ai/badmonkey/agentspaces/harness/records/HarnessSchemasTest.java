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

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

class HarnessSchemasTest {

    private final HarnessSchemas schemas = new HarnessSchemas();

    /** D4: every harness record is named aspace:harness/<Name>@1 and resolves back to its class. */
    @Test
    void everyHarnessRecordHasItsNamespacedName() {
        assertThat(HarnessSchemas.RECORDS).hasSize(10);
        for (Class<? extends Record> type : HarnessSchemas.RECORDS) {
            String name = "aspace:harness/" + type.getSimpleName() + "@1";
            assertThat(schemas.schemaNameOf(type)).isEqualTo(name);
            assertThat(schemas.register(type)).isEqualTo(name);
            assertThat(schemas.classFor(name)).contains(type);
        }
    }

    /** Every other type keeps the default name, so manifests and library records match the fleet. */
    @Test
    void otherTypesKeepTheDefaultName() {
        assertThatThrownBy(() -> schemas.schemaNameOf(String.class))
                .isInstanceOf(IllegalArgumentException.class);
        assertThat(schemas.register(String.class)).isEqualTo("java.lang.String#v1");
        assertThat(schemas.schemaNameOf(String.class)).isEqualTo("java.lang.String#v1");
        assertThat(schemas.classFor("java.lang.String#v1")).contains(String.class);
        assertThat(schemas.classFor("aspace:harness/Unknown@1")).isEmpty();
    }
}
