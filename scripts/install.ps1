# Builds sphere-music (release), installs it to <project>\dist and registers the "SphereMusic"
# scheduled task. Run again after changing the code.
#
# The task starts the exe directly (no console: it is a windowed-subsystem build that logs to
# %LOCALAPPDATA%\sphere-music\server.log). Two triggers: at logon, and every 5 minutes; with
# "IgnoreNew" the 5-minute one only starts it when it is not already running, so it comes back
# whatever stopped it (a crash restarts within a minute, anything else within 5 minutes).
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$data = Join-Path $env:LOCALAPPDATA 'sphere-music'
$bin = Join-Path $data 'bin'
$dist = Join-Path $root 'dist'
$exe = Join-Path $dist 'sphere-music.exe'
New-Item -ItemType Directory -Force $bin, $dist | Out-Null
# Since 2026-12-09 this source keeps the index in PostgreSQL. While music.db is still the live index,
# installing it would start on an incomplete database: move the data first (the cluster cutover
# imports it: sphere-server\k8s\scripts\cutover-music.ps1).
if (Test-Path (Join-Path $data 'music.db')) {
  throw 'music.db has not been imported into PostgreSQL yet: run sphere-server\k8s\scripts\cutover-music.ps1 (or sphere-music --import-legacy) first'
}

Push-Location $root
try { cargo build --release; if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' } } finally { Pop-Location }

# yt-dlp, checked against the release's SHA2-256SUMS (afterwards it updates itself daily).
$ytdlp = Join-Path $bin 'yt-dlp.exe'
if (-not (Test-Path $ytdlp)) {
  $base = 'https://github.com/yt-dlp/yt-dlp/releases/latest/download'
  $sums = (Invoke-WebRequest -UseBasicParsing "$base/SHA2-256SUMS").Content
  if ($sums -is [byte[]]) { $sums = [Text.Encoding]::ASCII.GetString($sums) }
  $want = ($sums -split "`n" | Where-Object { $_ -match ' yt-dlp\.exe\s*$' } | Select-Object -First 1).Split(' ')[0]
  Invoke-WebRequest -UseBasicParsing "$base/yt-dlp.exe" -OutFile "$ytdlp.part"
  if ((Get-FileHash "$ytdlp.part" -Algorithm SHA256).Hash -ne $want.ToUpper()) { Remove-Item "$ytdlp.part"; throw 'yt-dlp checksum mismatch' }
  Move-Item "$ytdlp.part" $ytdlp
}

# Stop the running copy (any install location), then put the new one in place.
if (Get-ScheduledTask -TaskName 'SphereMusic' -ErrorAction SilentlyContinue) { Stop-ScheduledTask -TaskName 'SphereMusic' }
Get-Process sphere-music -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$dist*" -or $_.Path -like "$data*" } | Stop-Process -Force
Start-Sleep -Milliseconds 500
Copy-Item (Join-Path $root 'target\release\sphere-music.exe') $exe -Force
Remove-Item (Join-Path $bin 'sphere-music.exe'), (Join-Path $data 'sphere-music-hidden.vbs') -ErrorAction SilentlyContinue

$action = New-ScheduledTaskAction -Execute $exe -WorkingDirectory $data
$user = "$env:USERDOMAIN\$env:USERNAME"
$logon = New-ScheduledTaskTrigger -AtLogOn -User $user
$every = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(1) -RepetitionInterval (New-TimeSpan -Minutes 5)
$settings = New-ScheduledTaskSettingsSet -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1) `
  -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable
$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
Register-ScheduledTask -TaskName 'SphereMusic' -Action $action -Trigger @($logon, $every) -Settings $settings -Principal $principal `
  -Description 'sphere-music: music.spherein.space (127.0.0.1:8860). Started at logon and every 5 minutes if it is not running.' -Force | Out-Null
Start-ScheduledTask -TaskName 'SphereMusic'
Start-Sleep -Seconds 2
try { (Invoke-WebRequest -UseBasicParsing http://127.0.0.1:8860/healthz).Content } catch { Write-Warning "not answering yet: $_" }
Write-Host "SphereMusic installed ($exe) and started."
