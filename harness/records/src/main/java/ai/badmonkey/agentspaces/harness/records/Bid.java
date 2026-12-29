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

/**
 * A session's bid on a biddable task (srad/harness-task-bidding.md §3.2): minutes of work, how sure the bidder is
 * it meets the acceptance criteria, and one line on how. The resident turns it into the bid of an {@code AUCTION}
 * take when the task's window closes: {@code (100 - confidence) * 1000 + estimate}, lower wins.
 *
 * @param task       the biddable task's key ({@code task.key} tag)
 * @param estimate   minutes of work, 1 to 480
 * @param confidence 0 to 100
 * @param approach   one line on how, at most 280 characters, or null
 * @param harness    the bidding session's harness, or null
 * @param session    the bidding session
 */
public record Bid(
        String task,
        int estimate,
        int confidence,
        String approach,
        String harness,
        String session) {

    /** The longest estimate, in minutes. */
    public static final int MAX_ESTIMATE = 480;
    /** The longest approach, in characters. */
    public static final int MAX_APPROACH = 280;

    public Bid {
        task = Checks.required(task, "task");
        if (estimate < 1 || estimate > MAX_ESTIMATE) {
            throw new IllegalArgumentException("estimate must be 1 to " + MAX_ESTIMATE + " minutes: " + estimate);
        }
        if (confidence < 0 || confidence > 100) {
            throw new IllegalArgumentException("confidence must be 0 to 100: " + confidence);
        }
        if (approach != null && approach.codePointCount(0, approach.length()) > MAX_APPROACH) {
            throw new IllegalArgumentException("approach holds more than " + MAX_APPROACH + " characters");
        }
        Checks.shortText(harness, "harness");
        session = Checks.required(session, "session");
        Checks.shortText(session, "session");
    }

    /** The bid of the {@code AUCTION} take this bid becomes: confidence first, then the estimate; lower wins. */
    public double score() {
        return (100 - confidence) * 1000.0 + estimate;
    }
}
