#!/usr/bin/env bash
# Check for dist/install-windows.ps1 and scripts/package-windows.sh.
# Uses a temp folder and a fake exe; never runs Windows commands or touches
# the real home.
set -u
fail=0
ok() { printf 'OK    %s\n' "$1"; }
bad() { printf 'FAIL  %s\n' "$1"; fail=1; }

repo="$(cd "$(dirname "$0")/.." && pwd)"
installer="$repo/dist/install-windows.ps1"
wrapper="$repo/dist/install-windows.cmd"
packager="$repo/scripts/package-windows.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

for f in "$installer" "$wrapper" "$packager"; do
  if [ -f "$f" ]; then ok "file $(basename "$f")"; else bad "missing $f"; fi
done

if grep -q "handoff update" "$installer"; then
  ok "installer calls handoff update"
else
  bad "installer does not call handoff update"
fi
if grep -qF 'Test-Path -LiteralPath $InstallExe' "$installer"; then
  ok "installer checks the installed exe"
else
  bad "installer does not check the installed exe"
fi
if grep -q "netsh advfirewall firewall add rule" "$installer"; then
  ok "installer adds missing firewall rules"
else
  bad "installer has no firewall rule add"
fi
if grep -q "Port = '4244'" "$installer"; then
  ok "installer opens TCP 4244 for the helper"
else
  bad "installer does not open TCP 4244 for the helper"
fi
if grep -qiE "convertto-securestring|get-credential|cmdkey|password" "$installer"; then
  bad "installer must not ask for or store credentials"
else
  ok "installer stores no credentials"
fi
if grep -q "Apps\\\\Lan Mouse" "$installer"; then
  ok "installer uses the C:\\Apps\\Lan Mouse folder"
else
  bad "installer install folder wrong"
fi

if command -v pwsh >/dev/null 2>&1; then
  if pwsh -NoLogo -NoProfile -NonInteractive -Command "\$t=\$null;\$e=\$null;[void][System.Management.Automation.Language.Parser]::ParseFile('$installer',[ref]\$t,[ref]\$e);if(\$e.Count -gt 0){\$e|ForEach-Object{Write-Host \$_};exit 1}" >/dev/null 2>&1; then
    ok "PowerShell syntax parses"
  else
    bad "PowerShell syntax error"
  fi
else
  echo "SKIP  pwsh not found; PowerShell syntax check skipped"
fi

fake="$tmp/release"
mkdir -p "$fake"
cp "$installer" "$wrapper" "$fake/"
printf 'fake windows exe\n' > "$fake/lan-mouse-windows-x86_64.exe"
zipfile="$tmp/lan-mouse-windows-x86_64.zip"
out="$(bash "$packager" --dist "$fake" --out "$zipfile" 2>&1)"
if [ $? -eq 0 ] && [ -f "$zipfile" ]; then ok "package script builds zip"; else bad "package: $out"; fi
listing="$(unzip -Z1 "$zipfile" 2>/dev/null)"
for f in lan-mouse-windows-x86_64.exe install-windows.ps1 install-windows.cmd; do
  if printf '%s\n' "$listing" | grep -qx "$f"; then ok "zip has $f"; else bad "zip missing $f"; fi
done

launcher="$repo/dist/desk-launcher/desk-launcher.ps1"
if [ -f "$launcher" ]; then ok "file desk-launcher.ps1"; else bad "missing $launcher"; fi
if grep -q "handoff ensure" "$launcher"; then
  bad "desk launcher must not call handoff ensure"
else
  ok "desk launcher keeps handoff off (no handoff ensure)"
fi
if grep -qF '& $LanMouseExe start' "$launcher"; then
  ok "desk launcher uses basic start"
else
  bad "desk launcher does not use basic start"
fi
if command -v pwsh >/dev/null 2>&1; then
  if pwsh -NoLogo -NoProfile -NonInteractive -Command "\$t=\$null;\$e=\$null;[void][System.Management.Automation.Language.Parser]::ParseFile('$launcher',[ref]\$t,[ref]\$e);if(\$e.Count -gt 0){\$e|ForEach-Object{Write-Host \$_};exit 1}" >/dev/null 2>&1; then
    ok "desk launcher PowerShell syntax parses"
  else
    bad "desk launcher PowerShell syntax error"
  fi
else
  echo "SKIP  pwsh not found; desk launcher PowerShell syntax check skipped"
fi

if [ "$fail" -eq 0 ]; then
  echo "All Windows installer checks passed."
else
  echo "Some Windows installer checks failed."
fi
exit "$fail"
