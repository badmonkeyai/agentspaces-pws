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
 * A decision or discovery shared across harnesses (D5): written by {@code space_put} in one
 * session and read with its provenance in another. The issuer, the time, and the attestation are the
 * entry's, not fields here.
 *
 * @param key a caller-chosen key, or null
 * @param title a short title
 * @param text the note's body
 * @param tags free tags
 * @param refs content roots, URLs, or commit ids
 * @param repo the repository, or null
 * @param path the path in the repository, or null
 * @param session the writing session, or null
 * @param harness the writing harness, or null
 */
public record Note(
        String key,
        String title,
        String text,
        List<String> tags,
        List<String> refs,
        String repo,
        String path,
        String session,
        String harness) {

    /** Checks the bounds and copies the lists. */
    public Note {
        Checks.shortText(key, "key");
        title = Checks.required(title, "title");
        Checks.text(text, "text");
        tags = Checks.list(tags, "tags");
        refs = Checks.list(refs, "refs");
        Checks.shortText(repo, "repo");
        Checks.shortText(path, "path");
        Checks.shortText(session, "session");
        Checks.shortText(harness, "harness");
    }
}
