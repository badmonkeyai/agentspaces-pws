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

import org.springframework.boot.context.properties.ConfigurationProperties;

import java.nio.file.Path;
import java.time.Duration;

/** The {@code pws.*} settings (agentspaces-pws.md section 7.2). */
@ConfigurationProperties("pws")
public class PwsProperties {

    /** The PWS's directory; {@code $AGENTSPACES_PWS_HOME} or {@code ~/.agentspaces/pws} when unset. */
    private Path directory;

    /** Where local clients look for a running PWS (agentspaces-pws.md section 3.2). */
    private Path addressFile = Path.of(System.getProperty("user.home"), ".agentspaces", "pws.json");

    private final Http http = new Http();
    private final Peer peer = new Peer();
    private final Beacon beacon = new Beacon();
    private final Log log = new Log();
    private final Durable durable = new Durable();
    private final Console console = new Console();
    private final ExposurePorts exposure = new ExposurePorts();

    public Path getDirectory() {
        return directory;
    }

    public void setDirectory(Path directory) {
        this.directory = directory;
    }

    public Path getAddressFile() {
        return addressFile;
    }

    public void setAddressFile(Path addressFile) {
        this.addressFile = addressFile;
    }

    public Http getHttp() {
        return http;
    }

    public Peer getPeer() {
        return peer;
    }


    public Beacon getBeacon() {
        return beacon;
    }

    public Log getLog() {
        return log;
    }

    public Durable getDurable() {
        return durable;
    }

    public Console getConsole() {
        return console;
    }

    public ExposurePorts getExposure() {
        return exposure;
    }

    /** {@code pws.exposure.*}: the network ports; the mode, address, and ranges live in {@code exposure.json}. */
    public static class ExposurePorts {
        private int peerPort = 7672;
        private int httpPort = Settings.HTTP_PORT;

        public int getPeerPort() {
            return peerPort;
        }

        public void setPeerPort(int peerPort) {
            this.peerPort = peerPort;
        }

        public int getHttpPort() {
            return httpPort;
        }

        public void setHttpPort(int httpPort) {
            this.httpPort = httpPort;
        }
    }

    /** The directory in effect. */
    PwsDirectory resolvedDirectory() {
        return directory == null ? PwsDirectory.defaultDirectory() : new PwsDirectory(directory);
    }

    /** {@code pws.http.*}: the web UI, the API, and the beacon document. */
    public static class Http {
        private int port = Settings.HTTP_PORT;

        public int getPort() {
            return port;
        }

        public void setPort(int port) {
            this.port = port;
        }
    }

    /** {@code pws.peer.*}: the PWS peer's loopback listener, read before Spring starts. */
    public static class Peer {
        private int port = Settings.PEER_PORT;

        public int getPort() {
            return port;
        }

        public void setPort(int port) {
            this.port = port;
        }
    }

    /** {@code pws.beacon.*}: the beacon document's lifetime in caches, and how often the PWS rebuilds it. */
    public static class Beacon {
        private Duration ttl = Duration.ofMinutes(5);
        private Duration refresh = Duration.ofSeconds(5);

        public Duration getTtl() {
            return ttl;
        }

        public void setTtl(Duration ttl) {
            this.ttl = ttl;
        }

        public Duration getRefresh() {
            return refresh;
        }

        public void setRefresh(Duration refresh) {
            this.refresh = refresh;
        }
    }

    /** {@code pws.console.*}: the core console beside the PWS (agentspaces-pws.md PWS-P-08), read before Spring starts. */
    public static class Console {
        private boolean enabled = true;
        private int port = Settings.CONSOLE_PORT;

        public boolean isEnabled() {
            return enabled;
        }

        public void setEnabled(boolean enabled) {
            this.enabled = enabled;
        }

        public int getPort() {
            return port;
        }

        public void setPort(int port) {
            this.port = port;
        }
    }

    /**
     * {@code pws.durable.*} (srad/durable-spaces.md section 3.2): whether the PWS keeps a copy of every space on
     * disk, so a restart with no other member online brings them back, and how soon after a change it writes.
     */
    public static class Durable {
        private boolean enabled = true;
        private Duration every = Duration.ofSeconds(5);

        public boolean isEnabled() {
            return enabled;
        }

        public void setEnabled(boolean enabled) {
            this.enabled = enabled;
        }

        public Duration getEvery() {
            return every;
        }

        public void setEvery(Duration every) {
            this.every = every;
        }
    }

    /** {@code pws.log.*}: how long the log keeps a day, and how often the PWS looks for changes to log. */
    public static class Log {
        private Duration retention = Duration.ofDays(30);
        private Duration every = Duration.ofSeconds(5);

        public Duration getRetention() {
            return retention;
        }

        public void setRetention(Duration retention) {
            this.retention = retention;
        }

        public Duration getEvery() {
            return every;
        }

        public void setEvery(Duration every) {
            this.every = every;
        }
    }
}
