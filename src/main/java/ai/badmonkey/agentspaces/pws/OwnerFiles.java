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
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.nio.file.attribute.PosixFilePermission;
import java.nio.file.attribute.PosixFilePermissions;
import java.util.EnumSet;
import java.util.Set;

/** Files and directories only their owner can read (agentspaces-pws.md PWS-P-06, PWS-Q-SEC-03). */
final class OwnerFiles {

    static final Set<PosixFilePermission> FILE = EnumSet.of(PosixFilePermission.OWNER_READ,
            PosixFilePermission.OWNER_WRITE);
    static final Set<PosixFilePermission> DIRECTORY = EnumSet.of(PosixFilePermission.OWNER_READ,
            PosixFilePermission.OWNER_WRITE, PosixFilePermission.OWNER_EXECUTE);

    private OwnerFiles() {
    }

    /** Creates {@code dir} and its parents, the last one owner-only. */
    static Path directory(Path dir) {
        try {
            Files.createDirectories(dir);
            if (posix(dir)) {
                Files.setPosixFilePermissions(dir, DIRECTORY);
            }
            return dir;
        } catch (IOException e) {
            throw new UncheckedIOException("cannot create " + dir, e);
        }
    }

    /** Writes {@code text} to {@code file} owner-only, through a temporary file and a move. */
    static void write(Path file, String text) {
        write(file, text.getBytes(StandardCharsets.UTF_8));
    }

    /** Writes {@code bytes} to {@code file} owner-only, through a temporary file and a move. */
    static void write(Path file, byte[] bytes) {
        try {
            Path parent = file.toAbsolutePath().getParent();
            Files.createDirectories(parent);
            Path temp = Files.createTempFile(parent, "." + file.getFileName(), ".tmp");
            try {
                if (posix(temp)) {
                    Files.setPosixFilePermissions(temp, FILE);
                }
                Files.write(temp, bytes);
                try {
                    Files.move(temp, file, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
                } catch (AtomicMoveNotSupportedException e) {
                    Files.move(temp, file, StandardCopyOption.REPLACE_EXISTING);
                }
            } finally {
                Files.deleteIfExists(temp);
            }
        } catch (IOException e) {
            throw new UncheckedIOException("cannot write " + file, e);
        }
    }

    /**
     * Refuses a key or token file others can read.
     *
     * @throws IllegalStateException naming the first such file
     */
    static void requirePrivate(Path... files) {
        for (Path file : files) {
            if (!Files.exists(file) || !posix(file)) {
                continue;
            }
            try {
                Set<PosixFilePermission> permissions = Files.getPosixFilePermissions(file);
                if (permissions.contains(PosixFilePermission.GROUP_READ)
                        || permissions.contains(PosixFilePermission.OTHERS_READ)) {
                    throw new IllegalStateException(file + " is readable by others ("
                            + PosixFilePermissions.toString(permissions) + "); run chmod go-rwx " + file
                            + " and start the PWS again");
                }
            } catch (IOException e) {
                throw new UncheckedIOException("cannot read the permissions of " + file, e);
            }
        }
    }

    /**
     * Takes group and other access off everything under {@code root} (agentspaces-pws.md PWS-Q-SEC: the
     * directory is owner-only). The PWS's own files are written owner-only, but the stores, the logs, and
     * anything a library creates follow the process's umask; a start puts them right, and a service install
     * runs the PWS under umask 077 so they stay so. Symbolic links are not followed. What {@code judged}
     * names (the key pair and the token) is left alone: {@link #requirePrivate} refuses to start when one is
     * readable by others, because it may already have been read, and quietly narrowing it would hide that.
     * Answers how many entries it narrowed.
     */
    static int tighten(Path root, Path... judged) {
        if (!Files.isDirectory(root) || !posix(root)) {
            return 0;
        }
        int[] narrowed = {0};
        try (var walk = Files.walk(root)) {
            walk.forEach(path -> {
                try {
                    if (Files.isSymbolicLink(path)) {
                        return;
                    }
                    for (Path skip : judged) {
                        if (path.startsWith(skip)) {
                            return;
                        }
                    }
                    Set<PosixFilePermission> now = Files.getPosixFilePermissions(path, java.nio.file.LinkOption.NOFOLLOW_LINKS);
                    Set<PosixFilePermission> owner = EnumSet.noneOf(PosixFilePermission.class);
                    for (PosixFilePermission p : now) {
                        if (p.name().startsWith("OWNER_")) {
                            owner.add(p);
                        }
                    }
                    if (!owner.equals(now)) {
                        Files.setPosixFilePermissions(path, owner);
                        narrowed[0]++;
                    }
                } catch (IOException e) {
                    // a file removed while walking, or one this user cannot change: left as it is
                }
            });
        } catch (IOException | UncheckedIOException e) {
            return narrowed[0];
        }
        return narrowed[0];
    }

    static boolean posix(Path path) {
        return path.getFileSystem().supportedFileAttributeViews().contains("posix");
    }
}
