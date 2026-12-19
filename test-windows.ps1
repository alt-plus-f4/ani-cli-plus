# Run after build-windows.ps1 -WithMpv. No network or personal history required.
$ErrorActionPreference = 'Stop'
$app = Join-Path $PSScriptRoot 'target\windows'
$testDir = Join-Path $PSScriptRoot "target\Windows smoke $PID"
New-Item -ItemType Directory -Path $testDir | Out-Null
$env:ANI_CLI_CONFIG = "$testDir\config"
$env:ANI_CLI_HIST_DIR = "$testDir\state"
$env:ANI_CLI_CACHE_DIR = "$testDir\cache"
$env:ANI_CLI_PLAYER = 'mpv'
$doctor = & "$PSScriptRoot\ani-cli-plus.cmd" --doctor
if ($LASTEXITCODE -or !($doctor -match [regex]::Escape("$app\mpv.exe"))) { throw 'Portable mpv not detected' }
if (!($doctor -match [regex]::Escape("mpv UI + ani.lua: $app"))) { throw 'Bundled UI missing' }
$load = "$testDir\clip.load"
$report = "$testDir\clip.pos"
Set-Content -LiteralPath $load -Encoding ASCII -Value 'link=av://lavfi:testsrc=size=160x90:rate=25:duration=1'
$argsList = @("--config-dir=$app\mpv-ui", "--script=$app\ani.lua",
    "--script-opts=ani-load=$load,ani-report=$report", "--log-file=$testDir\mpv.log",
    '--idle=yes', '--vo=null', '--ao=null')
$quoted = $argsList | ForEach-Object { '"' + $_ + '"' }
$player = Start-Process -FilePath "$app\mpv.exe" -ArgumentList $quoted -PassThru -WindowStyle Hidden
if (!$player.WaitForExit(15000)) {
    $player.Kill()
    throw "mpv timed out. Check $testDir\mpv.log"
}
if ($player.ExitCode -or !(Test-Path $report)) { throw "Playback failed. Check $testDir\mpv.log" }
$position = (Get-Content $report -Raw).Split([char]9)[0]
if ([double]$position -lt 0.5) { throw 'Clip did not play' }
Write-Output "Windows launcher, portable player, Lua handoff and playback report passed ($position s)"
