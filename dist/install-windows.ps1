# One-click Windows installer for Lan Mouse.
# Installs C:\Apps\Lan Mouse, starts mouse sharing, creates the Start Lan Mouse
# shortcuts, and adds missing firewall rules for ports 4242 and 4243.
# No credentials are read or stored. Nothing starts at login.
# Usage: powershell -ExecutionPolicy Bypass -File install-windows.ps1 [-NoFirewall]
param(
  [switch]$NoFirewall
)
$ErrorActionPreference = 'Stop'

$InstallDir = 'C:\Apps\Lan Mouse'
$InstallExe = Join-Path $InstallDir 'lan-mouse.exe'
$HandoffExe = Join-Path $InstallDir 'lan-mouse-handoff.exe'
$ScriptDir = $PSScriptRoot
if (-not $ScriptDir) { $ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path }

$Source = $null
foreach ($name in @('lan-mouse-windows-x86_64.exe', 'lan-mouse.exe')) {
  $candidate = Join-Path $ScriptDir $name
  if ((Test-Path -LiteralPath $candidate -PathType Leaf) -and ($candidate -ne $InstallExe)) {
    $Source = $candidate
    break
  }
}
if (-not $Source) {
  Write-Host 'ERROR: cannot find lan-mouse-windows-x86_64.exe next to install-windows.ps1'
  exit 1
}

Write-Host "Installing Lan Mouse from $Source ..."
# handoff update stops old daemons, copies this exe to both installed names,
# checks the bytes, starts basic mouse sharing (window handoff stays off) and
# creates the Start Lan Mouse shortcuts. It never adds a startup entry.
& $Source handoff update
if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $InstallExe -PathType Leaf)) {
  Write-Host 'ERROR: Lan Mouse install failed. Close running Lan Mouse windows and try again.'
  exit 1
}
# Basic mode is forced on: stop any old window handoff process and restart the
# mouse daemon with Transfer mode off even if an old config enabled extras.
Get-Process lan-mouse-handoff -ErrorAction SilentlyContinue | Stop-Process -Force
& $InstallExe start
if ($LASTEXITCODE -ne 0) {
  Write-Host 'ERROR: Lan Mouse basic start failed after install.'
  exit 1
}

function Test-Admin {
  $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
  $principal = New-Object Security.Principal.WindowsPrincipal($identity)
  return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

if (-not $NoFirewall) {
  $rules = @(
    @{ Name = 'Lan Mouse UDP 4242'; Proto = 'UDP'; Port = '4242' },
    @{ Name = 'Lan Mouse TCP 4242'; Proto = 'TCP'; Port = '4242' },
    @{ Name = 'Lan Mouse UDP 4243'; Proto = 'UDP'; Port = '4243' },
    @{ Name = 'Lan Mouse TCP 4243'; Proto = 'TCP'; Port = '4243' }
  )
  $missing = @()
  foreach ($r in $rules) {
    & netsh advfirewall firewall show rule name="$($r.Name)" > $null 2>&1
    if ($LASTEXITCODE -ne 0) { $missing += $r }
  }
  if ($missing.Count -gt 0) {
    $cmds = @()
    foreach ($r in $missing) {
      $cmds += "netsh advfirewall firewall add rule name=`"$($r.Name)`" dir=in action=allow protocol=$($r.Proto) localport=$($r.Port) profile=private,domain"
    }
    if (Test-Admin) {
      $ok = $true
      foreach ($c in $cmds) {
        $out = Invoke-Expression "$c 2>&1"
        if ($LASTEXITCODE -ne 0) { $ok = $false; Write-Host $out }
      }
      if (-not $ok) {
        Write-Host 'Firewall rules were not added. Run these in an Administrator PowerShell once:'
        foreach ($c in $cmds) { Write-Host "  $c" }
      } else {
        Write-Host 'Firewall rules added for ports 4242 and 4243.'
      }
    } else {
      Write-Host 'Firewall rules are missing. A UAC prompt opens once to add them.'
      $script = ($cmds -join '; ') + '; if (-not $?) { exit 1 }'
      try {
        $p = Start-Process -FilePath 'powershell.exe' -Verb RunAs -Wait -PassThru `
          -ArgumentList @('-NoLogo', '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-Command', $script)
        if ($p.ExitCode -ne 0) { throw "elevated firewall command exit $($p.ExitCode)" }
        Write-Host 'Firewall rules added for ports 4242 and 4243.'
      } catch {
        Write-Host 'Firewall rules were not added. Run these in an Administrator PowerShell once:'
        foreach ($c in $cmds) { Write-Host "  $c" }
      }
    }
  }
}

$status = $null
try {
  $status = (& $InstallExe status --json 2>$null | Out-String) | ConvertFrom-Json
} catch { }
Write-Host ''
Write-Host "Lan Mouse is installed at $InstallDir"
if ($status -and $status.services) {
  Write-Host ("Mouse sharing: {0}" -f $(if ($status.services.mouse_active) { 'on' } else { 'off' }))
}
Write-Host 'Start Lan Mouse is on the Desktop and in the Start Menu. Nothing starts at login.'
Write-Host 'Basic mode: mouse and keyboard sharing only. Window handoff and Transfer mode are off.'
Write-Host 'No credentials are stored. Pairing and remote install use your current SSH key or WinRM session only.'
exit 0
