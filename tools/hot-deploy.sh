#!/usr/bin/env bash
# Hot deploy: restart the group's holders one at a time so the space stays populated
# (srad/developer-tools/pws-sfs-planner.md §3.12, PSP-HD-01 and PSP-HD-02).
#
# The PWS goes first: no session talks to it directly, and the resident keeps answering from its copy while it
# restarts. The resident goes second, once the PWS is back and caught up: while the resident restarts, the PWS holds
# every entry. Each step records every live claim, reservation and award first, and the next step starts only when
# the restarted holder answers, every space is caught up, and every recorded hold is still there (or lapsed by its own
# lease). A failed step puts the previous jar or binary back and stops.
#
#   tools/hot-deploy.sh --dry-run                 preflight and plan; restarts nothing
#   tools/hot-deploy.sh                           both, the PWS then the resident
#   tools/hot-deploy.sh --only pws|resident       one holder
#   tools/hot-deploy.sh --build-resident          also cargo install the resident first (keeps agentspaces.prev)
#   tools/hot-deploy.sh --wait 360                seconds a holder has to come back and catch up (default 360: a
#                                                 replica turns caught up within 5 minutes at most)
#
# Run it from the agentspaces-pws repository after the builds and tests are green. It never starts a build of the
# PWS jar itself: package first (mvn -o package, and sfs-planner install).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
HOME_DIR="${AGENTSPACES_HOME:-$HOME/.agentspaces}"
PWS_DIR="${AGENTSPACES_PWS_HOME:-$HOME_DIR/pws}"
BIN_DIR="$HOME_DIR/bin"
LABEL="ai.badmonkey.agentspaces.pws"
RESIDENT_BIN="${AGENTSPACES_RESIDENT_BIN:-$HOME/.cargo/bin/agentspaces}"
PWS_JAR_NEW="$ROOT/target/agentspaces-pws-0.8.0-exec.jar"
SFS_JAR_NEW="$ROOT/sfs-planner/target/agentspaces-sfs-planner-0.8.0-exec.jar"
ONLY=""
DRY=0
BUILD_RESIDENT=0
WAIT=360
STAMP="$(date +%Y%m%d-%H%M%S)"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/hot-deploy.XXXXXX")"
LOG="$PWS_DIR/logs/hot-deploy-$STAMP.log"

while [ $# -gt 0 ]; do
  case "$1" in
    --only) ONLY="$2"; shift 2 ;;
    --dry-run) DRY=1; shift ;;
    --build-resident) BUILD_RESIDENT=1; shift ;;
    --wait) WAIT="$2"; shift 2 ;;
    -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done
case "$ONLY" in ""|pws|resident) ;; *) echo "--only is pws or resident" >&2; exit 2 ;; esac

mkdir -p "$PWS_DIR/logs"
exec > >(tee -a "$LOG") 2>&1
trap 'rm -rf "$WORK"' EXIT
say() { printf '%s  %s\n' "$(date +%H:%M:%S)" "$*"; }
fail() { say "FAILED: $*"; exit 1; }

URL="$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1])).get("url","http://127.0.0.1:7670"))' "$HOME_DIR/pws.json" 2>/dev/null || echo http://127.0.0.1:7670)"
TOKEN_FILE="$PWS_DIR/token"
[ -r "$TOKEN_FILE" ] || fail "no PWS token at $TOKEN_FILE"

api() { curl -fsS --max-time 10 -H "Authorization: Bearer $(cat "$TOKEN_FILE")" "$URL/pws/api/v1/$1"; }
beacon_up() { curl -fsS --max-time 3 -o /dev/null "$URL/.well-known/agentspaces/beacon.json" 2>/dev/null; }

