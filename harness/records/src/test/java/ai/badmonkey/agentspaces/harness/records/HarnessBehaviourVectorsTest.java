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

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.SerializationFeature;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;
import org.junit.jupiter.api.Test;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

import static org.assertj.core.api.Assertions.assertThat;

/**
 * The shared behaviour vectors (agentspaces-pws.md PWS-H-06): what redaction and note ranking answer for
 * cases chosen to separate implementations (Unicode word boundaries, lower-casing, compound identifiers,
 * multi-line keys, text already redacted), computed by the Java reference ({@link Redaction},
 * {@link NoteRanking}) and read by the Rust resident's tests from {@code vectors/harness-behaviour.json}.
 * Regenerate on purpose with {@code -Dharness.vectors.write=true}.
 */
class HarnessBehaviourVectorsTest {

    private static final ObjectMapper JSON = new ObjectMapper().enable(SerializationFeature.INDENT_OUTPUT);

    static final List<String> EXTRA = List.of("ACME-[0-9]{4}");

    static final String PEM = "-----BEGIN RSA PRIVATE KEY-----\nMIIBOgIBAAJBAKj34GkxFhD90vcNLYLInFEX6Ppy1tPf9Cnzj4p4WGeKLs1Pt8Qu\n"
            + "KUpRKfFLfRYC9AIKjbJTWit+CqvjWYzvQwECAwEAAQ==\n-----END RSA PRIVATE KEY-----";

    static final String[][] REDACTION = {
        {"aws key", "deploy with AKIAABCDEFGHIJKLMNOP today"},
        {"aws key after a non-ASCII letter", "éAKIAABCDEFGHIJKLMNOP"},
        {"aws key after an ASCII letter", "xAKIAABCDEFGHIJKLMNOP"},
        {"aws key after a digit", "1AKIAABCDEFGHIJKLMNOP"},
        {"aws key after an underscore", "_AKIAABCDEFGHIJKLMNOP"},
        {"aws key before a non-ASCII letter", "AKIAABCDEFGHIJKLMNOPé"},
        {"anthropic key", "export ANTHROPIC=sk-ant-api03-abcdefghijklmnopqrstuvwxyz"},
        {"openai project key", "key sk-proj-ABCDEFGHIJKLMNOPQRSTUVWX0123"},
        {"github tokens", "ghp_abcdefghijklmnopqrstuvwxyz0123456789 and github_pat_ABCDEFGHIJKLMNOPQRSTUVWX"},
        {"slack token", "xoxb-1234567890-abcdef"},
        {"google key", "AIzaSyA-abcdefghijklmnopqrstuvwxyz12345"},
        {"jwt", "Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36P"},
        {"private key block", "before\n" + PEM + "\nafter"},
        {"password assignment keeps its name", "password = hunter2hunter2"},
        {"quoted and upper case", "PASSWORD: 'abcdefgh1' and Api-Key=\"zzzzzzzzzz\""},
        {"too short to be a secret", "secret=short1"},
        {"client secret and tokens", "client_secret: s3cr3tvalue access-token=tok123456789"},
        {"a value with non-ASCII letters", "secret=Ünïcödé-12345"},
        {"already redacted", "password = [REDACTED:secret] and AKIA[REDACTED:aws-access-key]"},
        {"two in one line", "AKIAABCDEFGHIJKLMNOP AKIAZYXWVUTSRQPONMLK"},
        {"a configured pattern", "ticket ACME-1234 closed"},
        {"a no-break space is not whitespace to Java", "password =\u00a0hunter2hunter2"},
        {"an em space after the name", "token:\u2003abcdefghij"},
        {"nothing to redact", "UploadTest is flaky in parallel; run it serially."},
        {"empty", ""},
    };

    static final List<String> EXPAND = List.of("UploadTest.java", "HTTPServer v2", "#tag", "src/auth/Login.java",
            "ÉtéCafé", "v2Beta3", "a--b", "日本語テスト", "plain words", "com.example.OrderRow#v1", "İstanbulCity");

    static final List<Note> NOTES = List.of(
            note("UploadTest is flaky in parallel", "It shares a counter; run it serially.", List.of("gotcha", "tests"), "src/test/UploadTest.java"),
            note("Customer order history", "OrderRow#v1 holds line items per customer.", List.of("data"), null),
            note("Deploy to 日本 region", "Use the ap-northeast-1 cluster; Café team owns it.", List.of("ops"), "deploy/japan.yml"),
            note("HTTPServer v2 migration", "Move handlers to the v2 router.", List.of("web"), "src/server/HTTPServer.java"),
            note("ΣΊΣΥΦΟΣ release notes", "İstanbul office ships the ΣΊΣΥΦΟΣ build.", List.of(), null),
            note("Legal contracts", "Summarizes PDF documents.", List.of("legal"), null));

