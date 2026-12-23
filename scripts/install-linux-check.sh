#!/usr/bin/env bash
# Check for dist/install-linux.sh and scripts/package-linux.sh.
# Uses a temp HOME and fake binaries; never touches the real home or services.
set -u
fail=0
ok() { printf 'OK    %s\n' "$1"; }
bad() { printf 'FAIL  %s\n' "$1"; fail=1; }

repo="$(cd "$(dirname "$0")/.." && pwd)"
installer="$repo/dist/install-linux.sh"
packager="$repo/scripts/package-linux.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

home="$tmp/home"
fake_src="$tmp/release"
fake_bin="$tmp/bin"
mkdir -p "$home" "$fake_src" "$fake_bin"

cat > "$fake_src/lan-mouse-linux-x86_64" <<'EOF'
#!/bin/sh
printf '%s\n' "$*" >> "$HOME/handoff-calls"
exit 0
EOF
printf '#!/bin/sh\nexit 0\n' > "$fake_src/lan-mouse-ui"
printf '#!/bin/sh\nexit 0\n' > "$fake_src/lan-mouse-command-center"
chmod 0755 "$fake_src"/lan-mouse-*

cat > "$fake_bin/systemctl" <<'EOF'
#!/bin/sh
printf '%s\n' "$*" >> "$HOME/systemctl-calls"
exit 0
EOF
cat > "$fake_bin/sudo" <<'EOF'
#!/bin/sh
printf '%s\n' "$*" >> "$HOME/sudo-calls"
exit 1
EOF
cat > "$fake_bin/ufw" <<'EOF'
#!/bin/sh
if [ "${1:-}" = "status" ]; then
  printf 'Status: active\n'
  printf '4242/udp                   ALLOW       Anywhere\n'
  printf '4242/tcp                   ALLOW       Anywhere\n'
  printf '4243/udp                   ALLOW       Anywhere\n'
  printf '4243/tcp                   ALLOW       Anywhere\n'
