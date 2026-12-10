# Copies the pipelines larp loads at startup (listed by larp in E:\larp-pipelines\startup-blobs.txt)
# to D:\larp-pipelines-startup. larp reads those from D: first (LARP_PIPELINE_STARTUP_DIR) and the
# rest from E:, so a start reads both disks at once. Runs after the game closes (launch.ps1).
param($cache = 'E:\larp-pipelines', $dst = 'D:\larp-pipelines-startup')
$ErrorActionPreference = 'Stop'
$list = Join-Path $cache 'startup-blobs.txt'
$logf = 'D:\victory-builds\copy-startup-pipelines.log'
function Say($m) { "$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss') $m" | Add-Content $logf }

if (Get-Process larp -ErrorAction SilentlyContinue) { Say 'larp is running, not copying'; exit 1 }
if (-not (Test-Path $list)) { Say "no $list yet, nothing to copy"; exit 0 }
$hash = (Get-FileHash $list).Hash
$marker = Join-Path $dst 'copied-from.txt'
if ((Test-Path $marker) -and (Get-Content $marker -Raw).Trim() -eq $hash) { Say 'startup set unchanged'; exit 0 }

# The folder of this adapter and driver (larp names it blobs-windows-v1-<adapter>-<driver>-plain); newest if several.
$scope = Get-ChildItem $cache -Directory -Filter 'blobs-windows-v1-*' | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $scope) { Say "no blob folder in $cache"; exit 1 }

$tmp = "$dst.tmp"
if (Test-Path $tmp) { Remove-Item $tmp -Recurse -Force }
$copied = 0; $missing = 0; $bytes = 0
foreach ($name in Get-Content $list) {
    $name = $name.Trim()
    if ($name -notmatch '^[0-9a-f]{32}$') { continue }
    $rel = Join-Path $name.Substring(0, 2) $name.Substring(2)
    $from = Join-Path $scope.FullName $rel
    if (-not (Test-Path $from)) { $missing++; continue }
    $to = Join-Path (Join-Path $tmp $scope.Name) $rel
    New-Item -ItemType Directory -Force (Split-Path $to) | Out-Null
    Copy-Item $from $to
    $copied++; $bytes += (Get-Item $to).Length
}
Set-Content -Path (Join-Path $tmp 'copied-from.txt') -Value $hash
if (Test-Path $dst) { Remove-Item $dst -Recurse -Force }
Rename-Item $tmp (Split-Path $dst -Leaf)
Say ("done: {0} files, {1:N0} MB in {2} ({3} listed but not on E:)" -f $copied, ($bytes / 1MB), $dst, $missing)
