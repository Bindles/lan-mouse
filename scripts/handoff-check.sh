#!/usr/bin/env bash
# Lan Mouse 1.0 smoke check (Linux side).
# Checks services, ports, config and window list. Safe: opens no windows.
set -u
fail=0
ok() { printf 'OK    %s\n' "$1"; }
bad() { printf 'FAIL  %s\n' "$1"; fail=1; }

bin="${LAN_MOUSE_BIN:-$HOME/.local/bin/lan-mouse}"
[ -x "$bin" ] || bin="$(command -v lan-mouse || true)"
if [ -z "$bin" ] || [ ! -x "$bin" ]; then
  bad "lan-mouse binary not found"
  exit 1
fi
ok "binary: $bin"

for svc in lan-mouse.service lan-mouse-handoff.service; do
  if systemctl --user is-active --quiet "$svc"; then
    ok "service active: $svc"
  else
    bad "service not active: $svc"
  fi
done

if ss -ltn 2>/dev/null | grep -q ':4242 '; then
  ok "TCP 4242 listening (mouse daemon)"
else
  bad "TCP 4242 not listening"
fi
if ss -lun 2>/dev/null | grep -q ':4243 '; then
  ok "UDP 4243 bound (handoff offers)"
else
  bad "UDP 4243 not bound"
fi

cfg_out="$("$bin" handoff config 2>&1)"
if [ $? -eq 0 ] && printf '%s' "$cfg_out" | grep -q '^edge: '; then
  peer="$(printf '%s\n' "$cfg_out" | sed -n 's/^peer: Some("\(.*\)")$/\1/p')"
  edge="$(printf '%s\n' "$cfg_out" | sed -n 's/^edge: //p')"
  if [ -n "$peer" ]; then
    ok "peer: $peer, edge: $edge"
  else
    bad "no peer IP resolved in handoff config"
  fi
else
  bad "handoff config failed: $cfg_out"
fi

if "$bin" handoff list >/dev/null 2>&1; then
  ok "hyprctl window list works"
else
  bad "hyprctl window list failed"
fi

if [ "$fail" -eq 0 ]; then
  echo "All Linux smoke checks passed."
else
  echo "Some checks failed."
fi
exit "$fail"
