# Names the game's folder (the one holding game_scarlett_master.exe) in game-dir.txt. Started by configure.cmd.
#   configure.cmd                          asks for the folder
#   configure.cmd -GameDir D:\Games\Game
param([string]$GameDir)
$ErrorActionPreference = 'Stop'
if (-not $GameDir) { $GameDir = Read-Host 'Folder of the game (the one with game_scarlett_master.exe)' }
$GameDir = $GameDir.Trim().Trim('"')
if (-not (Test-Path -LiteralPath (Join-Path $GameDir 'game_scarlett_master.exe'))) { throw "no game_scarlett_master.exe in $GameDir" }
$GameDir = (Resolve-Path -LiteralPath $GameDir).ProviderPath
$GameDir | Set-Content -Encoding UTF8 -LiteralPath (Join-Path $PSScriptRoot 'game-dir.txt')
Write-Host "game folder: $GameDir"
Write-Host 'now start prepare-shadows.cmd (once), then series-x.cmd'