    static final List<String> QUERIES = List.of("upload test parallel", "who holds customer order history?",
            "OrderRow#v1", "日本 deploy", "café", "HTTPServer", "σίσυφος", "istanbul", "nothing matches xyzzy", "");

    static Note note(String title, String text, List<String> tags, String path) {
        return new Note(null, title, text, tags, List.of(), null, path, null, null);
    }

    static ObjectNode document() {
        ObjectNode doc = JSON.createObjectNode();
        doc.put("format", "harness-behaviour/1");
        doc.put("note", "Generated by HarnessBehaviourVectorsTest in agentspaces-harness/records from the Java reference"
                + " (Redaction, NoteRanking); regenerate with -Dharness.vectors.write=true. Every implementation of the"
                + " resident must answer each case the same: redaction text and count exactly, expansions exactly,"
                + " ranked titles in order and scores within 1e-9. Notes are given newest first; ties keep that order.");
        ObjectNode redaction = doc.putObject("redaction");
        ArrayNode extra = redaction.putArray("extra");
        EXTRA.forEach(extra::add);
        ArrayNode cases = redaction.putArray("cases");
        Redaction redactor = new Redaction(EXTRA);
        for (String[] c : REDACTION) {
            Redaction.Result result = redactor.redact(c[1]);
            cases.addObject().put("name", c[0]).put("text", c[1]).put("expected", result.text()).put("count", result.count());
        }
        ArrayNode expand = doc.putArray("expand");
        for (String text : EXPAND) {
            expand.addObject().put("text", text).put("expected", NoteRanking.expand(text));
        }
        ObjectNode ranking = doc.putObject("ranking");
        ArrayNode notes = ranking.putArray("notes");
        for (Note n : NOTES) {
            ObjectNode row = notes.addObject().put("title", n.title()).put("text", n.text()).put("path", n.path());
            ArrayNode tags = row.putArray("tags");
            n.tags().forEach(tags::add);
        }
        ArrayNode queries = ranking.putArray("queries");
        for (String query : QUERIES) {
            ObjectNode row = queries.addObject().put("query", query);
            ArrayNode hits = row.putArray("hits");
            for (NoteRanking.Hit hit : NoteRanking.rank(query, NOTES)) {
                hits.addObject().put("title", hit.note().title()).put("score", hit.score());
            }
        }
        return doc;
    }

    @Test
    void theCommittedBehaviourVectorsMatchTheReference() throws IOException {
        Path file = Path.of(System.getProperty("harness.behaviour", "../vectors/harness-behaviour.json"));
        String generated = JSON.writeValueAsString(document()) + "\n";
        if (Boolean.getBoolean("harness.vectors.write")) {
            Files.createDirectories(file.toAbsolutePath().getParent());
            Files.writeString(file, generated, StandardCharsets.UTF_8);
        }
        assertThat(file).as("run once with -Dharness.vectors.write=true to create it").exists();
        JsonNode committed = JSON.readTree(Files.readString(file, StandardCharsets.UTF_8));
        assertThat(committed).isEqualTo(JSON.readTree(generated));
    }

    @Test
    void theCasesCoverEveryBuiltInRuleAndTheReferenceIsSane() {
        Redaction redactor = new Redaction(EXTRA);
        assertThat(redactor.redact("password = hunter2hunter2").text()).isEqualTo("password = [REDACTED:secret]");
        assertThat(redactor.redact("password = [REDACTED:secret]").count()).as("never redacted twice").isZero();
        String all = String.join("\n", java.util.Arrays.stream(REDACTION).map(c -> redactor.redact(c[1]).text()).toList());
        for (Redaction.Rule rule : Redaction.BUILT_IN) {
            assertThat(all).as(rule.kind()).contains("[REDACTED:" + rule.kind() + "]");
        }
        assertThat(all).contains("[REDACTED:configured]");
        assertThat(NoteRanking.rank("upload test parallel", NOTES).getFirst().note().title())
                .isEqualTo("UploadTest is flaky in parallel");
    }
}
