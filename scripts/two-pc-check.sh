#!/usr/bin/env bash
# Lan Mouse two-PC check (Linux side).
# Read-only: checks services, ports, status JSON, config and the facing peer.
# Does not move the mouse or send keys. A human does the input checks.
# Usage: scripts/two-pc-check.sh [peer_ip]
set -u

PEER_IP="${1:-10.0.0.184}"
LM="${LAN_MOUSE_BIN:-$HOME/.local/bin/lan-mouse}"
PASS=0
FAIL=0
SKIP=0

row() {
  local state="$1" name="$2" detail="$3"
  printf '%-5s %-28s %s\n' "$state" "$name" "$detail"
  case "$state" in
    PASS) PASS=$((PASS + 1)) ;;
    SKIP) SKIP=$((SKIP + 1)) ;;
    *) FAIL=$((FAIL + 1)) ;;
  esac
}

# Clipboard, files, handoff and discovery on UDP 4243 / TCP 4242 are opt-in:
# only Transfer mode (the runtime extras flag) turns them on. Old config true
# values are ignored. Off by default.
runtime="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
EXTRAS_WANTED=false
if [ -f "$runtime/lan-mouse-extras" ] && \
   [ "$(tr -d '[:space:]' < "$runtime/lan-mouse-extras")" = "1" ]; then
  EXTRAS_WANTED=true
fi

[ -x "$LM" ] || { row FAIL "binary" "missing $LM"; exit 1; }
row PASS "binary" "$LM ($("$LM" --version 2>/dev/null | head -1))"

for unit in lan-mouse.service lan-mouse-handoff.service; do
  if systemctl --user is-active --quiet "$unit"; then
    row PASS "service $unit" "active"
  elif [ "$unit" = "lan-mouse-handoff.service" ] && [ "$EXTRAS_WANTED" = false ]; then
    row PASS "service $unit" "off (opt-in; hold F1 for Transfer mode)"
  else
    row FAIL "service $unit" "not active (run: lan-mouse handoff ensure)"
  fi
done

STATUS="$("$LM" status --json 2>/dev/null)"
if command -v jq >/dev/null 2>&1 && [ -n "$STATUS" ]; then
  for check in \
    '(.schema == 1 or .schema == 2)::schema is 1 or 2' \
    '(.self_fingerprint | length) > 20::self_fingerprint present' \
    '.services.mouse_active == true::mouse daemon reported' \
    '.peer != null::peer configured'; do
    expr="${check%%::*}"; label="${check#*::}"
    if echo "$STATUS" | jq -e "$expr" >/dev/null 2>&1; then
      row PASS "status: $label" "ok"
    else
      row FAIL "status: $label" "failed jq: $expr"
    fi
  done
  if echo "$STATUS" | jq -e '.services.handoff_active == true' >/dev/null 2>&1; then
    row PASS "status: handoff daemon reported" "ok"
  elif [ "$EXTRAS_WANTED" = false ]; then
    row PASS "status: handoff daemon reported" "off (opt-in; hold F1 for Transfer mode)"
  else
    row FAIL "status: handoff daemon reported" "failed jq: .services.handoff_active == true"
  fi
  CONNECTED="$(echo "$STATUS" | jq -r '.input.connected // false')"
  if [ "$CONNECTED" = "true" ]; then
    row PASS "input link" "connected"
  else
    row FAIL "input link" "not connected (check the other PC is on)"
  fi
  EDGE="$(echo "$STATUS" | jq -r '.peer.edge // "-"')"
  row PASS "facing edge" "$EDGE -> $PEER_IP"
else
  row FAIL "status --json" "no JSON or jq missing"
fi

if ping -c 1 -W 2 "$PEER_IP" >/dev/null 2>&1; then
  row PASS "ping $PEER_IP" "reply"
else
  row FAIL "ping $PEER_IP" "no reply"
fi

if ss -lun 2>/dev/null | grep -q ':4243 '; then
  row PASS "udp 4243" "listening (handoff offers + discovery)"
elif [ "$EXTRAS_WANTED" = false ]; then
  row PASS "udp 4243" "off (opt-in; hold F1 for Transfer mode)"
else
  row FAIL "udp 4243" "not listening"
fi
if ss -ltn 2>/dev/null | grep -q ':4242 '; then
  if [ "$EXTRAS_WANTED" = true ]; then
    row PASS "tcp 4242" "listening (clipboard and files)"
  else
    row FAIL "tcp 4242" "listening while Transfer mode is off"
  fi
elif [ "$EXTRAS_WANTED" = false ]; then
  row PASS "tcp 4242" "off (clipboard and files are opt-in)"
else
  row FAIL "tcp 4242" "not listening (Transfer mode is on)"
fi

# Discovery: the new build answers its own probe with lm-here-1.
FOUND="$("$LM" discover --json --timeout-ms 800 2>/dev/null | jq -r --arg ip "$PEER_IP" '.pcs[]? | select(.ip==$ip) | "\(.installed) \(.version // "-")"' 2>/dev/null)"
case "$FOUND" in
  "true "*) row PASS "discovery $PEER_IP" "installed $FOUND" ;;
  "") row FAIL "discovery $PEER_IP" "not in list" ;;
  *) row FAIL "discovery $PEER_IP" "seen as: $FOUND (Windows PC may run an old build)" ;;
esac

echo
echo "Summary: $PASS passed, $FAIL failed, $SKIP skipped"
echo "Human checks still needed: pointer both ways, keys, wheel, release hotkey,"
echo "copy/paste text and files both ways, drag window to edge, Send back, reconnect."
[ "$FAIL" -eq 0 ]
