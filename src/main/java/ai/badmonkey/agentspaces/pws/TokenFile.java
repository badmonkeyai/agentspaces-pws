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

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.SecureRandom;
import java.util.Base64;

/**
 * The install token the web UI and the API require (agentspaces-pws.md PWS-Q-SEC-02): 32 random
 * bytes, base64url, in an owner-only file under the PWS's directory, written on first start.
 */
final class TokenFile {

    private TokenFile() {
    }

    static String loadOrCreate(Path file) {
        try {
            if (!Files.exists(file)) {
                byte[] random = new byte[32];
                new SecureRandom().nextBytes(random);
                OwnerFiles.write(file, Base64.getUrlEncoder().withoutPadding().encodeToString(random) + "\n");
            }
            String token = Files.readString(file, StandardCharsets.UTF_8).strip();
            if (token.length() < 32) {
                throw new IllegalStateException("the token at " + file + " is shorter than 32 characters;"
                        + " delete it and start the PWS again to make a new one");
            }
            return token;
        } catch (IOException e) {
            throw new UncheckedIOException("cannot read the token at " + file, e);
        }
    }
}
