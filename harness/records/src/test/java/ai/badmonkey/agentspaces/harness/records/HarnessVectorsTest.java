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

import ai.badmonkey.agentspaces.agent.content.Manifest;
import ai.badmonkey.agentspaces.common.codec.CborCodec;
import ai.badmonkey.agentspaces.common.id.PeerId;
import ai.badmonkey.agentspaces.content.ContentRoots;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.SerializationFeature;
import org.junit.jupiter.api.Test;

import java.io.IOException;
import java.lang.reflect.RecordComponent;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import static org.assertj.core.api.Assertions.assertThat;

/**
 * The golden vectors of phase 0.1 (agentspaces-harness.md §11): each harness record, a full and a
 * minimal instance, encoded with the wire codec, and a content manifest carrying the harness
 * artifact attributes. The TypeScript and Python mirrors read the same file
 * ({@code vectors/harness-golden.json}) and must decode and re-encode every vector to these bytes.
 *
 * <p>Regenerate after a deliberate record change with {@code -Dharness.vectors.write=true}.
 */
class HarnessVectorsTest {

    private static final CborCodec CODEC = CborCodec.defaultCodec();
    private static final HarnessSchemas SCHEMAS = new HarnessSchemas();
    private static final ObjectMapper JSON = new ObjectMapper().enable(SerializationFeature.INDENT_OUTPUT);
    private static final String UNICODE = "café → 日本 🚀";

