# Desk Launcher for Windows (draft for windows-buffy to verify on ASUS-TUF-Z790).
# One place to open and keep up to date Lan Mouse, BuffDeck and ProjMap.
# Usage:
#   desk-launcher.ps1 status [--json]
#   desk-launcher.ps1 open <app>
#   desk-launcher.ps1 update [<app>|all]
#   desk-launcher.ps1 sync
#   desk-launcher.ps1 where
# App ids: lan-mouse, buffdeck, projmap.
# Lan Mouse runs on Windows. BuffDeck and ProjMap are Linux-only today and are
# listed as "unsupported" on Windows.

$ErrorActionPreference = 'SilentlyContinue'

$AppIds = @('lan-mouse', 'buffdeck', 'projmap')
$LanMouseDir = 'C:\Apps\Lan Mouse'
$LanMouseExe = Join-Path $LanMouseDir 'lan-mouse.exe'
$LanMouseHandoffExe = Join-Path $LanMouseDir 'lan-mouse-handoff.exe'
$DownloadDir = Join-Path $HOME 'Downloads\Lan Mouse'
$SourceDist = Join-Path $HOME 'Work\lan-mouse\dist'

function Get-Sha([string]$Path) {
  if (Test-Path -LiteralPath $Path -PathType Leaf) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLower()
  }
  return ''
}

function Short-Sha([string]$Sha) {
  if ($Sha.Length -ge 12) { return $Sha.Substring(0, 12) }
  return $Sha
}

