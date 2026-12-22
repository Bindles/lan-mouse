# Lan Mouse two-PC check (Windows side). Read-only.
# Checks the installed exes, services, ports, status JSON and the facing peer.
# No synthetic mouse or keyboard input.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\two-pc-check.ps1 [-PeerIp 10.0.0.157]
param([string]$PeerIp = "10.0.0.157")
$ErrorActionPreference = "Continue"
$pass = 0; $fail = 0
function Row($state, $name, $detail) {
  "{0,-5} {1,-28} {2}" -f $state, $name, $detail
  if ($state -eq "PASS") { $script:pass++ } else { $script:fail++ }
}
$exe = "C:\Apps\Lan Mouse\lan-mouse.exe"
if (Test-Path $exe) { Row PASS "binary" $exe } else { Row FAIL "binary" "missing $exe" }
$procs = Get-CimInstance Win32_Process -Filter "Name = 'lan-mouse.exe' OR Name = 'lan-mouse-handoff.exe'" -ErrorAction SilentlyContinue
$mouseProc = $procs | Where-Object { $_.Name -eq 'lan-mouse.exe' -and $_.CommandLine -notmatch 'handoff' }
$handoffProc = $procs | Where-Object { $_.Name -eq 'lan-mouse-handoff.exe' -or $_.CommandLine -match 'handoff' }
# Basic mode: only Transfer mode (the runtime extras flag) allows clipboard,
# files, handoff and their ports. Old config true values are ignored.
$extrasOn = $false
try { $extrasOn = ((& $exe extras status --json 2>$null | Out-String) | ConvertFrom-Json).extras -eq $true } catch {}
if ($mouseProc) { Row PASS "process lan-mouse" "running" }
else { Row FAIL "process lan-mouse" "not running (run: lan-mouse.exe start)" }
if ($extrasOn) {
  if ($handoffProc) { Row PASS "process handoff" "running (Transfer mode on)" }
  else { Row FAIL "process handoff" "not running while Transfer mode is on" }
} elseif ($handoffProc) {
  Row FAIL "process handoff" "running while Transfer mode is off (run: lan-mouse.exe start)"
} else {
  Row PASS "process handoff" "off (only on in Transfer mode)"
}
$statusText = & $exe status --json 2>$null | Out-String
try {
  $s = $statusText | ConvertFrom-Json
  if ($s.schema -eq 1 -or $s.schema -eq 2) { Row PASS "status schema" "$($s.schema)" } else { Row FAIL "status schema" "$($s.schema)" }
  if ($s.self_fingerprint) { Row PASS "self_fingerprint" "present" } else { Row FAIL "self_fingerprint" "missing" }
  if ($s.services.mouse_active) { Row PASS "mouse daemon" "active" } else { Row FAIL "mouse daemon" "stopped" }
  if ($extrasOn) {
    if ($s.services.handoff_active) { Row PASS "handoff daemon" "active" } else { Row FAIL "handoff daemon" "stopped while Transfer mode is on" }
  } elseif ($s.services.handoff_active) {
    Row FAIL "handoff daemon" "active while Transfer mode is off"
  } else {
    Row PASS "handoff daemon" "off (only on in Transfer mode)"
  }
  if ($s.input.connected) { Row PASS "input link" "connected" } else { Row FAIL "input link" "not connected" }
  if ($s.peer) { Row PASS "peer" "$($s.peer.name) $($s.peer.ip) edge $($s.peer.edge)" } else { Row FAIL "peer" "not configured" }
} catch {
  Row FAIL "status --json" "not valid JSON"
}
if (Test-Connection -ComputerName $PeerIp -Count 1 -Quiet -ErrorAction SilentlyContinue) { Row PASS "ping $PeerIp" "reply" } else { Row FAIL "ping $PeerIp" "no reply" }
$udp = Get-NetUDPEndpoint -LocalPort 4243 -ErrorAction SilentlyContinue
if ($udp) {
  if ($extrasOn) { Row PASS "udp 4243" "listening" } else { Row FAIL "udp 4243" "listening while Transfer mode is off" }
} elseif ($extrasOn) { Row FAIL "udp 4243" "not listening (Transfer mode is on)" }
else { Row PASS "udp 4243" "off (only on in Transfer mode)" }
$tcp = Get-NetTCPConnection -LocalPort 4242 -State Listen -ErrorAction SilentlyContinue
if ($tcp) {
  if ($extrasOn) { Row PASS "tcp 4242" "listening" } else { Row FAIL "tcp 4242" "listening while Transfer mode is off" }
} elseif ($extrasOn) { Row FAIL "tcp 4242" "not listening (Transfer mode is on)" }
else { Row PASS "tcp 4242" "off (only on in Transfer mode)" }
""
"Summary: $pass passed, $fail failed"
"Human checks still needed: pointer both ways, keys, wheel, release hotkey, Ctrl+V,"
"copy files both ways, drag window to edge, Send back, reconnect."
if ($fail -ne 0) { exit 1 }
