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

import ai.badmonkey.agentspaces.pdt.Pdt;
import ai.badmonkey.agentspaces.pdt.blob.FileEntry;
import ai.badmonkey.agentspaces.pdt.values.PMap;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * The AgentSpaces file-share convention that Desktop, the Groovy console, the Java reference node, and
 * the Rust peer share: the group's {@code file-share} tree ref, a PMap in the
 * {@code pdt} space, maps {@code <space>/<path>} to a {@link FileEntry}, and a SharedFile notice in the
 * space tells its readers a file arrived. The map is the source of truth, so the PWS reads the map.
 */
final class FileShare {

    static final String REF = "file-share";
    static final String NOTICE_SPACE = "files";

    private FileShare() {
    }

    /**
     * One shared file.
     *
     * @param key       {@code <space>/<path>}
     * @param space     the space it was shared into
     * @param name      the file's name, the key's last segment
     * @param root      the blob's root CID
     * @param size      its size in bytes
     * @param mediaType its media type
     * @param mode      its git-style mode
     */
    record Shared(String key, String space, String name, String root, long size, String mediaType, String mode) {
    }

    /** The files the map lists, sorted by key. */
    static List<Shared> list(Pdt pdt) {
        PMap<String, FileEntry> map = pdt.treeRef(REF).deref();
        List<Shared> out = new ArrayList<>();
        for (Map.Entry<String, FileEntry> e : map) {
            String key = e.getKey();
            FileEntry entry = e.getValue();
            int slash = key.indexOf('/');
            out.add(new Shared(key, slash < 0 ? "" : key.substring(0, slash), key.substring(key.lastIndexOf('/') + 1),
                    entry.root(), entry.size(), entry.mediaType() == null ? "" : entry.mediaType(),
                    entry.mode() == null ? "" : entry.mode()));
        }
        out.sort(java.util.Comparator.comparing(Shared::key));
        return out;
    }
}