# Writes the holds and spaces the PWS sees now to $1: every live claim, reservation and award, and each space's
# present count and replica state.
snapshot() {
  local out="$1" groups key
  groups="$(api groups)" || return 1
  : > "$out"
  for key in $(printf '%s' "$groups" | python3 -c 'import json,sys;[print(g["key"]) for g in json.load(sys.stdin)]'); do
    api "groups/$key/spaces" > "$WORK/spaces.json" || return 1
    api "groups/$key/activity" > "$WORK/activity.json" || return 1
    python3 - "$key" "$WORK/spaces.json" "$WORK/activity.json" >> "$out" <<'EOF'
import json, sys
key, spaces, activity = sys.argv[1], json.load(open(sys.argv[2])), json.load(open(sys.argv[3]))
for s in spaces:
    print(json.dumps({"group": key, "space": s["name"], "present": s.get("present", 0), "replica": s.get("replica", "")}))
for t in activity.get("tasks", []) + activity.get("reviews", []):
    if t.get("status") in ("claimed", "progress"):
        print(json.dumps({"group": key, "hold": "claim", "id": t["id"], "expires": t.get("claimExpires", ""), "what": t.get("title", "")}))
for r in activity.get("reservations", []):
    # By resource and holder: an older PWS names no reservation id, so an id would not match across the upgrade.
    print(json.dumps({"group": key, "hold": "reservation", "id": r["resource"] + "|" + r.get("by", ""), "expires": r.get("expires", ""), "what": r["resource"]}))
for b in activity.get("bids", []):
    if b.get("state") == "awarded":
        print(json.dumps({"group": key, "hold": "award", "id": b["id"], "expires": "", "what": b.get("title", "")}))
# Where each task and request stands now, so a hold its holder finished during the step is not taken for a loss.
for t in activity.get("tasks", []) + activity.get("reviews", []) + activity.get("bids", []):
    print(json.dumps({"group": key, "item": t["id"], "state": t.get("status") or t.get("state", "")}))
EOF
  done
}

# Compares the snapshot $2 (now) with $1 (before): prints what is missing; exit 0 when nothing is.
compare() {
  python3 - "$1" "$2" <<'EOF'
import json, sys, datetime
def load(p):
    return [json.loads(l) for l in open(p) if l.strip()]
before, now = load(sys.argv[1]), load(sys.argv[2])
t = datetime.datetime.now(datetime.timezone.utc)
def lapsed(h):
    e = h.get("expires") or ""
    if not e:
        return False
    try:
        return datetime.datetime.fromisoformat(e.replace("Z", "+00:00")) <= t
    except ValueError:
        return False
problems = []
spaces = {(s["group"], s["space"]): s for s in now if "space" in s}
for s in (x for x in before if "space" in x):
    n = spaces.get((s["group"], s["space"]))
    if n is None:
        problems.append("space %s is gone" % s["space"])
    elif n.get("replica") and n["replica"] != "CAUGHT_UP":
        problems.append("space %s is %s" % (s["space"], n["replica"]))
    elif s["present"] > 0 and n["present"] == 0:
        problems.append("space %s came back empty (%d before)" % (s["space"], s["present"]))
held = {(h["group"], h["hold"], h["id"]) for h in now if "hold" in h}
state = {(i["group"], i["item"]): i["state"] for i in now if "item" in i}
# A claim or an award is lost when its item is back to open or bidding before its lease ran out; one whose item
# finished, or vanished with its result, was let go by its holder. A reservation its holder released looks the same
# as a lost one, so only a loss of most of them (and more than two) counts.
gone_reservations, reservations = [], 0
for h in (x for x in before if "hold" in x):
    if (h["group"], h["hold"], h["id"]) in held or lapsed(h):
        if h["hold"] == "reservation":
            reservations += 1
        continue
    if h["hold"] == "reservation":
        reservations += 1
        gone_reservations.append(h)
        continue
    now_state = state.get((h["group"], h["id"]), "")
    if now_state in ("open", "bidding", "awarding"):
        problems.append("%s %s (%s) is %s again: its hold was lost" % (h["hold"], h["id"][:8], h["what"][-60:], now_state))
if len(gone_reservations) > 2 and len(gone_reservations) * 2 > reservations:
    problems.append("%d of %d reservations are gone" % (len(gone_reservations), reservations))
for p in problems[:20]:
    print("  " + p)
sys.exit(1 if problems else 0)
EOF
}

