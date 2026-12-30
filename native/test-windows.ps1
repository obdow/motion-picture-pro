# Installs version 2 silently, tries it, and uninstalls it. For GitHub's Windows machines, which have no graphics card
# and no sound device: this shows that it works, not how fast it is.
$ErrorActionPreference = 'Stop'
$setup = Get-Item setup\Motion-Picture-Pro-Setup-*.exe
$dir = "$env:LOCALAPPDATA\Programs\Motion Picture Pro"
$exe = "$dir\Motion Picture Pro.exe"
$m = '.test\m'
$script:bad = 0
# Each check has a time limit. One that hangs is stopped, and what it said until then is shown.
function Try-It($name, $minutes, [string[]]$with, [scriptblock]$good, $file) {
  Write-Host "::group::$name"
  $t = Get-Date
  $quoted = $with | ForEach-Object { '"' + $_ + '"' }
  $p = Start-Process $exe -ArgumentList $quoted -PassThru -RedirectStandardOutput out.txt -RedirectStandardError err.txt
  $null = $p.Handle
  $ended = $p.WaitForExit([int]($minutes * 60000))
  if (-not $ended) {
    Get-CimInstance Win32_Process -Filter "Name = 'Motion Picture Pro.exe'" | ForEach-Object { Write-Host "Running: $($_.ProcessId) $($_.CommandLine)" }
    Get-Process 'Motion Picture Pro' -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep 2
  }
  $out = (@('out.txt', 'err.txt') + @($file) | Where-Object { $_ } | ForEach-Object { Get-Content $_ -ErrorAction SilentlyContinue } | Out-String)
  Write-Host $out
  Write-Host '::endgroup::'
  $ok = $ended -and (& $good $out)
  if (-not $ok) { $script:bad++ }
  $how = if ($ended) { "exit code $($p.ExitCode)" } else { "did not end within $minutes minutes" }
  Write-Host ("{0} {1}, {2:n0} s, {3}" -f $(if ($ok) { 'ok  ' } else { 'FAIL' }), $name, ((Get-Date) - $t).TotalSeconds, $how)
}
$fine = { param($o) $o -match '(?m)^ok ' -and $o -notmatch '(?m)^FAIL' }

Start-Process $setup.FullName -ArgumentList /S -Wait
if (-not (Test-Path $exe)) { throw 'The installer did not install the app' }
Write-Host 'ok   The installer ran'

# The guide has to open in a browser, not in the file explorer.
Try-It 'Opens the guide' 1 @('--guide') {
  param($o)
  for ($i = 0; $i -lt 20; $i++) {
    $b = Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match 'guide.index\.html' -and $_.Name -notmatch 'explorer|Motion' }
    if ($b) { break }
    Start-Sleep 1
  }
  $b | Select-Object -First 1 | ForEach-Object { Write-Host "Opened with: $($_.Name) $($_.CommandLine)" }
  $b | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  [bool]$b
}

# Playing at full speed cannot be expected without a graphics card, so read the numbers.
Try-It 'Starts, plays and edits in the real window' 3 @('--probe', 'probe.txt', "$m\camA.mp4", "$m\camB.mp4") { param($o) $o -match 'ALL PASSED' } 'probe.txt'
Try-It 'Edits, exports and finds every frame again' 20 @('--selftest', "$m\camA.mp4") $fine
Try-It 'Plug-ins for sound and picture, their windows, and ones that crash' 3 @('--plugin-test', 'testplug') { param($o) $o -match 'An export hears about a crash' -and $o -match 'An export stops with a crash' -and $o -notmatch '(?m)^BAD' }
Try-It 'AI tools' 6 @('--ai', "$m\person.mp4", "$m\voice10.wav") $fine
Try-It 'Records the screen' 3 @('--record', "$env:TEMP") $fine
Try-It 'Speed on this machine' 5 @('--measure', "$m\camA.mp4") { $true }
Get-Content "$env:TEMP\motion-picture-pro-error.txt" -ErrorAction SilentlyContinue

Start-Process "$dir\Uninstall.exe" -ArgumentList /S -Wait
for ($i = 0; $i -lt 60 -and (Test-Path $exe); $i++) { Start-Sleep 1 }
if (Test-Path $exe) { Write-Host 'FAIL The uninstaller left the app behind'; $script:bad++ } else { Write-Host 'ok   Installs and uninstalls' }
exit $script:bad
