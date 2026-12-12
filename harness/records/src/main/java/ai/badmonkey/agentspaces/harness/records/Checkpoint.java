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
 * A session's state saved before compaction or shutdown (D7), restored as context on resume.
 *
 * @param session the session
 * @param summary what the session was doing
 * @param openTasks the tasks the session had open
 * @param files the files it touched
 * @param transcriptRef the transcript's content root, or null
 * @param treeRef the worktree tree root (D12), or null
 */
public record Checkpoint(
        String session,
        String summary,
        List<String> openTasks,
        List<String> files,
        String transcriptRef,
        String treeRef) {

    /** Checks the bounds and copies the lists. */
    public Checkpoint {
        session = Checks.required(session, "session");
        Checks.text(summary, "summary");
        openTasks = Checks.list(openTasks, "openTasks");
        files = Checks.list(files, "files");
        Checks.shortText(transcriptRef, "transcriptRef");
        Checks.shortText(treeRef, "treeRef");
    }
}
