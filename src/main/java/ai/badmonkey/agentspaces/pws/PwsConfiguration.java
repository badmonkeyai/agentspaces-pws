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

import ai.badmonkey.agentspaces.agent.AgentSpaces;
import ai.badmonkey.agentspaces.beacon.BeaconDocumentSource;
import ai.badmonkey.agentspaces.identity.PeerIdentity;
import ai.badmonkey.agentspaces.peering.node.PeerNode;
import org.springframework.boot.context.properties.EnableConfigurationProperties;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;

import java.time.InstantSource;
import java.util.List;

/** The PWS's beans over the starter's node and identity (agentspaces-pws.md section 6.2). */
@Configuration(proxyBeanMethods = false)
@EnableConfigurationProperties(PwsProperties.class)
class PwsConfiguration {

    /**
     * The starter's single {@code Pdt} bean answers {@code Pdts.primary()}, which throws once two groups
     * have trees; the PWS holds several and reads each through {@code Pdts.find(group)}, so the bean is
     * made lazy and never built (agentspaces-pws.md section 10.4, library change L6).
     */
    @Bean
    static org.springframework.beans.factory.config.BeanFactoryPostProcessor lazySinglePdt() {
        return factory -> {
            if (factory.containsBeanDefinition("agentSpacesPdt")) {
                factory.getBeanDefinition("agentSpacesPdt").setLazyInit(true);
            }
        };
    }

    /**
     * The console's view over every group the PWS holds (agentspaces-pws.md section 10.4): the starter's
     * view watches spaces by name across groups, so two groups with the harness spaces collide, and it
     * shows the first group's members only. Here the home group's spaces keep their names, another
     * group's are {@code <space>@<group>}, and the members are every group's.
     */
    @Bean
    ai.badmonkey.agentspaces.console.ConsoleView agentSpacesConsoleView(AgentSpaces spaces, PeerNode node) {
        var builder = ai.badmonkey.agentspaces.console.ConsoleView.builder();
        builder.channelModes(node::channelModes);
        builder.connectionSchemes(node::connectionSchemes);
        var home = spaces.group(FoundingStore.HOME);
        builder.membership(node, home.runtime().id());
        builder.discovery(home.discovery());
        builder.members(() -> {
            java.util.Map<String, ai.badmonkey.agentspaces.peering.membership.GroupMembership.Member> all =
                    new java.util.LinkedHashMap<>();
            for (String group : spaces.groupNames()) {
                for (var member : spaces.group(group).runtime().membership().allMembers()) {
                    all.putIfAbsent(member.id().value(), member);
                }
            }
            return new java.util.ArrayList<>(all.values());
        });
        for (String groupName : spaces.groupNames()) {
            var group = spaces.group(groupName);
            for (String spaceName : group.spaceNames()) {
                String shown = groupName.equals(FoundingStore.HOME) ? spaceName : spaceName + "@" + groupName;
                builder.space(shown, group.space(spaceName), Object.class);
            }
        }
        return builder.build();
    }

    @Bean
    ai.badmonkey.agentspaces.api.spi.SchemaRegistry pwsSchemas() {
        return new PwsSchemas();
    }

    /** The SFS Planner child (pws-sfs-planner.md §6.10); idle when the jar is absent or pws.sfs.enabled=false. */
    @Bean
    SfsChild sfsChild(PwsProperties properties, AgentSpaces fleet, PwsHttp http, PwsLog log) {
        return new SfsChild(properties, fleet, http, log);
    }

    @Bean
    FoundingStore foundingStore(PwsProperties properties) {
        return new FoundingStore(properties.resolvedDirectory().groups());
    }

    @Bean
    BeaconDocumentSource beaconDocumentSource(PeerNode node, PeerIdentity identity, PwsProperties properties) {
        return new BeaconDocumentSource(node, identity, InstantSource.system(), properties.getBeacon().getTtl(),
                properties.getBeacon().getRefresh(), 8, null, List.of());
    }

    @Bean
    PwsEvents pwsEvents() {
        return new PwsEvents();
    }

    @Bean
    PwsLog pwsLog(PwsProperties properties, AgentSpaces fleet,
                  org.springframework.beans.factory.ObjectProvider<ai.badmonkey.agentspaces.spring.Pdts> pdts,
                  PwsEvents events) {
        return new PwsLog(properties.resolvedDirectory().log(), fleet, InstantSource.system(),
                properties.getLog().getRetention(), properties.getLog().getEvery(), pdtsOf(pdts), events);
    }

    /** The keeper of the harness file history (srad/developer-tools/harness-file-history.md, D6). */
    @Bean
    FileHistoryKeeper fileHistoryKeeper(AgentSpaces fleet,
                                        org.springframework.beans.factory.ObjectProvider<ai.badmonkey.agentspaces.spring.Pdts> pdts,
                                        @org.springframework.beans.factory.annotation.Value("${pws.file-history.every:15s}")
                                        java.time.Duration every) {
        return new FileHistoryKeeper(fleet, pdtsOf(pdts), every);
    }

