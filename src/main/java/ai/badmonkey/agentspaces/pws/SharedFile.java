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

/**
 * The file-share convention's notice, written into the space a file is shared
 * to so that space's readers see it arrive. Its wire name is the Groovy console's,
 * {@value PwsSchemas#SHARED_FILE}, which Desktop and the Rust peer read too.
 *
 * @param location  always {@code file-share}
 * @param key       {@code <space>/<path>} in the map
 * @param name      the file's name
 * @param root      the blob's root CID
 * @param size      its size in bytes
 * @param mediaType its media type
 * @param sharedAt  when it was shared, epoch milliseconds
 */
public record SharedFile(String location, String key, String name, String root, long size, String mediaType,
                         long sharedAt) {
}