    static List<Map.Entry<String, Record>> samples() {
        List<Map.Entry<String, Record>> samples = new ArrayList<>();
        samples.add(Map.entry("note_full", new Note("auth-decision", "Use OAuth2 device flow",
                "We chose the device flow for the CLI. " + UNICODE, List.of("decision", "auth"),
                List.of("bafkreihdwdcefgh4dqkjv67uzcmw7ojee6xedzdetojuzjevtenxquvyku", "https://example.org/rfc"),
                "git@github.com:acme/app.git", "src/auth/Login.java", "6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d",
                "claude-code")));
        samples.add(Map.entry("note_min", new Note(null, "t", null, List.of(), List.of(), null, null, null, null)));
        samples.add(Map.entry("task_full", new Task("Add retry to the uploader", "Retry 5xx with backoff. " + UNICODE,
                List.of("implement", "test"), "codex", "git@github.com:acme/app.git", "main", "mvn -q test",
                List.of("bafkreihdwdcefgh4dqkjv67uzcmw7ojee6xedzdetojuzjevtenxquvyku"), "task-parent-1")));
        samples.add(Map.entry("task_min", new Task("t", null, List.of(), null, null, null, null, List.of(), null)));
        samples.add(Map.entry("progress_full", new Progress("task-1", "tests written", 40,
                List.of("bafkreihdwdcefgh4dqkjv67uzcmw7ojee6xedzdetojuzjevtenxquvyku"))));
        samples.add(Map.entry("progress_min", new Progress("task-1", null, -1, List.of())));
        samples.add(Map.entry("result_full", new Result("task-1", Result.COMPLETED, "Retry added. " + UNICODE,
                List.of("bafkreihdwdcefgh4dqkjv67uzcmw7ojee6xedzdetojuzjevtenxquvyku"), List.of("9fceb02d0ae598e95dc970b74767f19372d61af8"),
                "42 passed", "accepted")));
        samples.add(Map.entry("result_min", new Result("task-1", Result.FAILED, null, List.of(), List.of(), null, null)));
        samples.add(Map.entry("reservation_full", new Reservation("file:src/auth/Login.java", "refactor",
                "6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d")));
        samples.add(Map.entry("reservation_min", new Reservation("env:staging", null, "thr_123")));
        samples.add(Map.entry("presence_full", new Presence("claude-code", "6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d",
                "devbox", "/home/dev/app", "git@github.com:acme/app.git", List.of("review", "implement"),
                1_763_510_400_000L, "9fceb02d0ae598e95dc970b74767f19372d61af8", List.of("live/s/plan"))));
        samples.add(Map.entry("presence_min", new Presence("codex", "thr_123", null, null, null, List.of(), 0, null,
                List.of())));
        samples.add(Map.entry("checkpoint_full", new Checkpoint("thr_123", "Halfway through the retry. " + UNICODE,
                List.of("task-1"), List.of("src/Upload.java", "src/UploadTest.java"),
                "bafkreihdwdcefgh4dqkjv67uzcmw7ojee6xedzdetojuzjevtenxquvyku", null)));
        samples.add(Map.entry("checkpoint_min", new Checkpoint("thr_123", null, List.of(), List.of(), null, null)));
        samples.add(Map.entry("activity_plan", new Activity("thr_123", "codex", "git@github.com:acme/app.git",
                Activity.PLAN, "## Retry the uploader\n" + UNICODE, List.of("completed: Write tests",
                "in_progress: Add backoff"), List.of(), "turn-7", 1_763_510_400_000L)));
        samples.add(Map.entry("activity_edit", new Activity("6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d", "claude-code",
                null, Activity.EDIT, "edit +3/-1", List.of(), List.of("src/Upload.java"), null, 1_763_510_400_001L)));
        samples.add(Map.entry("spaceinfo_full", new SpaceInfo("team-upload-retry", "The upload retry work. " + UNICODE,
                "git@github.com:acme/app.git", List.of(SpaceInfo.TASKS, SpaceInfo.NOTES))));
        samples.add(Map.entry("spaceinfo_min", new SpaceInfo("team-x", "p", null, List.of())));
        samples.add(Map.entry("data_inline", new Data("git@github.com:acme/app.git", "src/upload.py",
                "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08", Data.EDITED,
                "edited src/upload.py, 3 lines", 25, "def upload():\n    " + UNICODE + "\n", null, null, false,
                "6f1c2a9e-0b3d-4c55-9a77-1e2f3a4b5c6d")));
        samples.add(Map.entry("data_swarm", new Data(null, "parse:src/upload.py",
                "2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae", Data.DERIVED,
                "the call graph of src/upload.py", 120_000, null, "bafkreifjjygv5f6o6rzv67d6oe5nonrdfcscx3m5x5bvv6qomyy5pfgl6m",
                "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08", true, "thr_123")));
        samples.add(Map.entry("bid_full", new Bid("k-7f3a", 45, 80, "Add the retry in Upload.java with a test. " + UNICODE,
                "codex", "thr_123")));
        samples.add(Map.entry("bid_min", new Bid("k-7f3a", 1, 0, null, null, "s")));
        samples.add(Map.entry("metric_full", new Metric("reads.space_search", "harness-codex-3f2a91c0", "2026-12-30",
                5_000_000_000L, "calls")));
        samples.add(Map.entry("metric_min", new Metric("m", "s", "2026-01-01", 0, null)));
        samples.add(Map.entry("response_full", new Response("0f3c9a2e-1b7d-4e55-9a10-2c3d4e5f6a7b", "Add retry to the uploader",
                Response.VERIFIED, "Retries 5xx three times with backoff. " + UNICODE, List.of("bafkreiartifact"),
                List.of("abc1234"), "harness-codex-3f2a91c0", "codex", "harness-claude-code-6f1c2a9e", "Checked the backoff.",
                "7c1e4b2a-0d3f-4a6b-8e9c-1f2a3b4c5d6e")));
        samples.add(Map.entry("response_min", new Response("r", "t", Response.FAILED, null, List.of(), List.of(), "a", null,
                null, null, null)));
        samples.add(Map.entry("order_full", new Order("0f3c9a2e-1b7d-4e55-9a10-2c3d4e5f6a7b", Order.EXTEND, "owner",
                "Nobody bid yet. " + UNICODE, 30)));
        samples.add(Map.entry("order_min", new Order("r", Order.CANCEL, "f", null, 0)));
        samples.add(Map.entry("order_session", new Order("antigravity-73dbc121", Order.NUDGE, "owner",
                "Carry on with prefs-peer. " + UNICODE, 0, "antigravity-73dbc121")));
        samples.add(Map.entry("status_full", new Status("harness-codex-3f2a91c0", "codex", "thr_123",
                "8d2f4c1a-6b3e-4f70-9a21-3c4d5e6f7a8b", "0f3c9a2e-1b7d-4e55-9a10-2c3d4e5f6a7b", 3, Status.BLOCKED,
                "Adding the retry to Upload.java. " + UNICODE, "Run the uploader tests", List.of("waits on step 2's schema"))));
        samples.add(Map.entry("status_min", new Status("a", "h", null, null, null, 0, Status.IDLE, null, null, List.of())));
        samples.add(Map.entry("mission_full", new Mission("PWS SFS Planner", "docs/systems-engineering/srad/developer-tools/pws-sfs-planner.md",
                "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08", 2, Mission.RUNNING,
                "0f3c9a2e-1b7d-4e55-9a10-2c3d4e5f6a7b", "owner", true, 4, "Phases 0 to 2; gate at step 5. " + UNICODE)));
        samples.add(Map.entry("mission_min", new Mission("t", "s", null, 0, Mission.DRAFTING, null, "o", false, 0, null)));
        samples.add(Map.entry("deviation_full", new Deviation("8d2f4c1a-6b3e-4f70-9a21-3c4d5e6f7a8b", 3,
                "0f3c9a2e-1b7d-4e55-9a10-2c3d4e5f6a7b", Deviation.NEW_WORK, "The uploader needs a backoff setting. " + UNICODE,
                "Add step: a backoff property with a test", "harness-codex-3f2a91c0", Deviation.PLANNED, 3, "Accepted by the owner")));
        samples.add(Map.entry("deviation_min", new Deviation("m", 0, null, Deviation.DEFECT, "n", null, "b", Deviation.OPEN, 0, null)));
        return samples;
    }

