# Installs version 2 silently, tries it, and uninstalls it. For GitHub's Windows machines, which have no graphics card
# and no sound device: this shows that it works, not how fast it is.
$ErrorActionPreference = 'Stop'
$setup = Get-Item setup\Motion-Picture-Pro-2-Setup-*.exe
$dir = "$env:LOCALAPPDATA\Programs\Motion Picture Pro 2"
$exe = "$dir\Motion Picture Pro 2.exe"
$m = '.test\m'
$script:bad = 0
function Try-It($name, [scriptblock]$run, [scriptblock]$good) {
  Write-Host "::group::$name"
  $t = Get-Date
  $out = (& $run 2>&1 | Out-String)
  Write-Host $out
  Write-Host '::endgroup::'
  $ok = & $good $out
  if (-not $ok) { $script:bad++ }
  Write-Host ("{0} {1}, {2:n0} s" -f $(if ($ok) { 'ok  ' } else { 'FAIL' }), $name, ((Get-Date) - $t).TotalSeconds)
}
$fine = { param($o) $o -match '(?m)^ok ' -and $o -notmatch '(?m)^FAIL' }

Start-Process $setup.FullName -ArgumentList /S -Wait
if (-not (Test-Path $exe)) { throw 'The installer did not install the app' }

Try-It 'Plays in the real window' {
  $p = Start-Process $exe -ArgumentList '--probe', 'probe.txt', "$m\camA.mp4", "$m\camB.mp4" -PassThru
  if (-not $p.WaitForExit(180000)) { $p.Kill(); 'It did not end by itself' }
  Get-Content probe.txt -ErrorAction SilentlyContinue
} { param($o) $o -match '(?m)^OK' }
Try-It 'Edits, exports and finds every frame again' { & $exe --selftest "$m\camA.mp4" | Out-String } $fine
Try-It 'AI tools' { & $exe --ai "$m\person.mp4" "$m\voice10.wav" | Out-String } $fine
Try-It 'Records the screen' { & $exe --record "$env:TEMP" | Out-String } $fine
Try-It 'Speed on this machine' { & $exe --measure "$m\camA.mp4" | Out-String } { $true }
Get-Content "$env:TEMP\motion-picture-pro-2-error.txt" -ErrorAction SilentlyContinue

Start-Process "$dir\Uninstall.exe" -ArgumentList /S -Wait
for ($i = 0; $i -lt 60 -and (Test-Path $exe); $i++) { Start-Sleep 1 }
if (Test-Path $exe) { Write-Host 'FAIL The uninstaller left the app behind'; $script:bad++ } else { Write-Host 'ok   Installs and uninstalls' }
exit $script:bad
