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

import java.util.List;
import java.util.Objects;

/** The bounds every harness record holds to: field lengths and list sizes. */
final class Checks {

    /** The longest identifier, name, path, or reference. */
    static final int MAX_SHORT = 1_024;

    /** The longest free text (a note's text, a task's brief, a summary). */
    static final int MAX_TEXT = 16_384;

    /** The most items in a list field. */
    static final int MAX_ITEMS = 256;

    private Checks() {
    }

    static String required(String value, String field) {
        Objects.requireNonNull(value, field);
        if (value.isBlank()) {
            throw new IllegalArgumentException(field + " must not be blank");
        }
        return shortText(value, field);
    }

    static String shortText(String value, String field) {
        return bounded(value, field, MAX_SHORT);
    }

    static String text(String value, String field) {
        return bounded(value, field, MAX_TEXT);
    }

    static List<String> list(List<String> values, String field) {
        if (values == null) {
            return List.of();
        }
        if (values.size() > MAX_ITEMS) {
            throw new IllegalArgumentException(field + " holds more than " + MAX_ITEMS + " items");
        }
        for (String value : values) {
            Objects.requireNonNull(value, field + " item");
            shortText(value, field + " item");
        }
        return List.copyOf(values);
    }

    private static String bounded(String value, String field, int max) {
        if (value != null && value.length() > max) {
            throw new IllegalArgumentException(field + " is longer than " + max + " characters");
        }
        return value;
    }
}
