# Builds sphere-music (release), installs it to <project>\dist and registers the "SphereMusic"
# scheduled task. Run again after changing the code.
#
# The task starts the exe directly (no console: it is a windowed-subsystem build that logs to
# %LOCALAPPDATA%\sphere-music\server.log). Two triggers: at logon, and every 5 minutes; with
# "IgnoreNew" the 1-minute one only starts it when it is not already running, so it comes back
# within a minute whatever stopped it.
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

# yt-dlp: a pinned release, checked against a hash kept here (taken from that release's
# SHA2-256SUMS; bump it together with scripts/fetch-tools.py). Afterwards it updates itself daily.
$ytdlp = Join-Path $bin 'yt-dlp.exe'
if (-not (Test-Path $ytdlp)) {
  $base = 'https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.06'
  $want = 'ac8abef21e2c2a6a341cff7969b05497aad40390b22beb5ab1bd1cdcf8792df5'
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
$every = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(1) -RepetitionInterval (New-TimeSpan -Minutes 1)
$settings = New-ScheduledTaskSettingsSet -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1) `
  -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable
$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
Register-ScheduledTask -TaskName 'SphereMusic' -Action $action -Trigger @($logon, $every) -Settings $settings -Principal $principal `
  -Description 'sphere-music: music.spherein.space (127.0.0.1:8860). Started at logon and every minute if it is not running.' -Force | Out-Null
Start-ScheduledTask -TaskName 'SphereMusic'
Start-Sleep -Seconds 2
try { (Invoke-WebRequest -UseBasicParsing http://127.0.0.1:8860/healthz).Content } catch { Write-Warning "not answering yet: $_" }
Write-Host "SphereMusic installed ($exe) and started."
