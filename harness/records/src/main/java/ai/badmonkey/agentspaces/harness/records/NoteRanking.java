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

import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * How notes are ranked by meaning (agentspaces-harness.md D5): the reference the Rust resident matches
 * through {@code vectors/harness-behaviour.json} (agentspaces-pws.md PWS-H-06). A note's text (title,
 * text, tags, path) and the query are expanded with the parts of their compound identifiers, embedded by
 * the starter's model-free hashing embedder (each lower-cased token adds plus or minus one to the bucket
 * its {@code String.hashCode} names, 256 buckets, normalized), and compared by cosine; a note scoring 0 is
 * left out, and ties go to the newer note. Moved here from the retired Java daemon's {@code NoteIndex},
 * unchanged.
 */
public final class NoteRanking {

    /** The embedding's dimensions, the starter's {@code HashingEmbedder.DEFAULT_DIMENSIONS}. */
    public static final int DIMENSIONS = 256;

    private static final Pattern TOKEN = Pattern.compile("[\\p{L}\\p{N}#/._-]+");
    private static final Pattern PART = Pattern.compile(
            "(?<=\\p{Ll})(?=\\p{Lu})|(?<=\\p{Lu})(?=\\p{Lu}\\p{Ll})|(?<=\\p{L})(?=\\p{N})|(?<=\\p{N})(?=\\p{L})|[#/._-]+");

    /**
     * A ranked note.
     *
     * @param note  the note
     * @param score its cosine with the query, above 0
     */
    public record Hit(Note note, double score) {
    }

    private NoteRanking() {
    }

    /**
     * The text with the parts of each compound identifier added after it: {@code UploadTest} adds
     * {@code Upload Test}, {@code src/auth/Login.java} adds {@code src auth Login java}.
     *
     * @param text the text
     * @return the expanded text
     */
    public static String expand(String text) {
        StringBuilder extra = new StringBuilder();
        Matcher tokens = TOKEN.matcher(text);
        while (tokens.find()) {
            String[] parts = PART.split(tokens.group());
            if (parts.length > 1) {
                for (String part : parts) {
                    if (!part.isEmpty()) {
                        extra.append(' ').append(part);
                    }
                }
            }
        }
        return extra.isEmpty() ? text : text + "\n" + extra;
    }

    /**
     * The hashing embedding of a text (the starter's {@code HashingEmbedder}).
     *
     * @param text the text, or null
     * @return the normalized vector, all zeros for no tokens
     */
    public static double[] embed(String text) {
        double[] vector = new double[DIMENSIONS];
        if (text == null) {
            return vector;
        }
        for (String token : text.toLowerCase(Locale.ROOT).split("[^\\p{L}\\p{N}#/.-]+")) {
            if (token.isEmpty()) {
                continue;
            }
            int hash = token.hashCode();
            int bucket = Math.floorMod(hash, DIMENSIONS);
            vector[bucket] += ((hash >>> 31) & 1) == 0 ? 1.0 : -1.0;
        }
        double norm = 0;
        for (double v : vector) {
            norm += v * v;
        }
        if (norm > 0) {
            norm = Math.sqrt(norm);
            for (int i = 0; i < vector.length; i++) {
                vector[i] /= norm;
            }
        }
        return vector;
    }

    /**
     * The cosine of two vectors, 0 for different lengths or a zero vector.
     *
     * @param a one vector
     * @param b another
     * @return the cosine
     */
    public static double cosine(double[] a, double[] b) {
        if (a.length != b.length) {
            return 0;
        }
        double dot = 0;
        double na = 0;
        double nb = 0;
        for (int i = 0; i < a.length; i++) {
            dot += a[i] * b[i];
            na += a[i] * a[i];
            nb += b[i] * b[i];
        }
        return na == 0 || nb == 0 ? 0 : dot / Math.sqrt(na * nb);
    }

    /**
     * The text a note is ranked by: its title, text, tags, and path, expanded.
     *
     * @param note the note
     * @return the text
     */
    public static String textOf(Note note) {
        return expand(note.title() + "\n" + (note.text() == null ? "" : note.text()) + "\n"
                + String.join(" ", note.tags()) + "\n" + (note.path() == null ? "" : note.path()));
    }

    /**
     * Ranks notes against a query, best first; notes scoring 0 are left out and ties keep the order given
     * (newest first, as the resident passes them).
     *
     * @param query the query
     * @param notes the notes, newest first
     * @return the hits
     */
    public static List<Hit> rank(String query, List<Note> notes) {
        double[] q = embed(expand(query));
        List<Hit> hits = new ArrayList<>();
        for (Note note : notes) {
            double score = cosine(q, embed(textOf(note)));
            if (score > 0) {
                hits.add(new Hit(note, score));
            }
        }
        hits.sort(Comparator.comparingDouble(Hit::score).reversed());
        return hits;
    }
}
