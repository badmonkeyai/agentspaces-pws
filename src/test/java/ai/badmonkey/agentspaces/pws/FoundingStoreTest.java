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

import ai.badmonkey.agentspaces.identity.FileKeystore;
import ai.badmonkey.agentspaces.identity.PeerIdentity;
import ai.badmonkey.agentspaces.peering.node.GroupFounding;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.PosixFilePermissions;
import java.time.Instant;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

class FoundingStoreTest {

    @TempDir
    Path dir;

    @Test
    void theHomeGroupIsFoundedOnceSignedByThePeerAndKeepsItsId() throws Exception {
        PeerIdentity peer = FileKeystore.loadOrCreate(dir.resolve("keys"));
        FoundingStore store = new FoundingStore(dir.resolve("groups"));

        FoundingStore.Founded home = store.home(peer, Admission.OPEN, Instant.parse("2026-11-25T12:00:00Z"));
        FoundingStore.Founded again = new FoundingStore(dir.resolve("groups"))
                .home(peer, Admission.INVITE, Instant.parse("2026-11-26T12:00:00Z"));

        assertThat(GroupFounding.verify(home.founding())).isTrue();
        assertThat(home.founding().advertisement().issuer()).isEqualTo(peer.peerId());
        assertThat(home.admission()).isEqualTo(Admission.OPEN);
        assertThat(again.id()).as("a second start reads the founding; it never re-founds").isEqualTo(home.id());
        assertThat(again.admission()).isEqualTo(Admission.OPEN);
        Path file = dir.resolve("groups/home.founding");
        assertThat(PosixFilePermissions.toString(Files.getPosixFilePermissions(file))).isEqualTo("rw-------");
    }

    @Test
    void aGroupCarriesItsAdmissionAndTheHomeGroupListsFirst() {
        PeerIdentity peer = FileKeystore.loadOrCreate(dir.resolve("keys"));
        FoundingStore store = new FoundingStore(dir.resolve("groups"));
        Instant now = Instant.parse("2026-11-25T12:00:00Z");
        store.found(peer, "alpha", Admission.INVITE, now);
        store.home(peer, Admission.OPEN, now);

        assertThat(store.all()).extracting(FoundingStore.Founded::name).containsExactly("home", "alpha");
        assertThat(store.read("alpha").orElseThrow().admission()).isEqualTo(Admission.INVITE);
        assertThat(store.read("alpha").orElseThrow().id()).startsWith("aspace://").isNotEqualTo(store.read("home")
                .orElseThrow().id());
    }

    @Test
    void aBadNameADuplicateAndATamperedFoundingAreRefused() throws Exception {
        PeerIdentity peer = FileKeystore.loadOrCreate(dir.resolve("keys"));
        FoundingStore store = new FoundingStore(dir.resolve("groups"));
        Instant now = Instant.now();
        store.found(peer, "alpha", Admission.OPEN, now);

        assertThatThrownBy(() -> store.found(peer, "Alpha!", Admission.OPEN, now))
                .isInstanceOf(IllegalArgumentException.class).hasMessageContaining("lowercase");
        assertThatThrownBy(() -> store.found(peer, "alpha", Admission.OPEN, now))
                .isInstanceOf(IllegalStateException.class).hasMessageContaining("already founded");

        FoundingStore.Founded other = new FoundingStore(dir.resolve("other"))
                .found(FileKeystore.loadOrCreate(dir.resolve("other-keys")), "alpha", Admission.OPEN, now);
        byte[] bytes = java.util.Base64.getDecoder().decode(other.encoded());
        bytes[bytes.length - 1] ^= 1; // the signature's last byte
        Files.writeString(dir.resolve("groups/alpha.founding"), java.util.Base64.getEncoder().encodeToString(bytes));
        assertThatThrownBy(() -> store.read("alpha")).isInstanceOf(IllegalStateException.class)
                .hasMessageContaining("alpha");
    }
}
