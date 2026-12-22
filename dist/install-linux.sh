#!/usr/bin/env bash
# One-click Linux installer for Lan Mouse.
# Installs the release files next to this script for the current user:
# ~/.local/bin binaries, desktop entries, systemd user units and login start.
# Usage: ./install-linux.sh [--source DIR] [--no-start] [--help]
set -eu

usage() {
  cat <<'EOF'
Usage: install-linux.sh [--source DIR] [--no-start] [--help]

Installs Lan Mouse for this user from the release files:
  lan-mouse-linux-x86_64 (required), lan-mouse-ui, lan-mouse-command-center.
Copies them to ~/.local/bin, writes systemd user units and desktop entries,
enables Linux login start, and runs `lan-mouse handoff ensure`.

  --source DIR  Folder with the release files (default: folder of this script)
  --no-start    Write files only; do not call systemctl or start services
  -h, --help    Show this help
EOF
}

start=1
src_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --no-start) start=0 ;;
    --source)
      [ "$#" -ge 2 ] || { echo "install-linux: --source needs a folder" >&2; exit 2; }
      shift
      src_dir="$1"
      ;;
    -h|--help) usage; exit 0 ;;
    *) echo "install-linux: unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

home="${HOME:-}"
[ -n "$home" ] || { echo "install-linux: HOME is not set" >&2; exit 1; }
[ -d "$src_dir" ] || { echo "install-linux: source folder not found: $src_dir" >&2; exit 1; }

main_src=""
for name in lan-mouse-linux-x86_64 lan-mouse; do
  if [ -f "$src_dir/$name" ]; then
    main_src="$src_dir/$name"
    break
  fi
done
if [ -z "$main_src" ]; then
  echo "install-linux: cannot find lan-mouse-linux-x86_64 in $src_dir" >&2
  exit 1
fi

bin_dir="$home/.local/bin"
data_dir="${XDG_DATA_HOME:-$home/.local/share}"
config_dir="${XDG_CONFIG_HOME:-$home/.config}"
apps_dir="$data_dir/applications"
unit_dir="$config_dir/systemd/user"
wants_dir="$unit_dir/graphical-session.target.wants"

mkdir -p "$bin_dir" "$apps_dir" "$unit_dir" "$wants_dir"

install -m 0755 "$main_src" "$bin_dir/lan-mouse"
echo "installed lan-mouse"

for name in lan-mouse-ui lan-mouse-command-center; do
  if [ -f "$src_dir/$name" ]; then
    install -m 0755 "$src_dir/$name" "$bin_dir/$name"
    echo "installed $name"
  fi
done

cat > "$bin_dir/lan-mouse-start" <<'LM_START'
#!/bin/sh
exec "$HOME/.local/bin/lan-mouse" handoff ensure
LM_START
chmod 0755 "$bin_dir/lan-mouse-start"

if [ -x "$bin_dir/lan-mouse-ui" ]; then
  cat > "$apps_dir/lan-mouse-ui.desktop" <<LM_DESKTOP
[Desktop Entry]
Type=Application
Name=Lan Mouse Settings
Comment=Mouse, keyboard, clipboard and file sharing over the LAN
Exec=$bin_dir/lan-mouse-ui
Icon=input-mouse
Terminal=false
Categories=Utility;Network;
StartupNotify=true
LM_DESKTOP
fi

if [ -x "$bin_dir/lan-mouse-command-center" ]; then
  cat > "$apps_dir/lan-mouse-command-center.desktop" <<LM_DESKTOP
[Desktop Entry]
Type=Application
Name=Lan Mouse Command Center
Comment=Network and device command center: all PCs, phones, desk messages and local commands
Exec=$bin_dir/lan-mouse-command-center
Icon=input-mouse
Terminal=false
Categories=Utility;Network;
StartupNotify=true
LM_DESKTOP
fi

cat > "$unit_dir/lan-mouse.service" <<'LM_UNIT'
[Unit]
Description=Lan Mouse
# lan mouse needs an active graphical session
After=graphical-session.target
# make sure the service terminates with the graphical session
BindsTo=graphical-session.target

[Service]
ExecStart=%h/.local/bin/lan-mouse daemon
# No automatic restart: an idle shutdown stays off until the next login.
Restart=no

[Install]
WantedBy=graphical-session.target
LM_UNIT

cat > "$unit_dir/lan-mouse-handoff.service" <<'LM_UNIT'
[Unit]
Description=Lan Mouse Window Handoff
After=graphical-session.target
BindsTo=graphical-session.target

[Service]
ExecStart=%h/.local/bin/lan-mouse handoff daemon
# Only runs while extras / handoff are turned on; never starts at login.
Restart=no
LM_UNIT

# Linux mouse sharing starts at graphical login; handoff stays off until extras are on.
ln -sfn "$unit_dir/lan-mouse.service" "$wants_dir/lan-mouse.service"
rm -f "$wants_dir/lan-mouse-handoff.service"
for target in default.target multi-user.target; do
  rm -f "$unit_dir/$target.wants/lan-mouse.service" "$unit_dir/$target.wants/lan-mouse-handoff.service"
done

if [ "$start" -eq 0 ]; then
  echo "Lan Mouse is installed. Start it with: lan-mouse handoff ensure"
  exit 0
fi

systemctl --user daemon-reload >/dev/null 2>&1 || true
systemctl --user disable lan-mouse-handoff.service >/dev/null 2>&1 || true
"$bin_dir/lan-mouse" handoff ensure

# Add only the Lan Mouse ports when ufw is active. Never ask for a password here.
if command -v ufw >/dev/null 2>&1; then
  status="$(ufw status 2>/dev/null || true)"
  if printf '%s\n' "$status" | grep -q "Status: active"; then
    for rule in "4242/udp" "4242/tcp" "4243/udp" "4243/tcp"; do
      if printf '%s\n' "$status" | grep -qE "^${rule}[[:space:]]+ALLOW"; then
        continue
      fi
      sudo -n ufw allow "$rule" >/dev/null 2>&1 || echo "firewall needs one manual rule: ufw allow $rule"
    done
  fi
fi

echo "Lan Mouse is installed and started."
