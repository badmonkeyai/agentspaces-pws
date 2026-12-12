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

/**
 * The completion of a task (D6): a claim, whose artifacts, commits, and tests are the evidence
 * a reviewer checks.
 *
 * @param task the task
 * @param status {@code completed} or {@code failed}
 * @param summary what was done
 * @param artifacts content roots of the evidence
 * @param commits commit ids
 * @param tests a test summary, or null
 * @param review a reviewer's verdict, or null
 */
public record Result(
        String task,
        String status,
        String summary,
        List<String> artifacts,
        List<String> commits,
        String tests,
        String review) {

    /** A task that finished its work. */
    public static final String COMPLETED = "completed";

    /** A task that could not finish. */
    public static final String FAILED = "failed";

    /** Checks the bounds and copies the lists. */
    public Result {
        task = Checks.required(task, "task");
        if (!COMPLETED.equals(status) && !FAILED.equals(status)) {
            throw new IllegalArgumentException("status must be completed or failed: " + status);
        }
        Checks.text(summary, "summary");
        artifacts = Checks.list(artifacts, "artifacts");
        commits = Checks.list(commits, "commits");
        Checks.text(tests, "tests");
        Checks.text(review, "review");
    }
}
