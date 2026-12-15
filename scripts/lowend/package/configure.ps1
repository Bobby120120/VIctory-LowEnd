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

# NVIDIA's driver gives a program 512 MB of memory for shaders, and with that little the game can crash. vodka.exe can
# raise it to 1 GB for itself, in the driver's settings. Its exit code: 0 it is raised, 1 failed, 2 needs an administrator.
$vodka = Join-Path $PSScriptRoot 'vodka.exe'
& $vodka nvprofile | Out-Null
$heap = $LASTEXITCODE
if ($heap -eq 2) {
    Write-Host 'NVIDIA gives a program 512 MB of memory for shaders. With that little the game can crash.'
    Write-Host 'This raises it to 1 GB in the NVIDIA driver settings, for vodka.exe only. Windows asks for permission.'
    if ((Read-Host 'Raise it? (y/n)') -match '^\s*y') {
        # Saying no to Windows throws.
        try { $heap = (Start-Process -FilePath $vodka -ArgumentList 'nvprofile' -Verb RunAs -WindowStyle Hidden -Wait -PassThru).ExitCode } catch { }
    }
}
if ($heap -eq 0) { Write-Host 'shader memory: raised' } else { Write-Host 'shader memory: NOT raised. Run configure.cmd again to try again.' }
Write-Host 'now start prepare-shadows.cmd (once), then series-x.cmd'