# Waits up to $WAIT seconds for the holds and spaces in $1 to be back.
wait_back() {
  local before="$1" deadline=$(( $(date +%s) + WAIT ))
  while [ "$(date +%s)" -lt "$deadline" ]; do
    if beacon_up && snapshot "$WORK/now" 2>/dev/null && compare "$before" "$WORK/now" > "$WORK/missing"; then
      return 0
    fi
    sleep 2
  done
  say "after ${WAIT}s still missing:"; cat "$WORK/missing" 2>/dev/null || true
  return 1
}

preflight() {
  say "preflight: PWS at $URL, resident from $HOME_DIR/resident.json"
  beacon_up || fail "the PWS does not answer at $URL"
  snapshot "$WORK/before" || fail "cannot read the PWS's spaces"
  local spaces holds behind
  spaces=$(grep -c '"space"' "$WORK/before" || true)
  holds=$(grep -c '"hold"' "$WORK/before" || true)
  behind=$(grep '"space"' "$WORK/before" | grep -v '"replica": "CAUGHT_UP"' | grep -vc '"replica": ""' || true)
  say "  $spaces spaces, $holds live holds (claims, reservations, awards); $behind spaces not caught up"
  [ "$behind" = 0 ] || fail "a space is not caught up yet; deploy once the PWS has caught up"
  if [ -r "$HOME_DIR/resident.json" ]; then
    RESIDENT_PID="$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))["pid"])' "$HOME_DIR/resident.json")"
    if ps -p "$RESIDENT_PID" -o command= 2>/dev/null | grep -q "agentspaces resident"; then
      say "  resident pid $RESIDENT_PID is running"
    else
      say "  resident pid $RESIDENT_PID is not running"; RESIDENT_PID=""
    fi
  else
    RESIDENT_PID=""
  fi
}

deploy_pws() {
  [ -f "$PWS_JAR_NEW" ] || fail "no staged PWS jar at $PWS_JAR_NEW (mvn -o package first)"
  say "PWS: new jar $(basename "$PWS_JAR_NEW") $(stat -f '%Sm' "$PWS_JAR_NEW")"
  [ -f "$SFS_JAR_NEW" ] && say "PWS: new SFS child $(basename "$SFS_JAR_NEW")"
  if [ "$DRY" = 1 ]; then say "PWS: dry run, would keep the old jar, copy the new ones, kickstart $LABEL, and wait"; return; fi
  snapshot "$WORK/before" || fail "cannot read the PWS's spaces"
  cp -p "$BIN_DIR/agentspaces-pws.jar" "$BIN_DIR/agentspaces-pws.jar.prev-$STAMP-hot"
  [ -f "$BIN_DIR/sfs-planner.jar" ] && cp -p "$BIN_DIR/sfs-planner.jar" "$BIN_DIR/sfs-planner.jar.prev-$STAMP-hot"
  cp "$PWS_JAR_NEW" "$BIN_DIR/agentspaces-pws.jar.new" && mv "$BIN_DIR/agentspaces-pws.jar.new" "$BIN_DIR/agentspaces-pws.jar"
  if [ -f "$SFS_JAR_NEW" ]; then
    cp "$SFS_JAR_NEW" "$BIN_DIR/sfs-planner.jar.new" && mv "$BIN_DIR/sfs-planner.jar.new" "$BIN_DIR/sfs-planner.jar"
  fi
  say "PWS: restarting (the resident keeps the space meanwhile)"
  launchctl kickstart -k "gui/$(id -u)/$LABEL"
  if wait_back "$WORK/before"; then
    say "PWS: back, every space caught up, every hold kept"
  else
    say "PWS: rolling back to agentspaces-pws.jar.prev-$STAMP-hot"
    cp -p "$BIN_DIR/agentspaces-pws.jar.prev-$STAMP-hot" "$BIN_DIR/agentspaces-pws.jar"
    [ -f "$BIN_DIR/sfs-planner.jar.prev-$STAMP-hot" ] && cp -p "$BIN_DIR/sfs-planner.jar.prev-$STAMP-hot" "$BIN_DIR/sfs-planner.jar"
    launchctl kickstart -k "gui/$(id -u)/$LABEL"
    fail "the PWS did not come back whole within ${WAIT}s; the previous jar is back"
  fi
}

