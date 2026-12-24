#!/usr/bin/env bash
# Loopback proof for Lan Mouse on one Linux PC.
# Runs two real lan-mouse daemons on localhost with the dummy capture and
# emulation backends, in separate XDG directories and on ports 14242/14243.
# It never touches the installed service, the real config or the desktop
# clipboard (DISPLAY / WAYLAND_DISPLAY are cleared for the test daemons).
# Checks: startup, peer kill + restart x5, quick-switch keys f1/f2 and refused
# targets, rapid back-and-forth switches (fast edge crossings), 30 s idle,
# graceful restart.
# Usage: scripts/loopback-check.sh [binary]
set -u
BIN="${1:-${LAN_MOUSE_BIN:-target/debug/lan-mouse}}"
[ -x "$BIN" ] || { echo "missing binary: $BIN (run cargo build)" >&2; exit 1; }
BIN="$(readlink -f "$BIN")"
IDLE_SECS="${LOOP_IDLE:-30}"
T=$(mktemp -d /tmp/lmloop.XXXXXX)
echo "test dir: $T"
mkdir -p "$T/a/run" "$T/a/cfg" "$T/b/run" "$T/b/cfg"

cleanup() {
  for w in a b; do
    [ -f "$T/$w/pid" ] && kill -9 "$(cat "$T/$w/pid")" 2>/dev/null
  done
}
trap cleanup EXIT

fp() { openssl x509 -in "$1" -outform DER 2>/dev/null | sha256sum | cut -d' ' -f1 | sed 's/../&:/g;s/:$//'; }
write_cfg() { # dir port peerport peerfp
  cat > "$1/cfg/config.toml" <<EOF
port = $2
capture_backend = "dummy"
emulation_backend = "dummy"
idle_shutdown_minutes = 0
clipboard = true

[authorized_fingerprints]
"$4" = "loop-peer"

[[clients]]
ips = ["127.0.0.1"]
port = $3
position = "left"
activate_on_startup = true
EOF
}
status() {
  local w=$1
  XDG_RUNTIME_DIR="$T/$w/run" WAYLAND_DISPLAY= WAYLAND_SOCKET= DISPLAY= HOME="$T/$w" \
    timeout 2 "$BIN" --config "$T/$w/cfg/config.toml" --cert-path "$T/$w/cert.pem" status --json 2>/dev/null
}
connected() { status "$1" | jq -e '.peers[0].connected == true' >/dev/null 2>&1; }
start() {
  local w=$1
  XDG_RUNTIME_DIR="$T/$w/run" WAYLAND_DISPLAY= WAYLAND_SOCKET= DISPLAY= HOME="$T/$w" \
    LAN_MOUSE_LOG_LEVEL=warn,lan_mouse=info,input_capture=info,input_emulation=warn \
    "$BIN" --config "$T/$w/cfg/config.toml" --cert-path "$T/$w/cert.pem" daemon >> "$T/$w/log" 2>&1 &
  echo $! > "$T/$w/pid"
}
stop_kill() { local w=$1; kill -9 "$(cat "$T/$w/pid")" 2>/dev/null; wait "$(cat "$T/$w/pid")" 2>/dev/null; rm -f "$T/$w/pid"; }
stop_term() { local w=$1; kill -TERM "$(cat "$T/$w/pid")" 2>/dev/null; wait "$(cat "$T/$w/pid")" 2>/dev/null; rm -f "$T/$w/pid"; }
wait_conn() {
  local end=$(( $(date +%s%N) + $2 * 1000000000 ))
  while [ "$(date +%s%N)" -lt "$end" ]; do
    connected "$1" && return 0
    sleep 0.05
  done
  return 1
}
wait_disc() {
  local end=$(( $(date +%s%N) + $2 * 1000000000 ))
  while [ "$(date +%s%N)" -lt "$end" ]; do
    connected "$1" || return 0
    sleep 0.05
  done
  return 1
}
now_ms() { date +%s%3N; }
run_cli() {
  local w=$1; shift
  XDG_RUNTIME_DIR="$T/$w/run" WAYLAND_DISPLAY= WAYLAND_SOCKET= DISPLAY= HOME="$T/$w" \
    timeout 5 "$BIN" --config "$T/$w/cfg/config.toml" --cert-path "$T/$w/cert.pem" "$@" 2>/dev/null
}
captured() { cat "$T/$1/run/lan-mouse-captured" 2>/dev/null || echo 0; }
wait_captured() { # w want secs
  local end=$(( $(date +%s%N) + $3 * 1000000000 ))
  while [ "$(date +%s%N)" -lt "$end" ]; do
    [ "$(captured "$1")" = "$2" ] && return 0
    sleep 0.02
  done
  return 1
}

