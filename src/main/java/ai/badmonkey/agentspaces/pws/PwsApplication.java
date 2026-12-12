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

import org.springframework.boot.autoconfigure.SpringBootApplication;

import java.nio.file.Path;
import java.time.Instant;

/**
 * The PWS: {@code java -jar agentspaces-pws-<version>-exec.jar} starts it (see {@link Pws#start}), and
 * {@code ... open} prints and opens a one-time sign-in link to the running one.
 */
@SpringBootApplication
public class PwsApplication {

    /** Held for the life of the process, so the directory lock stays taken. */
    private static Pws.Running running;

    /**
     * Starts the PWS, or with {@code open} first, signs a browser in to the running one.
     *
     * @param args Spring Boot arguments; {@code --pws.directory=<dir>} moves the directory
     */
    public static void main(String[] args) {
        if (args.length > 0 && args[0].equals("open")) {
            System.exit(open(args));
        }
        if (args.length > 0 && args[0].equals("service")) {
            System.exit(PwsService.main(args));
        }
        running = Pws.start(args);
        Runtime.getRuntime().addShutdownHook(new Thread(() -> running.close(), "pws-shutdown"));
    }

    /** Prints a sign-in link good for one minute, and asks the desktop to open it. */
    static int open(String[] args) {
        PwsDirectory directory = PwsDirectory.defaultDirectory();
        Path addressFile = new PwsProperties().getAddressFile();
        for (String arg : args) {
            if (arg.startsWith("--pws.directory=")) {
                directory = new PwsDirectory(Path.of(arg.substring("--pws.directory=".length())));
            } else if (arg.startsWith("--pws.address-file=")) {
                addressFile = Path.of(arg.substring("--pws.address-file=".length()));
            }
        }
        var address = AddressFile.read(addressFile).filter(AddressFile.Address::alive);
        if (address.isEmpty()) {
            System.err.println("agentspaces-pws: no PWS is running (" + addressFile + " is missing or names a"
                    + " stopped process); start it first");
            return 1;
        }
        String link = address.get().url() + PwsAuth.link(TokenFile.loadOrCreate(directory.token()), Instant.now());
        System.out.println(link);
        String opener = System.getProperty("os.name", "").toLowerCase(java.util.Locale.ROOT).contains("mac")
                ? "open" : "xdg-open";
        try {
            // The link is a one-time owner sign-in: it never goes on a command line (other users read every
            // process's arguments), only into an owner-only page that forwards to it.
            java.nio.file.Path page = directory.root().resolve("sign-in.html");
            OwnerFiles.write(page, "<!doctype html><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"0;url="
                    + link.replace("&", "&amp;").replace("\"", "&quot;") + "\"><title>AgentSpaces PWS</title>\n");
            new ProcessBuilder(opener, page.toString()).inheritIO().start();
        } catch (java.io.IOException e) {
            System.err.println("agentspaces-pws: open the link above in a browser on this machine");
        }
        return 0;
    }
}
