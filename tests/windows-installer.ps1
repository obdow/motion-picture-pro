# Installs the finished setup file silently, starts the app, and uninstalls it. For GitHub's Windows machines.
$ErrorActionPreference = 'Stop'
$setup = Get-Item release\Motion-Picture-Pro-Setup-*.exe
$dir = "$env:LOCALAPPDATA\Programs\Motion Picture Pro"
Start-Process $setup.FullName -ArgumentList /S -Wait
if (-not (Test-Path "$dir\Motion Picture Pro.exe")) { throw 'The installer did not install the app' }
$env:RW_ELECTRON = "$dir\Motion Picture Pro.exe"
node tests/run.mjs smoke:start
if ($LASTEXITCODE) { exit 1 }
Start-Process "$dir\Uninstall.exe" -ArgumentList /S -Wait
for ($i = 0; $i -lt 60 -and (Test-Path "$dir\Motion Picture Pro.exe"); $i++) { Start-Sleep 1 }
if (Test-Path "$dir\Motion Picture Pro.exe") { throw 'The uninstaller left the app behind' }
Write-Host 'ok   installs, starts and uninstalls'
