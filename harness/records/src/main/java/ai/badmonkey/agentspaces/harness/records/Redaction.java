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
package ai.badmonkey.agentspaces.harness.records;

import java.util.ArrayList;
import java.util.List;
import java.util.Objects;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Secret redaction before anything is shared (agentspaces-harness.md D5 and D12): the reference the Rust
 * resident matches, case for case, through {@code vectors/harness-behaviour.json} (agentspaces-pws.md
 * PWS-H-06). Each match becomes {@code [REDACTED:<kind>]}; a rule with a {@code value} group replaces only
 * that group, so {@code password = hunter2hunter2} keeps its name. Moved here from the retired Java daemon,
 * unchanged.
 */
public final class Redaction {

    /** One rule: a kind and its pattern. */
    public record Rule(String kind, Pattern pattern) {

        /** Checks the parts. */
        public Rule {
            Objects.requireNonNull(kind, "kind");
            Objects.requireNonNull(pattern, "pattern");
        }
    }

    /**
     * The outcome of one redaction.
     *
     * @param text  the redacted text, or null for null
     * @param count how many secrets were replaced
     */
    public record Result(String text, int count) {
    }

    /** The built-in rules: private keys, model and cloud API keys, tokens, JWTs, and secret assignments. */
    public static final List<Rule> BUILT_IN = List.of(
            rule("private-key", "-----BEGIN [A-Z ]*PRIVATE KEY-----[\\s\\S]*?-----END [A-Z ]*PRIVATE KEY-----"),
            rule("anthropic-key", "\\bsk-ant-[A-Za-z0-9_-]{20,}"),
            rule("openai-key", "\\bsk-(?:proj-|svcacct-)?[A-Za-z0-9_-]{20,}"),
            rule("aws-access-key", "\\b(?:AKIA|ASIA)[0-9A-Z]{16}\\b"),
            rule("github-token", "\\b(?:gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{22,})"),
            rule("slack-token", "\\bxox[abprs]-[A-Za-z0-9-]{10,}"),
            rule("google-api-key", "\\bAIza[0-9A-Za-z_-]{35}"),
            rule("jwt", "\\beyJ[A-Za-z0-9_-]{8,}\\.eyJ[A-Za-z0-9_-]{8,}\\.[A-Za-z0-9_-]{8,}"),
            rule("secret", "(?i)\\b(?:password|passwd|secret|api[_-]?key|access[_-]?token|auth[_-]?token|"
                    + "client[_-]?secret)\\s*[:=]\\s*[\"']?(?<value>(?!\\[REDACTED)[^\\s\"'`]{8,})"));

    private final List<Rule> rules;

    /**
     * The built-in rules and {@code extra} patterns (blank ones skipped), each of kind {@code configured}.
     *
     * @param extra Java regular expressions, or null
     */
    public Redaction(List<String> extra) {
        List<Rule> all = new ArrayList<>(BUILT_IN);
        if (extra != null) {
            for (String regex : extra) {
                if (regex != null && !regex.isBlank()) {
                    all.add(new Rule("configured", Pattern.compile(regex)));
                }
            }
        }
        this.rules = List.copyOf(all);
    }

    /**
     * Redacts one text.
     *
     * @param text the text, or null
     * @return the redacted text and the count
     */
    public Result redact(String text) {
        if (text == null || text.isEmpty()) {
            return new Result(text, 0);
        }
        String out = text;
        int count = 0;
        for (Rule rule : rules) {
            Matcher matcher = rule.pattern().matcher(out);
            StringBuilder next = new StringBuilder(out.length());
            int last = 0;
            boolean hasValue = rule.pattern().pattern().contains("(?<value>");
            while (matcher.find()) {
                int start = hasValue ? matcher.start("value") : matcher.start();
                int end = hasValue ? matcher.end("value") : matcher.end();
                next.append(out, last, start).append("[REDACTED:").append(rule.kind()).append(']');
                last = end;
                count++;
            }
            next.append(out, last, out.length());
            out = next.toString();
        }
        return new Result(out, count);
    }

    private static Rule rule(String kind, String regex) {
        return new Rule(kind, Pattern.compile(regex));
    }
}
