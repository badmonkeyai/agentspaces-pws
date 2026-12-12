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

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * The harness attributes of an artifact (agentspaces-harness.md D11). An artifact is the content
 * swarm's {@code Manifest}; these keys in its {@code attrs} say which task and session it belongs
 * to and what kind of evidence it is, so any member's {@code Content.search} finds harness
 * artifacts without knowing the harness records.
 */
public final class ArtifactAttrs {

    /** The task the artifact belongs to. */
    public static final String TASK = "harness.task";

    /** The session that published it. */
    public static final String SESSION = "harness.session";

    /** What it is: one of {@link #KINDS}. */
    public static final String KIND = "harness.kind";

    /** The repository it comes from. */
    public static final String REPO = "harness.repo";

    /** A diff. */
    public static final String DIFF = "diff";

    /** A test or build log. */
    public static final String LOG = "log";

    /** A build output. */
    public static final String BUILD = "build";

    /** A dataset or other input. */
    public static final String DATA = "data";

    /** A session transcript. */
    public static final String TRANSCRIPT = "transcript";

    /** Anything else. */
    public static final String OTHER = "other";

    /** The kinds an artifact may name. */
    public static final List<String> KINDS = List.of(DIFF, LOG, BUILD, DATA, TRANSCRIPT, OTHER);

    private ArtifactAttrs() {
    }

    /**
     * The attributes for an artifact, leaving out the absent ones.
     *
     * @param task    the task, or null
     * @param session the session, or null
     * @param kind    one of {@link #KINDS}, or null
     * @param repo    the repository, or null
     * @return the attributes, in key order
     * @throws IllegalArgumentException when {@code kind} is not one of {@link #KINDS}
     */
    public static Map<String, String> of(String task, String session, String kind, String repo) {
        if (kind != null && !KINDS.contains(kind)) {
            throw new IllegalArgumentException("kind must be one of " + KINDS + ": " + kind);
        }
        Map<String, String> attrs = new LinkedHashMap<>();
        put(attrs, KIND, kind);
        put(attrs, REPO, repo);
        put(attrs, TASK, task);
        put(attrs, SESSION, session);
        return attrs;
    }

    private static void put(Map<String, String> attrs, String key, String value) {
        if (value != null) {
            Checks.shortText(value, key);
            attrs.put(key, value);
        }
    }
}