    /** The durable copy of every space (srad/durable-spaces.md); absent when {@code pws.durable.enabled=false}. */
    @Bean
    @org.springframework.boot.autoconfigure.condition.ConditionalOnProperty(name = "pws.durable.enabled",
            havingValue = "true", matchIfMissing = true)
    SpaceStore spaceStore(PwsProperties properties, AgentSpaces fleet, PeerNode node,
                          org.springframework.beans.factory.ObjectProvider<ai.badmonkey.agentspaces.spring.Pdts> pdts) {
        return new SpaceStore(properties.resolvedDirectory().spaces(), fleet, node, properties.getDurable().getEvery(),
                pdtsOf(pdts));
    }

    static java.util.function.Function<String, java.util.Optional<ai.badmonkey.agentspaces.pdt.Pdt>> pdtsOf(
            org.springframework.beans.factory.ObjectProvider<ai.badmonkey.agentspaces.spring.Pdts> pdts) {
        return group -> {
            ai.badmonkey.agentspaces.spring.Pdts all = pdts.getIfAvailable();
            return all == null ? java.util.Optional.empty() : all.find(group);
        };
    }

    @Bean
    PwsApi pwsApi(AgentSpaces fleet, PeerIdentity identity, FoundingStore foundings, PwsLog log,
                  org.springframework.beans.factory.ObjectProvider<ai.badmonkey.agentspaces.spring.Pdts> pdts, PeerNode node) {
        return new PwsApi(fleet, identity, foundings, log, pdtsOf(pdts),
                new PwsApi.Live(node::channelModes, node::connectionSchemes));
    }

    @Bean
    NetworkPlan networkPlan(PwsProperties properties) {
        return NetworkPlan.of(Exposure.read(properties.resolvedDirectory().root(),
                properties.getExposure().getPeerPort(), properties.getExposure().getHttpPort()));
    }

    /**
     * TLS on the PWS peer (agentspaces-pws.md PWS-N-02): registered for dialing always, so the PWS
     * reaches a group's TLS seeds, and listening on loopback behind the network forwarder when the
     * exposure is network, advertised at the network address.
     */
    @Bean
    ai.badmonkey.agentspaces.spring.PeerNodeConfigurer pwsTls(PeerIdentity identity, NetworkPlan plan) {
        return node -> {
            try {
                var tls = new ai.badmonkey.agentspaces.peering.transport.TlsTcpTransport(identity);
                if (plan.network()) {
                    node.listen(tls, "127.0.0.1:" + plan.internalPort(),
                            plan.bound().getHostAddress() + ":" + plan.exposure().peerPort());
                } else {
                    node.transport(tls);
                }
            } catch (java.security.GeneralSecurityException | java.io.IOException e) {
                throw new IllegalStateException("cannot start the PWS's TLS listener", e);
            }
        };
    }

    @Bean
    Invites invites(PwsProperties properties) {
        return new Invites(properties.resolvedDirectory().root());
    }

    @Bean
    JoinRequests joinRequests(PwsProperties properties) {
        return new JoinRequests(properties.resolvedDirectory().root(), InstantSource.system());
    }

    @Bean
    PwsAccess pwsAccess(AgentSpaces fleet, PeerIdentity identity, FoundingStore foundings, Invites invites,
                        JoinRequests requests, BeaconDocumentSource beacon, PwsLog log, PwsProperties properties,
                        NetworkPlan plan) {
        return new PwsAccess(fleet, identity, foundings, invites, requests, beacon, log,
                properties.resolvedDirectory(), plan, InstantSource.system(), properties.getBeacon().getTtl());
    }

    @Bean
    AccessRoutes accessRoutes(PwsAccess access) {
        return new AccessRoutes(access);
    }

    @Bean
    PwsNetwork pwsNetwork(NetworkPlan plan, AccessRoutes routes, PwsLog log) {
        return new PwsNetwork(plan, routes, log);
    }

    @Bean
    JoinStore joinStore(PwsProperties properties) {
        return new JoinStore(properties.resolvedDirectory().groups());
    }

    @Bean
    SpaceRegistrar spaceRegistrar(PwsProperties properties, AgentSpaces fleet, PwsControl control, PwsLog log,
                                  @org.springframework.beans.factory.annotation.Value("${pws.spaces.every:15s}")
                                  java.time.Duration every) {
        return new SpaceRegistrar(fleet, new CreatedSpaces(properties.resolvedDirectory().groups()), control, log, every);
    }

    @Bean
    PwsActions pwsActions(AgentSpaces fleet, PeerIdentity identity, FoundingStore foundings, JoinStore joins,
                          PwsControl control, PwsLog log,
                          org.springframework.beans.factory.ObjectProvider<ai.badmonkey.agentspaces.spring.Pdts> pdts) {
        return new PwsActions(fleet, identity, foundings, joins, control, log, pdtsOf(pdts));
    }

    @Bean
    PwsHttp pwsHttp(PwsProperties properties, BeaconDocumentSource beacon, PeerNode node, PeerIdentity identity,
                    FoundingStore foundings, PwsAuth auth, PwsApi api, PwsEvents events, PwsActions actions,
                    PwsControl control, PwsAccess access, AccessRoutes routes) {
        return new PwsHttp(properties, beacon, node, identity, foundings,
                new AddressFile(properties.getAddressFile()), auth, api, events, actions, control, access, routes);
    }
}
