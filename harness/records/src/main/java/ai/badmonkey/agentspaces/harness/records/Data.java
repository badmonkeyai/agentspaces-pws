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

/**
 * One version of a file's content, or something derived from it, cached in the group's {@code data} space
 * (agentspaces-harness.md D14). A {@link Note} states something about a file; a {@code Data} entry is the file's text
 * itself, so another agent can use it without reading or parsing the file again. It lives under a lease (60 minutes
 * by default); the same content cached again renews it. While a session holds the file's {@link Reservation}, that
 * session's newest copy is the current one.
 *
 * @param repo     the repository, as the session's other records name it
 * @param path     the file's path in the repository, or for a derived entry with no file, its key
 * @param sha256   the SHA-256 of the content, in lowercase hex, before any redaction
 * @param kind     {@link #SOURCE} (as read, or before an edit), {@link #EDITED} (after an edit), or {@link #DERIVED}
 * @param summary  one line for a reader: what it is
 * @param size     the content's length in bytes
 * @param text     the content, when it fits inline (at most 16,384 characters); otherwise {@code null}
 * @param root     the content swarm root that holds the content when it does not fit inline; otherwise {@code null}
 * @param of       for a derived entry, the SHA-256 of what it derives from
 * @param redacted whether secret redaction changed the cached text, so it is not a byte-for-byte copy
 * @param session  the session that cached it
 */
public record Data(
        String repo,
        String path,
        String sha256,
        String kind,
        String summary,
        long size,
        String text,
        String root,
        String of,
        boolean redacted,
        String session) {

    /** A file as read, or as it was before an edit. */
    public static final String SOURCE = "source";
    /** A file after an edit. */
    public static final String EDITED = "edited";
    /** Something made from a file: a parse, a summary, test output. */
    public static final String DERIVED = "derived";

    /** Checks the bounds: one of text and root, a known kind, a hex digest. */
    public Data {
        Checks.shortText(repo, "repo");
        path = Checks.required(path, "path");
        Checks.shortText(path, "path");
        sha256 = Checks.required(sha256, "sha256");
        if (!sha256.matches("[0-9a-f]{64}")) {
            throw new IllegalArgumentException("sha256 must be 64 lowercase hex digits: " + sha256);
        }
        kind = Checks.required(kind, "kind");
        if (!kind.equals(SOURCE) && !kind.equals(EDITED) && !kind.equals(DERIVED)) {
            throw new IllegalArgumentException("kind must be source, edited, or derived: " + kind);
        }
        summary = Checks.required(summary, "summary");
        Checks.shortText(summary, "summary");
        if (size < 0) {
            throw new IllegalArgumentException("size must not be negative: " + size);
        }
        Checks.text(text, "text");
        Checks.shortText(root, "root");
        if ((text == null) == (root == null)) {
            throw new IllegalArgumentException("exactly one of text and root holds the content");
        }
        Checks.shortText(of, "of");
        session = Checks.required(session, "session");
    }
}
