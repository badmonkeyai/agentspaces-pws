/*
 * Copyright 2026 Bad Monkey, Inc.
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     https://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package ai.badmonkey.agentspaces.harness.records;

import java.util.regex.Pattern;

/**
 * One count a tool posts to the group's {@code metrics} space (srad/harness-task-bidding.md §3.5): what it counts,
 * whose count it is, the day, and the count so far that day. A poster writes the newest count and cancels the one
 * before it, so a reader keeps the newest entry for each name, source and day.
 *
 * @param name   what is counted, dotted: {@code reads.space_search}
 * @param source whose count it is: an agent id ({@code harness-codex-3f2a91c0}) or a tool's name
 * @param day    the day counted, {@code YYYY-MM-DD} in UTC
 * @param value  the count so far that day
 * @param unit   what one is ({@code calls}), or null
 */
public record Metric(
        String name,
        String source,
        String day,
        long value,
        String unit) {

    private static final Pattern DAY = Pattern.compile("\\d{4}-\\d{2}-\\d{2}");

    public Metric {
        name = Checks.required(name, "name");
        source = Checks.required(source, "source");
        day = Checks.required(day, "day");
        if (!DAY.matcher(day).matches()) {
            throw new IllegalArgumentException("day must be YYYY-MM-DD: " + day);
        }
        Checks.shortText(unit, "unit");
    }
}
