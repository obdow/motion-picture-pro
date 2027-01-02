# Installs version 2 silently, tries it, and uninstalls it. For GitHub's Windows machines, which have no graphics card
# and no sound device: this shows that it works, not how fast it is.
$ErrorActionPreference = 'Stop'
$setup = Get-Item setup\Motion-Picture-Pro-Setup-*.exe
$dir = "$env:LOCALAPPDATA\Programs\Motion Picture Pro"
$exe = "$dir\Motion Picture Pro.exe"
$graphics = "$dir\Motion Graphics Pro.exe"
$m = '.test\m'
$script:bad = 0
# Each check has a time limit. One that hangs is stopped, and what it said until then is shown.
function Try-It($name, $minutes, [string[]]$with, [scriptblock]$good, $file, $program = $exe) {
  Write-Host "::group::$name"
  $t = Get-Date
  $quoted = $with | ForEach-Object { '"' + $_ + '"' }
  $p = Start-Process $program -ArgumentList $quoted -PassThru -RedirectStandardOutput out.txt -RedirectStandardError err.txt
  $null = $p.Handle
  $ended = $p.WaitForExit([int]($minutes * 60000))
  if (-not $ended) {
    Get-CimInstance Win32_Process -Filter "Name LIKE 'Motion % Pro.exe'" | ForEach-Object { Write-Host "Running: $($_.ProcessId) $($_.CommandLine)" }
    Get-Process 'Motion Picture Pro', 'Motion Graphics Pro' -ErrorAction SilentlyContinue | Stop-Process -Force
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
if (-not ((Test-Path $exe) -and (Test-Path $graphics))) { throw 'The installer did not install both programs' }
$own = (Get-ItemProperty 'HKCU:\Software\Classes\.mgpro').'(default)'
if ($own -ne 'MotionGraphicsPro.Project') { Write-Host "FAIL Graphics open with: $own"; $script:bad++ }
Write-Host 'ok   The installer ran'

# People can leave out one of the programs. What they chose has to stay that way in an update.
function Choice($name, [string[]]$with, $picture, $design) {
  Start-Process $setup.FullName -ArgumentList $with -Wait
  $key = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\MotionPicturePro'
  $links = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs"
  $is = @((Test-Path $exe), (Test-Path "$links\Motion Picture Pro.lnk"), (Test-Path 'HKCU:\Software\Classes\MotionPicturePro.Project'),
    (Test-Path $graphics), (Test-Path "$links\Motion Graphics Pro.lnk"), (Test-Path 'HKCU:\Software\Classes\MotionGraphicsPro.Project'))
  $ok = -not (Compare-Object $is @($picture, $picture, $picture, $design, $design, $design) -SyncWindow 0) -and (Test-Path "$dir\avcodec-62.dll")
  if (-not $ok) { $script:bad++ }
  Write-Host ("{0} {1}: {2}, {3}" -f $(if ($ok) { 'ok  ' } else { 'FAIL' }), $name, $key.DisplayName, ($is -join ' '))
}
Choice 'Only the editor' @('/S', '/APPS=picture') $true $false
Choice 'An update leaves the other one out' @('/S', '/UPDATE') $true $false
Choice 'Only Motion Graphics Pro' @('/S', '/APPS=graphics') $false $true
Try-It 'Motion Graphics Pro without the editor' 3 @('--selftest') $fine $null $graphics
Choice 'Both again' @('/S', '/APPS=both') $true $true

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

# GitHub may refuse a machine that many people share. Its answer still shows that the connection works.
Try-It 'Asks GitHub for a newer version' 1 @('--update') { param($o) $o -match 'ok   GitHub answered|ok   Version|too many questions' }

# A whole update, with a list of versions from this machine. The file that is deleted has to be back afterwards.
$new = 'Motion-Picture-Pro-Setup-99.0.0.exe'
New-Item update -ItemType Directory -Force | Out-Null
Copy-Item $setup.FullName "update\$new"
$file = @{ name = $new; size = $setup.Length; digest = 'sha256:' + (Get-FileHash "update\$new").Hash; browser_download_url = "http://127.0.0.1:8765/$new" }
ConvertTo-Json -Depth 5 -InputObject @(@{ tag_name = 'v99.0.0'; draft = $false; prerelease = $false; body = 'Test'; assets = @($file) }) | Set-Content update\list.json
$server = Start-Process python -ArgumentList '-m http.server 8765 --bind 127.0.0.1 --directory update' -PassThru -WindowStyle Hidden
Start-Sleep 3
Remove-Item "$dir\guide\index.html"
$env:MPP_UPDATES = 'http://127.0.0.1:8765/list.json'
Try-It 'Downloads an update, checks it and installs it' 3 @('--update') {
  param($o)
  for ($i = 0; $i -lt 90 -and (Get-Process 'Motion-Picture-Pro-Setup-99.0.0' -ErrorAction SilentlyContinue); $i++) { Start-Sleep 1 }
  $o -match 'A changed file is refused' -and $o -match 'The installer started' -and (Test-Path "$dir\guide\index.html")
}
Remove-Item Env:MPP_UPDATES
Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue

# Playing at full speed cannot be expected without a graphics card, so read the numbers.
Try-It 'Starts, plays and edits in the real window' 3 @('--probe', 'probe.txt', "$m\camA.mp4", "$m\camB.mp4") { param($o) $o -match 'ALL PASSED' } 'probe.txt'
Try-It 'Motion Graphics Pro in the real window' 3 @('--probe', 'probe2.txt', "$m\camA.mp4") { param($o) $o -match 'ALL PASSED' } 'probe2.txt' $graphics
Try-It 'Motion Graphics Pro draws, exports and reads drawings' 3 @('--selftest') $fine $null $graphics
Try-It 'Edits, exports and finds every frame again' 20 @('--selftest', "$m\camA.mp4") $fine
Try-It 'Plug-ins for sound and picture, their windows, and ones that crash' 3 @('--plugin-test', 'testplug') { param($o) $o -match 'An export hears about a crash' -and $o -match 'An export stops with a crash' -and $o -notmatch '(?m)^BAD' }
Try-It 'AI tools' 6 @('--ai', "$m\person.mp4", "$m\voice10.wav") $fine
Try-It 'Records the screen' 3 @('--record', "$env:TEMP") $fine
Try-It 'Speed on this machine' 5 @('--measure', "$m\camA.mp4") { $true }
Get-Content "$env:TEMP\motion-picture-pro-error.txt" -ErrorAction SilentlyContinue

Start-Process "$dir\Uninstall.exe" -ArgumentList /S -Wait
for ($i = 0; $i -lt 60 -and ((Test-Path $exe) -or (Test-Path $graphics)); $i++) { Start-Sleep 1 }
if ((Test-Path $exe) -or (Test-Path $graphics)) { Write-Host 'FAIL The uninstaller left the app behind'; $script:bad++ } else { Write-Host 'ok   Installs and uninstalls' }
exit $script:bad
