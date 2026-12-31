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

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Path;
import java.time.Duration;
import java.time.InstantSource;
import java.util.List;
import java.util.Optional;

import static org.assertj.core.api.Assertions.assertThat;

/** The SFS child's launcher (srad/developer-tools/pws-sfs-planner.md §6.10, PSP-PK-03, PSP-LC-02, PSP-LC-04). */
class SfsChildTest {

    @TempDir
    Path dir;

    /** PSP-LC-02: the join, the beacon, the key directory and the heap cap; never a key. */
    @Test
    void theCommandCarriesTheJoinTheBeaconAndTheHomeButNoSecret() {
        List<String> command = SfsChild.command(Path.of("/jdk/bin/java"), Path.of("/bin/sfs-planner.jar"), "512m",
                "aspace://zHome", "http://127.0.0.1:7670/.well-known/agentspaces/beacon.json", Path.of("/pws/sfs"));
        assertThat(command).containsExactly("/jdk/bin/java", "-Xmx512m", "-jar", "/bin/sfs-planner.jar",
                "--sfs.join=aspace://zHome", "--sfs.beacon=http://127.0.0.1:7670/.well-known/agentspaces/beacon.json",
                "--sfs.home=/pws/sfs");
        assertThat(String.join(" ", command)).doesNotContainIgnoringCase("key=").doesNotContainIgnoringCase("token");
    }

    /** PSP-PK-03: a PWS that runs from classes, as in every test, finds no jar and starts no child. */
    @Test
    void aPwsRunningFromClassesStartsNoChild() throws Exception {
        try (Pws.Running pws = Pws.start(PwsStartTest.args(dir, PwsStartTest.freePort()))) {
            SfsChild child = pws.context().getBean(SfsChild.class);
            assertThat(child.jar()).isNull();
            assertThat(child.process()).isNull();
        }
    }

    /** PSP-LC-04: stopping closes the child's standard input, and a child that watches it leaves at once. */
    @Test
    void stoppingClosesTheChildsStandardInput() throws Exception {
        PwsProperties properties = new PwsProperties();
        properties.setDirectory(dir.resolve("pws"));
        java.nio.file.Files.createDirectories(dir.resolve("log"));
        PwsLog log = new PwsLog(dir.resolve("log"), null, InstantSource.system(), Duration.ofDays(1), Duration.ZERO,
                g -> Optional.empty(), null);
        SfsChild child = new SfsChild(properties, null, null, log);
        child.launch(List.of("cat")); // cat, like the child, runs until its standard input closes
        Process process = child.process();
        assertThat(process).isNotNull();
        assertThat(process.isAlive()).isTrue();
        long before = System.nanoTime();
        child.stop();
        assertThat(process.isAlive()).isFalse();
        assertThat(process.exitValue()).as("it left by itself, not by signal").isZero();
        assertThat(Duration.ofNanos(System.nanoTime() - before)).isLessThan(Duration.ofSeconds(2));
    }

    /** A child that leaves on its own is logged as failed, with its code; one the PWS stopped is not. */
    @Test
    void aChildThatLeavesByItselfIsLogged() throws Exception {
        PwsProperties properties = new PwsProperties();
        properties.setDirectory(dir.resolve("pws"));
        java.nio.file.Files.createDirectories(dir.resolve("log"));
        PwsLog log = new PwsLog(dir.resolve("log"), null, InstantSource.system(), Duration.ofDays(1), Duration.ZERO,
                g -> Optional.empty(), null);
        SfsChild child = new SfsChild(properties, null, null, log);
        child.launch(List.of("sh", "-c", "exit 3"));
        long deadline = System.nanoTime() + Duration.ofSeconds(10).toNanos();
        List<com.fasterxml.jackson.databind.JsonNode> failed = List.of();
        while (failed.isEmpty() && System.nanoTime() < deadline) {
            Thread.sleep(50);
            failed = log.query(java.time.LocalDate.now(java.time.ZoneOffset.UTC), "sfs.failed", null, null, 10);
        }
        assertThat(failed).hasSize(1);
        assertThat(failed.get(0).toString()).contains("exited with code 3");
        child.launch(List.of("cat"));
        child.stop();
        Thread.sleep(200);
        assertThat(log.query(java.time.LocalDate.now(java.time.ZoneOffset.UTC), "sfs.failed", null, null, 10))
                .as("a stopped child is not a failure").hasSize(1);
    }
}
