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
package ai.badmonkey.agentspaces.pws;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Instant;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;
import java.util.Optional;

/**
 * The invite keys the PWS minted (agentspaces-pws.md PWS-N-04, PWS-N-05, PWS-N-09), in
 * {@code invites.json}, owner-only: each key's own secret, its delegation, label, expiry, and whether
 * it is revoked. The PWS keeps the secrets so it can show a key again and write the local invites.
 */
final class Invites {

    static final String FILE = "invites.json";
    static final String LOCAL_LABEL = "this machine";
    private static final ObjectMapper JSON = new ObjectMapper();

    /**
     * One key.
     *
     * @param code       the lookup code, the key's id
     * @param group      the group's name here
     * @param groupId    its {@code aspace://} id
     * @param label      what the developer called it
     * @param created    when it was minted
     * @param notAfter   when its delegation expires
     * @param secretHex  the 16 secret bytes
     * @param delegation the founder-signed delegation, base64
     * @param revoked    whether the developer revoked it
     * @param local      whether it is the local invite for this machine's clients
     */
    record Invite(String code, String group, String groupId, String label, Instant created, Instant notAfter,
                  String secretHex, String delegation, boolean revoked, boolean local) {

        InviteKeys.Secret secret() {
            return InviteKeys.derive(HexFormat.of().parseHex(secretHex));
        }

        boolean live(Instant now) {
            return !revoked && now.isBefore(notAfter);
        }
    }

    private final Path file;

    Invites(Path dir) {
        this.file = dir.resolve(FILE);
    }

    synchronized List<Invite> all() {
        if (!Files.exists(file)) {
            return List.of();
        }
        try {
            List<Invite> out = new ArrayList<>();
            for (JsonNode n : JSON.readTree(file.toFile()).path("invites")) {
                out.add(new Invite(n.path("code").asText(), n.path("group").asText(), n.path("groupId").asText(),
                        n.path("label").asText(), Instant.parse(n.path("created").asText()),
                        Instant.parse(n.path("notAfter").asText()), n.path("secret").asText(),
                        n.path("delegation").asText(), n.path("revoked").asBoolean(), n.path("local").asBoolean()));
            }
            return out;
        } catch (IOException e) {
            throw new UncheckedIOException("cannot read " + file, e);
        }
    }

    synchronized void add(Invite invite) {
        List<Invite> all = new ArrayList<>(all());
        all.add(invite);
        save(all);
    }

    synchronized Optional<Invite> revoke(String code) {
        List<Invite> all = new ArrayList<>(all());
        for (int i = 0; i < all.size(); i++) {
            Invite x = all.get(i);
            if (x.code().equals(code) && !x.revoked()) {
                Invite revoked = new Invite(x.code(), x.group(), x.groupId(), x.label(), x.created(), x.notAfter(),
                        x.secretHex(), x.delegation(), true, x.local());
                all.set(i, revoked);
                save(all);
                return Optional.of(revoked);
            }
        }
        return Optional.empty();
    }

    Optional<Invite> byCode(String code) {
        return all().stream().filter(i -> i.code().equalsIgnoreCase(code)).findFirst();
    }

    private void save(List<Invite> all) {
        ObjectNode root = JSON.createObjectNode();
        ArrayNode list = root.putArray("invites");
        for (Invite i : all) {
            list.addObject().put("code", i.code()).put("group", i.group()).put("groupId", i.groupId())
                    .put("label", i.label()).put("created", i.created().toString())
                    .put("notAfter", i.notAfter().toString()).put("secret", i.secretHex())
                    .put("delegation", i.delegation()).put("revoked", i.revoked()).put("local", i.local());
        }
        OwnerFiles.write(file, root.toPrettyString() + "\n");
    }
}
