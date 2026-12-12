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

import ai.badmonkey.agentspaces.api.spi.SchemaRegistry;
import ai.badmonkey.agentspaces.harness.records.HarnessSchemas;

import java.util.Optional;

/**
 * The names the PWS reads and writes under: the harness records' {@code aspace:harness/Name@1}, the
 * file-share notice under the Groovy console's name, and every other type under the default
 * {@code <class name>#v1}.
 */
final class PwsSchemas implements SchemaRegistry {

    static final String SHARED_FILE = "ai.badmonkey.agentspaces.groovy.console.files.SharedFile#v1";

    private final HarnessSchemas harness = new HarnessSchemas();

    @Override
    public String register(Class<?> entryType) {
        return entryType == SharedFile.class ? SHARED_FILE : harness.register(entryType);
    }

    @Override
    public String schemaNameOf(Class<?> entryType) {
        return entryType == SharedFile.class ? SHARED_FILE : harness.schemaNameOf(entryType);
    }

    @Override
    public Optional<Class<?>> classFor(String schemaName) {
        return SHARED_FILE.equals(schemaName) ? Optional.of(SharedFile.class) : harness.classFor(schemaName);
    }
}
