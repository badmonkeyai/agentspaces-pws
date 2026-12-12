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
 * A unit of work any peer may take (D6): present is open, taken is claimed, completed is
 * done, lapsed is reassignable.
 *
 * @param title a short title
 * @param brief what to do
 * @param requires the capabilities a worker needs
 * @param harness a pinned worker kind, or null
 * @param repo the repository, or null
 * @param ref the branch or commit to start from, or null
 * @param acceptance a command whose success accepts the work, or null
 * @param inputs content roots of the task's inputs
 * @param parent the parent task, or null
 */
public record Task(
        String title,
        String brief,
        List<String> requires,
        String harness,
        String repo,
        String ref,
        String acceptance,
        List<String> inputs,
        String parent) {

    /** Checks the bounds and copies the lists. */
    public Task {
        title = Checks.required(title, "title");
        Checks.text(brief, "brief");
        requires = Checks.list(requires, "requires");
        Checks.shortText(harness, "harness");
        Checks.shortText(repo, "repo");
        Checks.shortText(ref, "ref");
        Checks.text(acceptance, "acceptance");
        inputs = Checks.list(inputs, "inputs");
        Checks.shortText(parent, "parent");
    }
}
