# Starts the game with vodka.exe in this folder. Started by series-x.cmd, series-s.cmd (-SeriesS) and
# prepare-shadows.cmd (-PrepareShadows). Saves, settings, caches and the log stay in this folder
# (data\, cache\, logs\).
#
# -PrepareShadows makes, once, the shadow pipelines that otherwise hold the game when they are first drawn.
# They stay on disk. It can be closed and started again: what is made is kept.
param([switch]$SeriesS, [switch]$PrepareShadows)
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
# Start-Process in Windows PowerShell cannot start anything from such a folder.
if ($here -match '[\[\]]') { throw "rename or move this folder: its path has [ or ] in it: $here" }

$gameFile = Join-Path $here 'game-dir.txt'
if (-not (Test-Path -LiteralPath $gameFile)) { throw 'no game-dir.txt: run configure.cmd first' }
$gameDir = (Get-Content -LiteralPath $gameFile -TotalCount 1 -Encoding UTF8).Trim()
$title = Join-Path $gameDir 'game_scarlett_master.exe'
if (-not (Test-Path -LiteralPath $title)) { throw "no game at ${title}: run configure.cmd again" }
if (Get-Process larp, vodka -ErrorAction SilentlyContinue) { throw 'larp or VODKA is already running: close it first' }

# options.ini: `key = value` lines, `;` starts a comment. A key left out keeps the value below.
$ini = Join-Path $here 'options.ini'
$opt = @{ resolution = '1920x1080'; frame_rate = '60'; stream_budget = '6236' }
if (Test-Path -LiteralPath $ini) {
    foreach ($line in Get-Content -LiteralPath $ini) {
        $t = ($line -replace '[;#].*$', '').Trim()
        if (-not $t) { continue }
        $k, $v = $t -split '=', 2 | ForEach-Object { $_.Trim().ToLowerInvariant() }
        if ($null -eq $v -or -not $opt.ContainsKey($k)) { throw "${ini}: not an option: $line" }
        $opt[$k] = $v
    }
}
if ($opt['resolution'] -notmatch '^[0-9]{3,4}x[0-9]{3,4}$') { throw "${ini}: resolution is like 1920x1080, not $($opt['resolution'])" }
if ($opt['frame_rate'] -notin '30', '40', '60') { throw "${ini}: frame_rate is 30, 40 or 60, not $($opt['frame_rate'])" }
if ($opt['stream_budget'] -notmatch '^(auto|[1-9][0-9]{0,6})$') { throw "${ini}: stream_budget is auto or a number of MB, not $($opt['stream_budget'])" }

# Only these switches: none taken over from the shell this is started in.
Get-ChildItem env:LARP_* | ForEach-Object { Remove-Item "env:$($_.Name)" }
$env:LARP_CACHE_DIR = Join-Path $here 'cache'
$env:LARP_DATA_DIR = Join-Path $here 'data'
$env:LARP_DLSS_PATH = Join-Path $here 'dlss'
$env:LARP_FSR_PATH = Join-Path $here 'fsr'
# Taken from here, not from settings.ini.
$env:LARP_RESOLUTION = $opt['resolution']
$env:LARP_FRAME_RATE = $opt['frame_rate']
$env:LARP_DISPLAY_MODE = 'borderless'
$env:LARP_DS_TRIGGERS = '1'
$env:LARP_PROMPTS = 'auto'
# The store of unpacked textures (in cache\) takes nothing new once it is this big.
$env:LARP_DSTORAGE_CACHE_GB = '12'
$env:LARP_DSTORAGE_WORKERS = '8'
# Only compute and already drawn pipelines at the start, not all of them (that takes hours on an old PC).
$env:LARP_LAZY_PIPELINES = '1'
if ($PrepareShadows) {
    $env:LARP_LAZY_PIPELINES = 'shadows'
    # Made for their files only, not kept in RAM.
    $env:LARP_PRELOAD_NO_DEPTH = 'drawn'
}
# The game's own threads record the draw lists. A guess against a crash in the NVIDIA driver, not a proven fix.
$env:LARP_DEFER_LISTS = '0'
# 8 MiB of stack for the shader threads, not Rust's 2.
$env:RUST_MIN_STACK = '8388608'

$logs = Join-Path $here 'logs'
New-Item -ItemType Directory -Force $env:LARP_CACHE_DIR, $env:LARP_DATA_DIR, $logs | Out-Null
$log = Join-Path $logs 'play.log'

# The game keeps one version of each save, so a bad one replaces the good one: the last 10 starts are kept in
# data\saves-backup. A failed copy stops the start before an old one is removed.
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$saves = Join-Path $here 'data\7952987A\saves'
$kept = Join-Path $here 'data\saves-backup'
if (Test-Path -LiteralPath $saves) {
    $null = New-Item -ItemType Directory -Force $kept
    Copy-Item -LiteralPath $saves -Destination (Join-Path $kept $stamp) -Recurse
    Get-ChildItem -LiteralPath $kept -Directory | Where-Object Name -Match '^\d{8}-\d{6}$' | Sort-Object Name -Descending |
        Select-Object -Skip 10 | Remove-Item -Recurse -Force
}
# The logs of the last 5 starts are kept.
if (Test-Path -LiteralPath $log) { Move-Item -LiteralPath $log (Join-Path $logs "old-$stamp.log") }
Get-ChildItem -LiteralPath $logs -File | Where-Object Name -Match '^old-\d{8}-\d{6}\.log$' | Sort-Object Name -Descending |
    Select-Object -Skip 5 | Remove-Item -Force

$console = if ($SeriesS) { 'series-s' } else { 'series-x' }
Set-Location -LiteralPath $here
Write-Host "game: $title, as an Xbox $console"
Write-Host "options.ini: $($opt['resolution']), $($opt['frame_rate']) frames a second, stream budget $($opt['stream_budget'])"
Write-Host "log:  $log"
$args_ = @('run', "`"$title`"", '--execute', '--console', $console)
# auto: VODKA sizes it from the card's memory.
if ($opt['stream_budget'] -ne 'auto') { $args_ += '--stream-budget', $opt['stream_budget'] }
$args_ += '--', '-skipToIIS'
$p = Start-Process -FilePath (Join-Path $here 'vodka.exe') -NoNewWindow -PassThru `
    -ArgumentList $args_ `
    -RedirectStandardOutput (Join-Path $logs 'start.txt') -RedirectStandardError $log
$null = $p.Handle
$p.WaitForExit()
Write-Host "exit $($p.ExitCode)"
exit $p.ExitCode
