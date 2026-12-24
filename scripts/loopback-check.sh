#!/usr/bin/env bash
# Loopback proof for Lan Mouse on one Linux PC.
# Runs two real lan-mouse daemons on localhost with the dummy capture and
# emulation backends, in separate XDG directories and on ports 14242/14243.
# It never touches the installed service, the real config or the desktop
# clipboard (DISPLAY / WAYLAND_DISPLAY are cleared for the test daemons).
# Checks: startup, peer kill + restart x5, 30 s idle, graceful restart.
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
