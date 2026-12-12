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

import ai.badmonkey.agentspaces.api.ad.GroupAdvertisement.MembershipPolicy;

import java.util.Locale;

/**
 * Who may join a group (agentspaces-pws.md section 3.5): fixed in the group's signed founding.
 */
enum Admission {
    /** Anyone who reaches a seed. */
    OPEN(MembershipPolicy.OPEN),
    /** Holders of an invite key, approved peers, and the developer's own clients. */
    INVITE(MembershipPolicy.INVITE);

    private final MembershipPolicy policy;

    Admission(MembershipPolicy policy) {
        this.policy = policy;
    }

    MembershipPolicy policy() {
        return policy;
    }

    String word() {
        return name().toLowerCase(Locale.ROOT);
    }

    static Admission of(MembershipPolicy policy) {
        return policy == MembershipPolicy.INVITE ? INVITE : OPEN;
    }

    static Admission parse(String word) {
        String value = word == null ? "open" : word.strip().toLowerCase(Locale.ROOT);
        return switch (value) {
            case "open" -> OPEN;
            case "invite" -> INVITE;
            default -> throw new IllegalArgumentException("admission must be open or invite, not '" + word + "'");
        };
    }
}