# First start makes the certificates; then pair both fingerprints.
write_cfg "$T/a" 14242 14243 00
write_cfg "$T/b" 14243 14242 00
start a; sleep 1; stop_term a
start b; sleep 1; stop_term b
FA=$(fp "$T/a/cert.pem"); FB=$(fp "$T/b/cert.pem")
write_cfg "$T/a" 14242 14243 "$FB"
write_cfg "$T/b" 14243 14242 "$FA"

t0=$(now_ms); start a; start b
if wait_conn a 10 && wait_conn b 10; then
  echo "STARTUP both connected in $(( $(now_ms) - t0 )) ms"
else
  echo "STARTUP FAILED"
fi

# --- Quick switch keys ---
sw_ok=0; sw_fail=0
if out=$(run_cli a switch --key f2 --json) && echo "$out" | jq -e '.ok == true and .to == "127.0.0.1"' >/dev/null 2>&1; then
  sw_ok=$((sw_ok+1))
else
  sw_fail=$((sw_fail+1)); echo "SWITCH f2 FAILED: $out"
fi
if wait_captured a 1 3; then cap_a=yes; else cap_a=no; fi
if out=$(run_cli a switch --key f1 --json) && echo "$out" | jq -e '.ok == true' >/dev/null 2>&1; then
  sw_ok=$((sw_ok+1))
else
  sw_fail=$((sw_fail+1)); echo "SWITCH f1 FAILED: $out"
fi
if wait_captured a 0 3; then cap_b=yes; else cap_b=no; fi
echo "SWITCH f2/f1: ok=$sw_ok fail=$sw_fail captured_after_f2=$cap_a back_on_local=$cap_b"

# Refused targets: f3 has no second peer, and an unknown PC name.
if out=$(run_cli a switch --key f3 --json); then rc=0; else rc=$?; fi
if [ "$rc" -ne 0 ] && echo "$out" | jq -e '.ok == false' >/dev/null 2>&1; then f3_refused=yes; else f3_refused=no; fi
if out=$(run_cli a switch --to no-such-pc --json); then rc=0; else rc=$?; fi
if [ "$rc" -ne 0 ] && echo "$out" | jq -e '.ok == false' >/dev/null 2>&1; then bad_refused=yes; else bad_refused=no; fi
echo "SWITCH refused: f3=$f3_refused unknown_pc=$bad_refused"

# --to by peer IP and plain switch back to this PC.
if out=$(run_cli a switch --to 127.0.0.1 --json) && echo "$out" | jq -e '.ok == true' >/dev/null 2>&1 && wait_captured a 1 3; then
  to_ok=yes
else
  to_ok=no
fi
if out=$(run_cli a switch --json) && echo "$out" | jq -e '.ok == true' >/dev/null 2>&1 && wait_captured a 0 3; then
  cycle_ok=yes
else
  cycle_ok=no
fi
echo "SWITCH --to 127.0.0.1=$to_ok plain_return=$cycle_ok"

