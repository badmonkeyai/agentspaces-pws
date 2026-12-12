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

import ai.badmonkey.agentspaces.common.codec.CborCodec;
import ai.badmonkey.agentspaces.common.crypto.Ed25519;
import ai.badmonkey.agentspaces.common.id.GroupId;
import ai.badmonkey.agentspaces.identity.PeerIdentity;
import ai.badmonkey.agentspaces.peering.node.JoinCredentials;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.Test;

import java.time.Instant;
import java.util.HexFormat;

import static org.assertj.core.api.Assertions.assertThat;

/** The invite key derivation against the golden vector the Rust, TypeScript, and Python clients pass. */
class InviteKeysTest {

    @Test
    void theDerivationAndTheDelegationMatchTheGoldenVectorByteForByte() throws Exception {
        JsonNode g = new ObjectMapper().readTree(getClass().getResourceAsStream("/social-golden.json"));
        HexFormat hex = HexFormat.of();
        InviteKeys.Secret secret = InviteKeys.derive(hex.parseHex(g.path("secret_hex").asText()));

        assertThat(g.path("hkdf_salt").asText()).isEqualTo(InviteKeys.SALT);
        assertThat(secret.code()).isEqualTo(g.path("code").asText());
        assertThat(hex.formatHex(secret.inviteSeed())).isEqualTo(g.path("invite_private_seed_hex").asText());
        assertThat(hex.formatHex(secret.invitePublic())).isEqualTo(g.path("invite_public_key_hex").asText());
        assertThat(hex.formatHex(secret.contentKey())).isEqualTo(g.path("content_key_hex").asText());

        PeerIdentity founder = PeerIdentity.of(Ed25519.fromSeed(hex.parseHex(g.path("founder_seed_hex").asText())));
        PeerIdentity candidate = PeerIdentity.of(Ed25519.fromSeed(hex.parseHex(g.path("candidate_seed_hex").asText())));
        assertThat(founder.peerId().value()).isEqualTo(g.path("founder_peer_id").asText());
        String delegation = JoinCredentials.delegate(founder, GroupId.of(g.path("group_id").asText()),
                secret.invitePublic(), Instant.parse(g.path("delegation_not_after").asText()),
                g.path("delegation_label").asText());
        assertThat(delegation).isEqualTo(g.path("delegation_base64").asText());
        String credential = JoinCredentials.issueDelegated(delegation, secret.inviteKey().getPrivate(),
                candidate.peerId());
        assertThat(credential).isEqualTo(g.path("credential").asText());

        String key = InviteKeys.compact(secret, delegation, "192.168.1.20:7670");
        assertThat(key).startsWith("aspace-inv1-" + g.path("code").asText() + "-")
                .endsWith("@192.168.1.20:7670");
        assertThat(InviteKeys.base32(new byte[] {0, 1, 2})).isEqualTo("000G4");
        assertThat(InviteKeys.verificationCode(secret.invitePublic())).matches("[0-9A-Z]{3}-[0-9A-Z]{3}");
        assertThat(CborCodec.defaultCodec()).isNotNull();
    }
}
