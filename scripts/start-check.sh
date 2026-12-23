#!/usr/bin/env bash
# Prove on this PC that Lan Mouse starts clean (basic mouse, keyboard and
# clipboard only) and connects to the other PC.
#
# Runs the real installed `lan-mouse start` and checks the user service,
# connection, handoff-off state and idle capture marker.
set -u
fail=0
ok() { printf 'OK    %s\n' "$1"; }
bad() { printf 'FAIL  %s\n' "$1"; fail=1; }

runtime="${XDG_RUNTIME_DIR:-/tmp}"
lm="${LAN_MOUSE_BIN:-$HOME/.local/bin/lan-mouse}"
if [ ! -x "$lm" ]; then
  lm="$(command -v lan-mouse 2>/dev/null || true)"
fi
if [ -z "$lm" ] || [ ! -x "$lm" ]; then
  echo "FAIL  lan-mouse binary not found (install it or set LAN_MOUSE_BIN)"
  exit 1
fi
echo "Using $lm"

echo "== start =="
if "$lm" start; then
  ok "lan-mouse start exits 0"
else
  bad "lan-mouse start failed"
  exit 1
fi

check_json() {
  "$lm" status --json 2>/dev/null | python3 -c '
import json, sys
try:
    d = json.load(sys.stdin)
except Exception:
    sys.exit(1)
checks = [
    d.get("services", {}).get("mouse_active") is True,
    d.get("services", {}).get("handoff_active") is False,
    d.get("input", {}).get("connected") is True,
    d.get("extras") is False,
    d.get("game_mode") is False,
    d.get("handoff", {}).get("active") is False,
    d.get("transfer", {}).get("enabled") is True,
    d.get("transfer", {}).get("clipboard") is True,
    d.get("transfer", {}).get("files") is False,
]
sys.exit(0 if all(checks) else 1)
'
}

enabled="$(systemctl --user is-enabled lan-mouse.service 2>/dev/null || true)"
if [ "$enabled" = "enabled" ]; then
  ok "lan-mouse.service is enabled for boot/login"
else
  bad "lan-mouse.service is not enabled (got: ${enabled:-unknown})"
fi

active="$(systemctl --user is-active lan-mouse.service 2>/dev/null || true)"
if [ "$active" = "active" ]; then
  ok "lan-mouse.service is active"
else
  bad "lan-mouse.service is not active (got: ${active:-unknown})"
fi

handoff_state="$(systemctl --user is-active lan-mouse-handoff.service 2>/dev/null || true)"
if [ "$handoff_state" != "active" ] && [ "$handoff_state" != "activating" ]; then
  ok "window handoff service is stopped (${handoff_state:-inactive})"
else
  bad "window handoff service is running: $handoff_state"
fi

if ps -eo comm=,args= | awk '$1 ~ /^lan-mouse/ && $0 ~ /handoff/ { found = 1 } END { exit !found }'; then
  bad "a lan-mouse handoff process is still running"
else
  ok "no handoff process is running"
fi

if "$lm" extras on >/dev/null 2>&1; then
  bad "extras on without --confirm succeeded"
else
  ok "window handoff/Transfer mode on without --confirm is refused"
fi
if "$lm" extras toggle >/dev/null 2>&1; then
  bad "extras toggle without --confirm succeeded"
else
  ok "window handoff/Transfer mode toggle without --confirm is refused"
fi
if [ -e "$runtime/lan-mouse-extras-by" ] || [ "$(cat "$runtime/lan-mouse-extras" 2>/dev/null || echo 0)" = "1" ]; then
  bad "an unconfirmed extras request changed state"
else
  ok "unconfirmed requests leave window handoff OFF"
fi

echo "== connect (up to 20 s) =="
deadline=$((SECONDS + 20))
connected=0
while [ "$SECONDS" -lt "$deadline" ]; do
  if check_json; then
    connected=1
    break
  fi
  sleep 1
done
if [ "$connected" -eq 1 ]; then
  peer="$("$lm" status --json 2>/dev/null | python3 -c 'import json,sys; d=json.load(sys.stdin); ps=d.get("peers") or []; p=next((x for x in ps if x.get("connected")), None) or d.get("peer") or {}; print("{} on {} edge".format(p.get("name") or p.get("ip") or "peer", p.get("edge") or "?"))' 2>/dev/null || true)"
  ok "connected to ${peer:-peer}; basic mode with clipboard (no handoff/Transfer mode/game mode)"
else
  bad "not connected in basic mode within 20 s"
  "$lm" status || true
fi

human="$("$lm" status 2>/dev/null || true)"
if printf '%s\n' "$human" | grep -q 'Connection: CONNECTED'; then
  ok "status shows Connection: CONNECTED"
else
  bad "status does not show Connection: CONNECTED"
  printf '%s\n' "$human"
fi

if ss -lun 2>/dev/null | grep -q ':4242 '; then
  ok "UDP 4242 is listening"
else
  bad "UDP 4242 is not listening"
fi

if printf '%s\n' "$human" | grep -q 'Clipboard: on'; then
  ok "status shows Clipboard: on"
else
  bad "status does not show Clipboard: on"
  printf '%s\n' "$human"
fi

if ss -ltn 2>/dev/null | grep -q ':4242 '; then
  ok "TCP 4242 clipboard share link is listening"
else
  bad "TCP 4242 clipboard share link is not listening"
fi
if ss -ltn 2>/dev/null | grep -q ':8787 '; then
  bad "phone page port 8787 is listening"
else
  ok "phone page is stopped (port 8787 closed)"
fi
if ss -lun 2>/dev/null | grep -q ':4243 '; then
  bad "UDP 4243 handoff offers are listening"
else
  ok "window handoff offers are stopped (UDP 4243 closed)"
fi

echo "== idle check (3 s) =="
sleep 3
if check_json; then
  ok "still connected to basic mode while idle"
else
  bad "connection or basic mode changed while idle"
  "$lm" status || true
fi
captured="$(cat "$runtime/lan-mouse-captured" 2>/dev/null || echo 0)"
if [ "$captured" != "1" ]; then
  ok "pointer is not captured while idle (capture marker: $captured)"
else
  bad "pointer capture marker is still 1 while idle"
fi
extras="$(cat "$runtime/lan-mouse-extras" 2>/dev/null || echo 0)"
if [ "$extras" != "1" ]; then
  ok "Transfer mode is off (extras marker: $extras)"
else
  bad "Transfer mode marker is still 1"
fi
if [ ! -e "$runtime/lan-mouse-extras-by" ]; then
  ok "no window handoff confirmation record is left after start"
else
  bad "window handoff confirmation record still exists after start"
fi
left_value=""
if [ -e "$runtime/lan-mouse-left" ]; then
  left_value="$(tr -d '[:space:]' < "$runtime/lan-mouse-left" 2>/dev/null || true)"
fi
if [ ! -e "$runtime/lan-mouse-left" ] || [ "$left_value" = "0" ]; then
  ok "no stuck left-button marker"
else
  bad "stale lan-mouse-left marker exists (value: ${left_value:-empty})"
fi
if [ ! -e "$runtime/lan-mouse-drop" ]; then
  ok "no stale lan-mouse-drop marker"
else
  bad "stale lan-mouse-drop marker exists"
fi

echo
if [ "$fail" -eq 0 ]; then
  echo "All basic start checks passed."
else
  echo "Some basic start checks failed."
fi
exit "$fail"
