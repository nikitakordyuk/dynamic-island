# Install the release build of Dynamic Island for the current user and start it.
#
#   cargo build --release -p poni
#   powershell -ExecutionPolicy Bypass -File tools\install.ps1
#
# Copies target\release\dynamic-island.exe to %LOCALAPPDATA%\Programs\DynamicIsland,
# adds a "Dynamic Island" shortcut to the Start menu (so Windows search and launchers such
# as Flow Launcher find it by name), stops any running copy and starts the installed one.
# Run it from a normal terminal: an app installed from inside another packaged app may
# land in that app's private copy of AppData.

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$src = Join-Path $repo 'target\release\dynamic-island.exe'
$dst = Join-Path $env:LOCALAPPDATA 'Programs\DynamicIsland'
$exe = Join-Path $dst 'dynamic-island.exe'
$lnk = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Dynamic Island.lnk'

if (-not (Test-Path $src)) { throw "No release build at $src. Run: cargo build --release -p poni" }

# Stop every running copy (the island allows only one), wherever it was started from.
# A Claude Code hook is the same exe for a few milliseconds: it may be gone already.
Get-Process dynamic-island -ErrorAction SilentlyContinue | ForEach-Object {
    Write-Host "Stopping $($_.Path)"
    Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue
}
Start-Sleep -Milliseconds 800

New-Item -ItemType Directory -Force $dst | Out-Null
# A hook that starts right now holds the file for a moment: try again.
for ($try = 1; ; $try++) {
    try { Copy-Item $src $exe -Force; break } catch { if ($try -ge 10) { throw }; Start-Sleep -Milliseconds 300 }
}
Write-Host "Installed $exe"

$shell = New-Object -ComObject WScript.Shell
$s = $shell.CreateShortcut($lnk)
$s.TargetPath = $exe
$s.WorkingDirectory = $dst
$s.IconLocation = "$exe,0"
$s.Description = 'Dynamic Island'
$s.Save()
Write-Host "Start menu shortcut: $lnk"

Start-Process $exe
Write-Host 'Dynamic Island started.'