start_resident() {
  AGENTSPACES_RESIDENT_DETACHED=1 nohup "$RESIDENT_BIN" resident < /dev/null >> "$HOME_DIR/logs/resident.out" 2>&1 &
  disown || true
}

restart_resident() {
  if [ -n "$RESIDENT_PID" ]; then
    kill -TERM "$RESIDENT_PID"
    local i=0
    while kill -0 "$RESIDENT_PID" 2>/dev/null && [ $i -lt 60 ]; do sleep 0.5; i=$((i + 1)); done
    kill -0 "$RESIDENT_PID" 2>/dev/null && fail "resident $RESIDENT_PID did not stop within 30 s; left running"
  fi
  start_resident
  local deadline=$(( $(date +%s) + 30 ))
  while [ "$(date +%s)" -lt "$deadline" ]; do
    local pid
    pid="$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))["pid"])' "$HOME_DIR/resident.json" 2>/dev/null || true)"
    if [ -n "$pid" ] && [ "$pid" != "$RESIDENT_PID" ] && "$RESIDENT_BIN" status > /dev/null 2>&1; then
      NEW_PID="$pid"; return 0
    fi
    sleep 1
  done
  return 1
}

deploy_resident() {
  if [ "$BUILD_RESIDENT" = 1 ]; then
    say "resident: keeping $(basename "$RESIDENT_BIN") as $(basename "$RESIDENT_BIN").prev, then cargo install"
    if [ "$DRY" = 0 ]; then
      cp -p "$RESIDENT_BIN" "$RESIDENT_BIN.prev"
      "$ROOT/../tools/build/quiet-build.sh" --dir "$ROOT/harness/rust" -- cargo install --locked --path . \
        || fail "cargo install failed; nothing restarted"
    fi
  fi
  [ -f "$RESIDENT_BIN.prev" ] || say "resident: no $(basename "$RESIDENT_BIN").prev, so a failure cannot roll back"
  if [ "$DRY" = 1 ]; then say "resident: dry run, would SIGTERM pid ${RESIDENT_PID:-none}, start the new binary, and wait"; return; fi
  snapshot "$WORK/before" || fail "cannot read the PWS's spaces"
  say "resident: restarting pid ${RESIDENT_PID:-none} (the PWS keeps the space meanwhile)"
  if restart_resident && wait_back "$WORK/before"; then
    say "resident: back as pid $NEW_PID, every hold kept"
  else
    if [ -f "$RESIDENT_BIN.prev" ]; then
      say "resident: rolling back to $(basename "$RESIDENT_BIN").prev"
      RESIDENT_PID="$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))["pid"])' "$HOME_DIR/resident.json" 2>/dev/null || true)"
      cp -p "$RESIDENT_BIN.prev" "$RESIDENT_BIN"
      restart_resident || true
    fi
    fail "the resident did not come back whole; see $HOME_DIR/logs/resident.log"
  fi
}

say "hot deploy $STAMP${ONLY:+ (only $ONLY)}$([ "$DRY" = 1 ] && echo ', dry run' || true); log $LOG"
preflight
if [ -z "$ONLY" ] || [ "$ONLY" = pws ]; then deploy_pws; fi
if [ -z "$ONLY" ]; then
  [ "$DRY" = 1 ] || { say "settling 10 s so the resident and the PWS exchange hashes"; sleep 10; }
  preflight
fi
if [ -z "$ONLY" ] || [ "$ONLY" = resident ]; then deploy_resident; fi
say "done"