    /** The manifest of a fixed 100 KiB artifact in 64 KiB pieces, with every harness attribute. */
    static Manifest manifest() {
        byte[] bytes = new byte[100 * 1024];
        for (int i = 0; i < bytes.length; i++) {
            bytes[i] = (byte) (i * 31 + 7);
        }
        int pieceSize = Manifest.MIN_PIECE_SIZE;
        ContentRoots.Hashed hashed = ContentRoots.hash(bytes, pieceSize);
        byte[] key = new byte[32];
        for (int i = 0; i < key.length; i++) {
            key[i] = (byte) (i + 1);
        }
        return new Manifest(Manifest.VERSION, hashed.root(), hashed.size(), pieceSize, hashed.pieces(pieceSize),
                hashed.table(), null, null, "build.log", "text/plain", Manifest.SEALING_NONE, null,
                Manifest.HASHING_PLAIN, PeerId.fromPublicKey(key), 1_763_510_400_000L,
                ArtifactAttrs.of("task-1", "thr_123", ArtifactAttrs.LOG, "git@github.com:acme/app.git"));
    }

    static Map<String, Object> document() {
        HexFormat hex = HexFormat.of();
        List<Object> records = new ArrayList<>();
        for (Map.Entry<String, Record> sample : samples()) {
            Record value = sample.getValue();
            Map<String, Object> vector = new LinkedHashMap<>();
            vector.put("name", sample.getKey());
            vector.put("record", value.getClass().getSimpleName());
            vector.put("schema", SCHEMAS.schemaNameOf(value.getClass()));
            vector.put("cbor", hex.formatHex(CODEC.toBytes(value)));
            vector.put("value", view(value));
            records.add(vector);
        }
        Manifest manifest = manifest();
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("name", "manifest_harness_attrs");
        m.put("schema", SCHEMAS.register(Manifest.class));
        m.put("cbor", hex.formatHex(CODEC.toBytes(manifest)));
        m.put("root", manifest.root());
        m.put("attrs", manifest.attrs() == null ? Map.of() : new java.util.TreeMap<>(manifest.attrs()));
        Map<String, Object> doc = new LinkedHashMap<>();
        doc.put("format", "harness-golden/1");
        doc.put("note", "Generated by HarnessVectorsTest in agentspaces-harness/records; regenerate with"
                + " -Dharness.vectors.write=true. Every mirror decodes each cbor to value and re-encodes value"
                + " to cbor.");
        doc.put("records", records);
        doc.put("manifest", m);
        return doc;
    }

    private static Map<String, Object> view(Record value) {
        Map<String, Object> view = new LinkedHashMap<>();
        for (RecordComponent component : value.getClass().getRecordComponents()) {
            try {
                view.put(component.getName(), component.getAccessor().invoke(value));
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException(e);
            }
        }
        return view;
    }

    /** Every vector decodes back to its record, so the bytes are the wire codec's own. */
    @Test
    void everyVectorRoundTripsThroughTheWireCodec() {
        for (Map.Entry<String, Record> sample : samples()) {
            byte[] bytes = CODEC.toBytes(sample.getValue());
            assertThat(CODEC.fromBytes(bytes, sample.getValue().getClass()))
                    .as(sample.getKey()).isEqualTo(sample.getValue());
        }
        Manifest manifest = manifest();
        assertThat(manifest.violation()).isEmpty();
        assertThat(manifest.attrs()).containsEntry(ArtifactAttrs.TASK, "task-1")
                .containsEntry(ArtifactAttrs.KIND, ArtifactAttrs.LOG);
    }

    /**
     * The committed vectors equal what the records encode to today. A difference means a record's
     * wire form changed: either a mistake, or a deliberate change that needs a new version name
     * and regenerated vectors.
     */
    @Test
    void theCommittedVectorsMatchTheRecords() throws IOException {
        Path file = Path.of(System.getProperty("harness.vectors", "../vectors/harness-golden.json"));
        String generated = JSON.writeValueAsString(document()) + "\n";
        if (Boolean.getBoolean("harness.vectors.write")) {
            Files.createDirectories(file.toAbsolutePath().getParent());
            Files.writeString(file, generated, StandardCharsets.UTF_8);
        }
        assertThat(file).as("run once with -Dharness.vectors.write=true to create it").exists();
        JsonNode committed = JSON.readTree(Files.readString(file, StandardCharsets.UTF_8));
        assertThat(committed).isEqualTo(JSON.readTree(generated));
    }
}
