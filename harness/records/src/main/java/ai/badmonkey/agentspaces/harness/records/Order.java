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
package ai.badmonkey.agentspaces.harness.records;

import java.util.Set;

/**
 * An owner's action, written to the group's {@code inbox}: on one request (srad/developer-tools/pws-inbox.md §3.8),
 * or, from the command center, on one session, reservation or task claim (pws-sfs-planner.md §3.11). Only an
 * entry's writer cancels it and the wire has no un-claim, so the PWS, the dev dashboard and the command line write
 * an order and a resident carries it out: one resident, the holder's once a bid holds the request, and the session's
 * own for a {@linkplain #SESSION_ACTIONS session action}.
 *
 * @param request the entry the order acts on: the request's id in {@code inbox}; for {@link #OFFER} the offered
 *                item's id, for {@link #UNLOCK} the reservation's, for {@link #UNCLAIM} the claimed task's; for
 *                {@link #NUDGE} and {@link #STOP} the session's id
 * @param action  one of {@link #ACTIONS}
 * @param from    who asked, as {@code request.from} names a requester
 * @param reason  text shown with the outcome, or null
 * @param minutes for {@link #EXTEND} and {@link #REOPEN}, the new bidding window in minutes (1 to 60); 0 for the
 *                default of 10, and for the other actions
 * @param session the session a {@linkplain #SESSION_ACTIONS session action} is for, whose resident carries it out;
 *                null for the request actions
 */
public record Order(String request, String action, String from, String reason, int minutes, String session) {

    /** Ends a request that has not finished. */
    public static final String CANCEL = "cancel";
    /** Gives a request that no bid holds a new bidding window. */
    public static final String EXTEND = "extend";
    /** Takes an awarded request from its winner: the claim lapses to the next bid. */
    public static final String RELEASE = "release";
    /** Starts a new round of a finished request. */
    public static final String REOPEN = "reopen";
    /** Decides a finished request's answer verified. */
    public static final String ACCEPT = "accept";
    /** Decides a finished request's answer rejected. */
    public static final String REJECT = "reject";
    /** Holds the session back at its next Stop with the keep-going text, as if it had just stopped (§3.5.2). */
    public static final String NUDGE = "nudge";
    /** Names one backlog item the session's next Stop offers first. */
    public static final String OFFER = "offer";
    /** Turns keep going off for the session until its next prompt. */
    public static final String STOP = "stop";
    /** Withdraws one of the session's reservations. */
    public static final String UNLOCK = "unlock";
    /** Lets one of the session's task or review claims go, to lapse for the next taker. */
    public static final String UNCLAIM = "unclaim";
    /** The actions on a request. */
    public static final Set<String> REQUEST_ACTIONS = Set.of(CANCEL, EXTEND, RELEASE, REOPEN, ACCEPT, REJECT);
    /** The actions on a session, carried out by that session's resident; they name the session. */
    public static final Set<String> SESSION_ACTIONS = Set.of(NUDGE, OFFER, STOP, UNLOCK, UNCLAIM);
    /** Every action. */
    public static final Set<String> ACTIONS = Set.of(CANCEL, EXTEND, RELEASE, REOPEN, ACCEPT, REJECT, NUDGE, OFFER, STOP,
            UNLOCK, UNCLAIM);
    /** The longest window an order sets, in minutes. */
    public static final int MAX_MINUTES = 60;

    public Order {
        request = Checks.required(request, "request");
        action = Checks.required(action, "action");
        if (!ACTIONS.contains(action)) {
            throw new IllegalArgumentException("action must be one of " + ACTIONS + ": " + action);
        }
        Checks.shortText(session, "session");
        if (SESSION_ACTIONS.contains(action) && (session == null || session.isBlank())) {
            throw new IllegalArgumentException("a " + action + " order names its session");
        }
        if (REQUEST_ACTIONS.contains(action) && session != null) {
            throw new IllegalArgumentException("a " + action + " order acts on a request and names no session");
        }
        from = Checks.required(from, "from");
        Checks.text(reason, "reason");
        if (minutes < 0 || minutes > MAX_MINUTES) {
            throw new IllegalArgumentException("minutes must be between 0 and " + MAX_MINUTES + ": " + minutes);
        }
    }

    /** An order on a request. */
    public Order(String request, String action, String from, String reason, int minutes) {
        this(request, action, from, reason, minutes, null);
    }
}
