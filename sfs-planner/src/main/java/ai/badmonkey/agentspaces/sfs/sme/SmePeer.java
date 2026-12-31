/*
 * Copyright 2026 Bad Monkey, Inc.
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     https://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package ai.badmonkey.agentspaces.sfs.sme;

import ai.badmonkey.agentspaces.bootstrap.spring.BootstrapAutoConfiguration;
import ai.badmonkey.agentspaces.spring.AgentSpacesAutoConfiguration;
import org.springframework.boot.autoconfigure.ImportAutoConfiguration;
import org.springframework.context.annotation.Configuration;

/**
 * The SME's peer: the AgentSpaces starter alone, under a key of its own, so the SME's card has an issuer other than
 * the planner's and the planner reaches it through {@code RemoteActions} as any member would (phase 0 decision,
 * owner 2026-12-31). No Embabel platform here: the one platform of the JVM lives in the planner's context, and the
 * SME's agent is deployed onto it. The bootstrap auto-configuration brings the URL locator, so the peer joins through
 * the PWS beacon ({@code agentspaces.groups[0].bootstrap.url}).
 */
@Configuration(proxyBeanMethods = false)
@ImportAutoConfiguration({BootstrapAutoConfiguration.class, AgentSpacesAutoConfiguration.class})
public class SmePeer {
}