fi
EOF
chmod 0755 "$fake_bin"/*

# 1. Write files only; no systemctl, no handoff ensure.
out="$(HOME="$home" XDG_DATA_HOME="$home/.local/share" XDG_CONFIG_HOME="$home/.config" bash "$installer" --source "$fake_src" --no-start 2>&1)"
if [ $? -eq 0 ]; then ok "install --no-start exits 0"; else bad "install --no-start: $out"; fi
for f in lan-mouse lan-mouse-ui lan-mouse-command-center lan-mouse-start; do
  if [ -x "$home/.local/bin/$f" ]; then ok "installed $f"; else bad "missing $f"; fi
done
if grep -q "Exec=$home/.local/bin/lan-mouse-ui" "$home/.local/share/applications/lan-mouse-ui.desktop" 2>/dev/null; then
  ok "settings desktop entry uses this home"
else
  bad "settings desktop entry missing or wrong path"
fi
if grep -q "Exec=$home/.local/bin/lan-mouse-command-center" "$home/.local/share/applications/lan-mouse-command-center.desktop" 2>/dev/null; then
  ok "command center desktop entry uses this home"
else
  bad "command center desktop entry missing or wrong path"
fi
if [ -f "$home/.config/systemd/user/lan-mouse.service" ] && [ -f "$home/.config/systemd/user/lan-mouse-handoff.service" ]; then
  ok "systemd units written"
else
  bad "systemd units missing"
fi
if [ -f "$home/.config/systemd/user/lan-mouse-wake.service" ] && [ -f "$home/.config/systemd/user/lan-mouse-wake.timer" ]; then
  ok "wake timer units written"
else
  bad "wake timer units missing"
fi
if [ -f "$home/.config/systemd/user/lan-mouse-helper.service" ] && grep -q 'helper serve' "$home/.config/systemd/user/lan-mouse-helper.service"; then
  ok "helper unit template written"
else
  bad "helper unit template missing"
fi
if [ -e "$home/.config/systemd/user/graphical-session.target.wants/lan-mouse-helper.service" ]; then
  bad "helper unit must not start at login"
else
  ok "helper unit is not enabled at login"
fi
link="$home/.config/systemd/user/graphical-session.target.wants/lan-mouse.service"
if [ -L "$link" ] && [ "$(readlink "$link")" = "$home/.config/systemd/user/lan-mouse.service" ]; then
  ok "login start symlink points to the mouse unit"
else
  bad "login start symlink missing or wrong"
fi
wake_link="$home/.config/systemd/user/graphical-session.target.wants/lan-mouse-wake.timer"
if [ -L "$wake_link" ] && [ "$(readlink "$wake_link")" = "$home/.config/systemd/user/lan-mouse-wake.timer" ]; then
  ok "login wake symlink points to the wake timer"
else
  bad "login wake symlink missing or wrong"
fi
if grep -qx 'OnUnitActiveSec=30s' "$home/.config/systemd/user/lan-mouse-wake.timer" && grep -qx 'Unit=lan-mouse-wake.service' "$home/.config/systemd/user/lan-mouse-wake.timer"; then
  ok "wake timer runs every 30 seconds"
else
  bad "wake timer schedule wrong"
fi
if [ -e "$home/.config/systemd/user/graphical-session.target.wants/lan-mouse-handoff.service" ]; then
  bad "handoff unit must not start at login"
else
  ok "handoff unit is not enabled at login"
fi
if [ -e "$home/handoff-calls" ] || [ -e "$home/systemctl-calls" ]; then
  bad "--no-start must not start services or call systemctl"
else
  ok "--no-start does not start anything"
fi

# 2. Start path with fake systemctl and ufw; all firewall rules exist so sudo stays unused.
out="$(HOME="$home" XDG_DATA_HOME="$home/.local/share" XDG_CONFIG_HOME="$home/.config" PATH="$fake_bin:$PATH" bash "$installer" --source "$fake_src" 2>&1)"
if [ $? -eq 0 ]; then ok "install with start exits 0"; else bad "install with start: $out"; fi
if grep -qx "start" "$home/handoff-calls" 2>/dev/null; then
  ok "installer runs lan-mouse start"
else
  bad "lan-mouse start was not called"
fi
if grep -q 'lan-mouse" start' "$home/.local/bin/lan-mouse-start"; then
  ok "mouse unit restarts after a crash"
else
  bad "mouse unit restart policy missing"
fi
if grep -q 'lan-mouse" start' "$home/.local/bin/lan-mouse-start"; then
  ok "start launcher uses lan-mouse start"
else
  bad "start launcher does not call lan-mouse start"
fi
if [ -s "$home/systemctl-calls" ]; then
  ok "installer calls systemctl --user"
else
  bad "systemctl was not called"
fi
if grep -qx -- '--user start lan-mouse-wake.timer' "$home/systemctl-calls" 2>/dev/null; then
  ok "installer starts the wake timer"
else
  bad "wake timer was not started"
fi
if [ -e "$home/sudo-calls" ]; then
  bad "existing firewall rules must not call sudo"
else
  ok "existing firewall rules do not call sudo"
fi
if printf '%s' "$out" | grep -q "firewall needs one manual rule"; then
  bad "unexpected firewall warning when all rules exist"
else
  ok "no firewall warning when all rules exist"
fi

# 3. Missing firewall rule prints one manual line and never hangs on sudo.
cat > "$fake_bin/ufw" <<'EOF'
#!/bin/sh
if [ "${1:-}" = "status" ]; then
  printf 'Status: active\n'
  printf '4242/udp                   ALLOW       Anywhere\n'
fi
EOF
out="$(HOME="$home" XDG_DATA_HOME="$home/.local/share" XDG_CONFIG_HOME="$home/.config" PATH="$fake_bin:$PATH" bash "$installer" --source "$fake_src" 2>&1)"
if printf '%s' "$out" | grep -q "ufw allow 4242/tcp" && ! printf '%s' "$out" | grep -q "ufw allow 4242/udp"; then
  ok "only missing firewall rules are printed"
else
  bad "firewall rule check wrong: $out"
fi

# 4. Package tarball builds and contains the installer plus binaries.
tarball="$tmp/lan-mouse-linux-x86_64.tar.gz"
cp "$installer" "$fake_src/install-linux.sh"
out="$(bash "$packager" --dist "$fake_src" --out "$tarball" 2>&1)"
if [ $? -eq 0 ] && [ -f "$tarball" ]; then ok "package script builds tarball"; else bad "package: $out"; fi
listing="$(tar -tzf "$tarball" 2>/dev/null)"
for f in ./install-linux.sh ./lan-mouse-linux-x86_64; do
  if printf '%s\n' "$listing" | grep -qx "$f"; then ok "tarball has $f"; else bad "tarball missing $f"; fi
done
pkg_home="$tmp/pkg-home"
mkdir -p "$pkg_home" "$tmp/unpack"
if tar -C "$tmp/unpack" -xzf "$tarball" && HOME="$pkg_home" XDG_DATA_HOME="$pkg_home/.local/share" XDG_CONFIG_HOME="$pkg_home/.config" "$tmp/unpack/install-linux.sh" --no-start >/dev/null 2>&1; then
  ok "unpacked installer runs"
else
  bad "unpacked installer failed"
fi

if [ "$fail" -eq 0 ]; then
  echo "All install checks passed."
else
  echo "Some install checks failed."
fi
exit "$fail"