function Get-LatestExe {
  $cands = @()
  if (Test-Path -LiteralPath $DownloadDir) {
    $cands += Get-ChildItem -LiteralPath $DownloadDir -Filter 'lan-mouse-windows-x86_64*.exe' -File
  }
  $src = Join-Path $SourceDist 'lan-mouse-windows-x86_64.exe'
  if (Test-Path -LiteralPath $src -PathType Leaf) { $cands += Get-Item -LiteralPath $src }
  if ($cands.Count -eq 0) { return $null }
  return ($cands | Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName
}

function Get-InstalledVersion([string]$Exe) {
  if (Test-Path -LiteralPath $Exe -PathType Leaf) {
    $v = (& $Exe --version 2>$null | Select-Object -First 1)
    if ($v) { return $v.Trim() }
  }
  return ''
}

function Get-AppInfo([string]$Id) {
  $name = switch ($Id) { 'lan-mouse' { 'Lan Mouse' } 'buffdeck' { 'BuffDeck' } 'projmap' { 'ProjMap' } }
  if ($Id -ne 'lan-mouse') {
    return [ordered]@{
      id = $Id; name = $name; installed = $false; version = ''; path = '';
      latest = ''; state = 'unsupported'; note = 'Linux only'
    }
  }
  $installed = (Test-Path -LiteralPath $LanMouseExe -PathType Leaf)
  $instSha = Get-Sha $LanMouseExe
  $latestFile = Get-LatestExe
  $latestSha = if ($latestFile) { Get-Sha $latestFile } else { '' }
  $state = 'missing'; $note = 'no exe found'
  if ($installed) {
    if ($latestSha -and $instSha -ne $latestSha) { $state = 'update'; $note = 'new build available' }
    else { $state = 'ok'; $note = 'latest' }
  } elseif ($latestSha) {
    $state = 'update'; $note = 'not installed; run: desk-launcher.ps1 update lan-mouse'
  }
  return [ordered]@{
    id = 'lan-mouse'; name = $name; installed = $installed;
    version = (Get-InstalledVersion $LanMouseExe); path = $LanMouseExe;
    latest = (Short-Sha $latestSha); state = $state; note = $note
  }
}

function Show-Status([bool]$AsJson) {
  $apps = @()
  foreach ($id in $AppIds) { $apps += Get-AppInfo $id }
  if ($AsJson) {
    $doc = [ordered]@{ schema = 1; host = $env:COMPUTERNAME; os = 'windows'; apps = $apps }
    return ($doc | ConvertTo-Json -Depth 5 -Compress)
  }
  '{0,-12} {1,-9} {2,-14} {3}' -f 'APP', 'STATE', 'VERSION', 'NOTE'
  foreach ($a in $apps) {
    $ver = if ($a.version) { $a.version } else { '?' }
    '{0,-12} {1,-9} {2,-14} {3}' -f $a.id, $a.state, $ver, $a.note
  }
}

function Open-App([string]$Id) {
  if ($Id -ne 'lan-mouse') {
    if ($Id -in @('buffdeck', 'projmap')) { Write-Output "$Id is Linux only."; return 0 }
    Write-Output 'open needs an app: lan-mouse'; return 2
  }
  if (-not (Test-Path -LiteralPath $LanMouseExe -PathType Leaf)) {
    Write-Output 'lan-mouse is not installed; run: desk-launcher.ps1 update lan-mouse'; return 1
  }
  # Basic start only: mouse, keyboard and clipboard. Window handoff and
  # Transfer mode stay off until they are turned on in Options or with
  # `lan-mouse extras on --confirm`.
  & $LanMouseExe start | Out-Null
  Write-Output 'Lan Mouse started: mouse, keyboard and clipboard sharing.'
  return 0
}

function Update-LanMouse {
  $latestFile = Get-LatestExe
  if (-not $latestFile) {
    Write-Output 'lan-mouse: no built exe found in the download folder or source dist folder.'
    return 1
  }
  $latestSha = Get-Sha $latestFile
  if ((Test-Path -LiteralPath $LanMouseExe -PathType Leaf) -and ((Get-Sha $LanMouseExe) -eq $latestSha)) {
    Write-Output "lan-mouse: already latest ($(Short-Sha $latestSha))"
    return 0
  }
  # Stop old daemons (including any old handoff watcher), copy both exes, then
  # run basic start so window handoff stays off.
  Get-Process lan-mouse, lan-mouse-handoff -ErrorAction SilentlyContinue | Stop-Process -Force
  New-Item -ItemType Directory -Force -Path $LanMouseDir | Out-Null
  Copy-Item -LiteralPath $latestFile -Destination $LanMouseExe -Force
  Copy-Item -LiteralPath $latestFile -Destination $LanMouseHandoffExe -Force
  & $LanMouseExe start | Out-Null
  Write-Output "lan-mouse: updated to $(Short-Sha $latestSha)"
  return 0
}

function Update-App([string]$Id) {
  switch ($Id) {
    'lan-mouse' { return (Update-LanMouse) }
    'buffdeck' { Write-Output 'buffdeck: unsupported on Windows (Linux only).'; return 0 }
    'projmap' { Write-Output 'projmap: unsupported on Windows (Linux only).'; return 0 }
    default { Write-Output "unknown app: $Id (use lan-mouse, buffdeck, projmap or all)"; return 2 }
  }
}

$argv = @($args)
$cmd = if ($argv.Count -gt 0) { $argv[0] } else { 'status' }
$rest = if ($argv.Count -gt 1) { @($argv[1..($argv.Count - 1)]) } else { @() }

switch ($cmd) {
  'status' {
    $asJson = ($rest -contains '--json')
    Show-Status $asJson
  }
  'open' { $code = Open-App $rest[0]; exit $code }
  'update' {
    $target = if ($rest.Count -gt 0) { $rest[0] } else { 'all' }
    $rc = 0
    if ($target -eq 'all') {
      foreach ($id in $AppIds) { if ((Update-App $id) -ne 0) { $rc = 1 } }
    } else { $rc = Update-App $target }
    exit $rc
  }
  'sync' {
    foreach ($id in $AppIds) { Update-App $id | Out-Null }
    Write-Output ''
    if (Test-Path -LiteralPath $LanMouseExe -PathType Leaf) {
      Write-Output 'PCs on the network:'
      $json = & $LanMouseExe discover --json 2>$null | Out-String
      try {
        $d = $json | ConvertFrom-Json
        foreach ($p in $d.pcs) {
          if ($p.installed) { Write-Output ("  {0}  {1}  Lan Mouse {2}" -f $p.name, $p.ip, $p.version) }
        }
      } catch { Write-Output '  discovery did not return JSON.' }
    }
  }
  'where' {
    Write-Output "lan-mouse: $LanMouseExe (latest from $DownloadDir or $SourceDist)"
  }
  default {
    Write-Output 'Desk Launcher - Lan Mouse, BuffDeck and ProjMap in one place.'
    Write-Output '  desk-launcher.ps1 status [--json]'
    Write-Output '  desk-launcher.ps1 open <app>'
    Write-Output '  desk-launcher.ps1 update [<app>|all]'
    Write-Output '  desk-launcher.ps1 sync'
    Write-Output '  desk-launcher.ps1 where'
  }
}