# --- Rapid back-and-forth switch (fast edge crossings) ---
RAPID=12
rapid_fail=0
for i in $(seq 1 $RAPID); do
  run_cli a switch --key f2 --json >/dev/null 2>&1 || rapid_fail=$((rapid_fail+1))
  sleep 0.03
  run_cli a switch --key f1 --json >/dev/null 2>&1 || rapid_fail=$((rapid_fail+1))
  sleep 0.03
done
# Back-to-back with no pause exercises a return to local before the peer capture begins.
for i in 1 2 3 4 5 6; do
  run_cli a switch --key f2 --json >/dev/null 2>&1 || rapid_fail=$((rapid_fail+1))
  run_cli a switch --key f1 --json >/dev/null 2>&1 || rapid_fail=$((rapid_fail+1))
done
run_cli a switch --key f1 --json >/dev/null 2>&1
if wait_captured a 0 4; then settled=yes; else settled=no; fi
if connected a && connected b; then rapid_conn=yes; else rapid_conn=no; fi
rapid_enter=$(grep -c "quick switch:" "$T/a/log")
rapid_left=$(grep -c "leaving client" "$T/a/log")
rapid_drop=$(grep -c "quick switch: cancelled" "$T/a/log")
echo "RAPID SWITCH ${RAPID}+6 rounds: failures=$rapid_fail settled_local=$settled connected=$rapid_conn switch_log=$rapid_enter leave_log=$rapid_left cancelled_starts=$rapid_drop"

# --- 100 left-right-left edge returns (to the left PC and back to local) ---
RETURNS=100
ret_fail=0
ret_stuck=0
t0=$(now_ms)
for i in $(seq 1 $RETURNS); do
  run_cli a switch --key f2 --json >/dev/null 2>&1 || ret_fail=$((ret_fail+1))
  wait_captured a 1 2 || ret_stuck=$((ret_stuck+1))
  run_cli a switch --key f1 --json >/dev/null 2>&1 || ret_fail=$((ret_fail+1))
  wait_captured a 0 2 || ret_stuck=$((ret_stuck+1))
done
ret_ms=$(( $(now_ms) - t0 ))
if connected a && connected b; then ret_conn=yes; else ret_conn=no; fi
echo "EDGE RETURNS ${RETURNS}x left-right-left: cli_fail=$ret_fail stuck=$ret_stuck connected=$ret_conn total=${ret_ms} ms avg=$((ret_ms / RETURNS)) ms/return"

for i in 1 2 3 4 5; do
  stop_kill b
  if wait_disc a 8; then :; else echo "KILL $i: A did not notice"; fi
  t0=$(now_ms)
  start b
  if wait_conn a 10 && wait_conn b 10; then
    echo "RESTART $i: detected-down then recovered in $(( $(now_ms) - t0 )) ms"
  else
    echo "RESTART $i: FAILED"
  fi
done

before_a=$(grep -c "connecting to" "$T/a/log")
before_b=$(grep -c "connecting to" "$T/b/log")
sleep "$IDLE_SECS"
after_a=$(grep -c "connecting to" "$T/a/log")
after_b=$(grep -c "connecting to" "$T/b/log")
if connected a && connected b; then idle_ok=yes; else idle_ok=no; fi
echo "IDLE ${IDLE_SECS}s: connected=$idle_ok reconnect_attempts_a=$((after_a-before_a)) reconnect_attempts_b=$((after_b-before_b))"

stop_term b
if wait_disc a 8; then echo "TERM down noticed"; else echo "TERM down NOT noticed"; fi
t0=$(now_ms); start b
if wait_conn a 10 && wait_conn b 10; then
  echo "GRACEFUL RESTART recovered in $(( $(now_ms) - t0 )) ms"
else
  echo "GRACEFUL RESTART FAILED"
fi

stop_term a; stop_term b
echo "PANICS: a=$(grep -c panicked "$T/a/log") b=$(grep -c panicked "$T/b/log") (clipboard-watch without a display is expected in this test env)"
echo "logs: $T"
