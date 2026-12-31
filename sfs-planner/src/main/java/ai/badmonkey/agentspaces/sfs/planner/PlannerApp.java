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
package ai.badmonkey.agentspaces.sfs.planner;

import com.embabel.agent.spi.support.springai.SpringAiLlmService;
import org.springframework.ai.chat.messages.AssistantMessage;
import org.springframework.ai.chat.model.ChatModel;
import org.springframework.ai.chat.model.ChatResponse;
import org.springframework.ai.chat.model.Generation;
import org.springframework.ai.chat.prompt.Prompt;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.boot.autoconfigure.condition.ConditionalOnProperty;
import org.springframework.context.annotation.Bean;

import java.util.List;

/**
 * The planner's peer and the JVM's one Embabel platform. Component scanning covers this package alone, so the SME
 * never binds into this peer.
 */
@SpringBootApplication
public class PlannerApp {

    /** The model name the platform resolves while no real model is configured (phase 0, and tests). */
    public static final String SCRIPTED = "scripted";

    /** A model the platform can resolve; phase 0's actions never call it. Phase 1 brings the real one (§6.10). */
    @Bean
    @ConditionalOnProperty(name = "sfs.model", havingValue = SCRIPTED, matchIfMissing = true)
    SpringAiLlmService scriptedLlm() {
        ChatModel model = new ChatModel() {
            @Override
            public ChatResponse call(Prompt prompt) {
                return new ChatResponse(List.of(new Generation(new AssistantMessage("{}"))));
            }
        };
        return new SpringAiLlmService(SCRIPTED, "sfs", model);
    }
}
