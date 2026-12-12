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
/**
 * The harness records of {@code agentspaces-harness.md} D4: plain records that a
 * {@link ai.badmonkey.agentspaces.harness.records.HarnessSchemas} registry names
 * {@code aspace:harness/<Name>@1}, so peers in every language read and
 * write the same entries. Every field is a string, a whole number, or a list of
 * strings, and every list is written as a list (never null), so an implementation in
 * another language re-encodes each record to the bytes Java wrote.
 *
 * <p>An artifact is not one of these records: it is the content swarm's
 * {@code Manifest}, carrying the {@link ai.badmonkey.agentspaces.harness.records.ArtifactAttrs}
 * attributes (D11).
 */
package ai.badmonkey.agentspaces.harness.records;
