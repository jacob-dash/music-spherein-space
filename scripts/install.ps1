# Builds sphere-music (release), installs the exe to %LOCALAPPDATA%\sphere-music\bin and
# registers the "SphereMusic" scheduled task: starts at logon, hidden, restarted every minute
# if it stops (same shape as SphereAuth / SphereVPN). Run again after changing the code.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$data = Join-Path $env:LOCALAPPDATA 'sphere-music'
$bin = Join-Path $data 'bin'
New-Item -ItemType Directory -Force $bin | Out-Null

Push-Location $root
try { cargo build --release; if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' } } finally { Pop-Location }

# Stop the running copy (the task's wscript, then the server listening on 8860).
if (Get-ScheduledTask -TaskName 'SphereMusic' -ErrorAction SilentlyContinue) { Stop-ScheduledTask -TaskName 'SphereMusic' }
Get-Process sphere-music -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq (Join-Path $bin 'sphere-music.exe') } | Stop-Process -Force
Start-Sleep -Milliseconds 500
Copy-Item (Join-Path $root 'target\release\sphere-music.exe') (Join-Path $bin 'sphere-music.exe') -Force
Copy-Item (Join-Path $PSScriptRoot 'sphere-music-hidden.vbs') (Join-Path $data 'sphere-music-hidden.vbs') -Force

$vbs = Join-Path $data 'sphere-music-hidden.vbs'
$action = New-ScheduledTaskAction -Execute 'wscript.exe' -Argument "//B //Nologo `"$vbs`""
$trigger = New-ScheduledTaskTrigger -AtLogOn -User "$env:USERDOMAIN\$env:USERNAME"
$settings = New-ScheduledTaskSettingsSet -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1) `
  -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
Register-ScheduledTask -TaskName 'SphereMusic' -Action $action -Trigger $trigger -Settings $settings `
  -Description 'sphere-music: music.spherein.space (127.0.0.1:8860)' -Force | Out-Null
Start-ScheduledTask -TaskName 'SphereMusic'
Start-Sleep -Seconds 2
try { (Invoke-WebRequest -UseBasicParsing http://127.0.0.1:8860/healthz).Content } catch { Write-Warning "not answering yet: $_" }
Write-Host 'SphereMusic installed and started.'
