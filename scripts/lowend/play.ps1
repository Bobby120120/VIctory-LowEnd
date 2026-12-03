# Launches the game with a saved VIctory build and the fork's fastest tested
# settings (its "run 279" set: diagnostics/README.md plus VICTORY_CARD_HASH_LEN=1).
# Usage: D:\victory-builds\play.ps1        (newest version, as a Series S)
#        D:\victory-builds\play.ps1 v3     (a given version)
#        D:\victory-builds\play.ps1 -SeriesX   (as a Series X: 4K, bigger textures)
# Series S by default since v13 (2026-11-26): its two planes are stacked now, and
# it ran at 317 ms a frame against 504 with 4 GB less memory. -SeriesS is kept.
#        D:\victory-builds\play.ps1 -Warm   (translate every shader into the cache
#                                            first, with these same switches)
param([string]$Version, [switch]$SeriesX, [switch]$SeriesS, [switch]$Warm)
$builds = $PSScriptRoot
if (-not $Version) {
    $Version = Get-ChildItem $builds -Directory -Filter 'v*' | Sort-Object { [int]$_.Name.Substring(1) } | Select-Object -Last 1 -ExpandProperty Name
}
$exe = "$builds\$Version\victory.exe"
if (-not (Test-Path $exe)) { throw "no build at $exe" }

$switches = @{
    VICTORY_LEVELS_ON_DEMAND = 1; VICTORY_ASYNC_SUBMIT = 1; VICTORY_QUEUE2 = 1
    VICTORY_INDIRECT_WINDOW = 1; VICTORY_TEXTURE_NO_WAIT = 1; VICTORY_MERGE_GAP = 64
    VICTORY_MERGE_RUNS = 4096; VICTORY_COPY_PLAIN = 1
    # (VICTORY_STAGING_POOL=0, the fork's: every texture upload made and freed its
    # own upload buffer. 2026-11-26 test4: 4.4 GB of such buffers still committed
    # with none of ours alive (the driver keeps freed upload memory, or lists
    # hold it). The pool, the default, reuses buffers of up to 8 MB instead.)
    # The title's memory windows read by the card in place, not copied into the
    # PC's memory first (1.8-2.4 GB of copies in a Series S run, plus their copy
    # time each frame). New here; the probe logs what this driver makes of it.
    # Off again with VICTORY_INPLACE=0 if pictures break or the run fails early.
    # Keep off: confirmed in test9 (no spikes with it off). Off since test8: while it was on (test6, test7) new areas drew stretched spikes
    # as they streamed in; 78 windows (360 MB) were read in place, not copied.
    VICTORY_INPLACE = 0
    VICTORY_JOIN_PARTS = 1; VICTORY_BACK_OWN_VIEW = 1; VICTORY_INDIRECT_GATHER = 1
    VICTORY_CARD_REHASH_RUNS = 1
    VICTORY_TEXTURE_BACK = 1; VICTORY_CARD_HASH_LEN = 1
    # Untested in a game by the fork: ray-traced passes answer "no hit", which
    # may light shadowed areas by the sky instead of leaving them black.
    VICTORY_BVH_NO_HIT = 1
    # Smoothness on a slow CPU: cap the per-frame stalls. A draw whose pipeline
    # is not built yet is skipped after 24 ms instead of 500, and texture uploads
    # get 120 ms a frame without the 3x backlog boost (frames hit 1-14 s with it).
    # 2026-11-26: 40 ms (tried for ~5 fps) left 16,000 textures waiting, the
    # oldest 263 frames, with frames of 1-3 s from paging; the card had room.
    # Back to 120 for more textures; the frame costs ~80 ms more.
    # Series S cutscene (v13): 3,000-11,000 waiting, the card with room; 160 gives
    # the pass a third more time for ~40 ms a frame. Back to 120 if it stutters.
    # A submission's copies of title memory over the helper threads, not one by
    # one on the submitting thread (78-678 ms a frame there, 2026-11-26; an old
    # run measured it worse when every copy was a kernel call). test2: copies
    # 29-33 ms for 62 MB against 48-78 before.
    VICTORY_WIDE_REFRESH = 1
    # test10 tried VICTORY_FRESH_ALLOCATOR=16 (a new command allocator every 16th
    # reset of a host list): 13,006 made in 8 minutes and the 4 MB blocks of
    # driver memory stayed (352, test7 357). Not the allocators: off.
    # (test16 tried VICTORY_CARD_FETCH_INFLIGHT=1: 0 pieces fetched in flights,
    # frames worse (median 579 ms at 2,482 draws, 11 over 2 s). Off.)
    # The copy that held every frame (test16's log): the title copies a 2 KiB
    # block its shaders write (0x98cf7e1f0 / 0x98cf7e9f0 in turn) into one of
    # three others each frame; the submission waited 250-340 ms a frame for the
    # flight writing it. Read ahead instead: the bytes are a frame older.
    VICTORY_COPY_STALE_SMALL = 1
    # test23: log every 5 s how much copy-back goes into memory the title asked
    # for as write-combined (its CPU never reads it; RAZDA4A-XEN skips those).
    # Counting only; older builds ignore it.
    VICTORY_WC_STATS = 1
    # test25: shaders' writes into write-combined memory (94% of copy-back in
    # test23/24) stay on our side: no snapshot, compare or copy-back. Turn off
    # (0) if pictures glitch. Older builds ignore it.
    VICTORY_WC_NO_BACK = 1
    # test26: DirectStorage reads served from blocks read ahead. 1 MiB blocks
    # (the default) read 64 GB in 12 min for a 28% hit rate and tripled
    # paging; 128 KiB (test27) read 18 GB in 15 min for a 20% hit rate. Off.
    VICTORY_DSTORAGE_READ_AHEAD_KB = 0
    # test27: the VIctory-LITE skip list (VICTORY_SKIP_PIPELINES, 48 passes) left
    # textures black or missing (it includes the effects-heap defrag) and gave
    # no clear fps; removed.
    # test20: DirectStorage reads 3 at a time instead of 8 (one a logical CPU).
    # The game streams from a hard drive (D:): fewer reads in flight leave more
    # waiting for the elevator to order by head position, and the decoding
    # leaves this 4-core CPU's cores to the game.
    VICTORY_DSTORAGE_WORKERS = 3
    # The card was lost in test11 and test18 (DXGI 0x887A0006) with no cause in
    # the log; the fork's README has such losses of unknown cause too. Page-fault
    # address only (no breadcrumbs: nothing added to the commands).
    VICTORY_D3D12_DRED = 'faults'
    # test18: windows of title memory cut on a 1 MiB grid instead of 4 MiB. The
    # copies of windows were ~2.5 GB of the PC's memory; the code's own notes
    # found 3.3 GB of windows holding 1.6 GB that was ever asked for. test17 ran
    # out of memory (0.4-0.7 GB free, 3,900 page-ins/s, 2-11 s frames).
    # test18 with it: the card hung 5 minutes in (DXGI 0x887A0006). Off (4 MiB):
    # views that cross a window line read another copy than the one refreshed.
    # VICTORY_WINDOW_KB = 1024
    # VICTORY_CARD_HASH_WIDE=1 (the card's hash and compare passes with 64
    # threads a 64 KiB piece, fork PR #1014): test11 had the card 44 % busy
    # instead of 68-82 %, then the card hung 7 minutes in (DXGI 0x887A0006,
    # driver timeout). The only new card work in test11: off until cleared.
    # VICTORY_CARD_HASH_WIDE = 1
    # (A prefetch of title memory, tried in test2, backfired: 714 GB asked in a few
    # minutes, preparing 460-2,300 ms a frame. Not in v14.)
    VICTORY_PIPELINE_WAIT_MS = 24
    VICTORY_TEXTURE_CATCHUP = 0; VICTORY_TEXTURE_STAGE_MS = 160
    # The "TV" the console reports (default 3840x2160). The title still drew and
    # presented 3840x2160 with 1280x720 here (v5 run), so it saves nothing yet.
    VICTORY_DISPLAY_MODE = '1280x720'
    # The window's size only (scaled picture); the title's render size is unchanged.
    VICTORY_WINDOW_MAX = '1280x720'
    # 8 GB card: cap texture copies at 3 GB. At the default (90 % of the card's
    # budget) the rest pushed it over and 3.7 GB spilled into PC memory, which
    # the card reads slowly. More textures wait (blurrier) in exchange.
    # test27 (open world, prologue-skip save): 3000 left 8,700 textures waiting
    # (black) with the card at 5.7 of 7.2 GB; 3800 uses most of that headroom.
    VICTORY_TEXTURE_BUDGET_MB = 3800
    # Vertices, indices and constants from the title's allocator ("windows") are
    # read over the bus by every draw; this card sits in a PCIe 2.0 x4 slot
    # (~1.6 GB/s), and test6 had the card 85 % busy at 335-348 ms a frame. Up to
    # 512 MB of them go to the card's memory (the layer keeps a fifth of the
    # card's budget free for textures). The fork's 8 GB note below was about
    # 2048 MB plus two other reservations (3.3 GB in all).
    # test7 had it at 512: frames slower (552 ms median), cause not split out yet.
    # Off for test8 to compare.
    # VICTORY_CARD_WINDOWS_MB = 512
    # The card's time by kind of list, a table every 256 frames (cheap: two
    # timestamps a list), to see what the card's 85 % is spent on.
    # Never on for playing: with it the save failed to load ("Couldn't load",
    # 1 min 45 s into the load) in test7 and test8; test9 (off) and test15
    # (off, PAGE_WRITES on) loaded it.
    # VICTORY_CARD_METER = 1
    # The fork's untested CPU savings for the submitting thread (README: "not yet
    # measured in a game"): small fills in place, steps by index, lock-free
    # refreshes of unwritten memory. Remove these if they cause glitches.
    VICTORY_FILLS_PLAIN = 1; VICTORY_STEP_INDEX = 1
    VICTORY_LIGHT_REFRESH = 1; VICTORY_ABSENT_ONCE = 1; VICTORY_ABSENT_MS = 'told'
    # (VICTORY_CARD_ACCOUNTING=1 was read once: textures 5.1 GB on the card, 2.9 of
    # them the capped kind, buffer copies 0.9 GB, 4 GB spilled. Off: its walk
    # cost a 177-233 ms stall every 5 s.)
    # Smoother: textures picked by index are uploaded once, not looked at again
    # (that pass was 133-560 ms a frame, the largest part). A texture the title
    # fills only after its first upload stays as it was then (blank or wrong).
    VICTORY_HEAP_RECHECK = 0
    # With the recheck off, a texture uploaded before its streamed bytes landed
    # kept the bytes from before for the rest of the run: test6 had 10,493 such
    # slots ("uploaded before the write (left as they were)") and every newly
    # streamed area looked wrong. 'all': textures and host copies under
    # DirectStorage writes are taken again once the bytes are there (page
    # destinations and reads to plain addresses).
    # test7 had 'all' (also after reads to plain addresses): heap passes 200-650 ms.
    # '1': guards and texture slots; plain reads now finish before textures are told.
    # Keep: test15 loaded the save with it (so CARD_METER broke loading) and
    # streamed 296-2,130 textures per 5 s against test14's 9-21 without it; the
    # map fills in, at ~250 ms frames while streaming instead of ~150.
    VICTORY_PAGE_WRITES = '1'
    # Six compute shaders came out of the translator as 64-lane programs, which
    # this NVIDIA card refuses (it runs 32-lane waves): their passes never ran
    # (about 200 dispatches a frame dropped; black skin and objects, 2026-11-26).
    # The translator's last form for programs every other form leaves at 64
    # lanes. Risky: the wider form (=1) lost the card in the fork's runs 121-124.
    # Changing this re-translates every shader once: run with -Warm first.
    # Checked offline with this card's driver (`translate --pipelines`): 5 of the
    # 8 now made (water volumetrics x3, particle visibility, ray-tracing tiling);
    # still refused: alpha transmission prefilter, effects heap defrag (several
    # console waves a group), and cascade shadows for alpha (not translated).
    VICTORY_WAVE_WIDE = 'last'
    # (VICTORY_FRAME_LOG=1 measured the load once, 2026-11-26: off again, it writes
    # a line for every long frame to D:, the drive the game streams from.)
}
# Left out of the fork's set: VICTORY_CARD_WINDOWS_MB=2048, VICTORY_CARD_BUFFERS_MB=1280
# and VICTORY_CARD_BUFFERS_MIN_KB=64 reserve ~3.3 GB of the card. Tuned on a 12 GB
# card; on an 8 GB card they filled it and 20,000 textures waited as black surfaces.
# A build whose folder ends in "p" is a diagnostics build run to be profiled: the
# sampling profiler on, its report on D: (C: is nearly full; its default is %TEMP%).
if ($Version -like '*p') {
    $switches.VICTORY_PROFILE = 1
    $switches.VICTORY_PROFILE_OUT = "D:\victory-data\profile-$Version.txt"
    # On by default in diagnostics builds; off as in the plain build (the card
    # meter is one of the two suspects of the save that would not load).
    $switches.VICTORY_FRAME_LOG = 0
    $switches.VICTORY_CARD_METER = 0
}
foreach ($k in $switches.Keys) { Set-Item "env:$k" "$($switches[$k])" }

Set-Location 'D:\VIctory-main\VIctory-main'   # where victory.toml is
if ($Warm) {
    # The host facts the run gives the translator (its log: "host wave lanes
    # max=32", "host view heaps hold 1000000 views"), so the cache keys match.
    $env:VICTORY_HOST_WAVE = '32'; $env:VICTORY_VIEW_LIMIT = '999999'
    $warmLog = "D:\victory-data\warm-$Version.log"
    "warming the shader cache -> $warmLog"
    & $exe translate 'D:\victory-data\game\GTA6.Xbox.v1.0.2.1\shaders.rpf' --warm all *> $warmLog
    "warm-up exit: $LASTEXITCODE"
    Remove-Item Env:VICTORY_HOST_WAVE, Env:VICTORY_VIEW_LIMIT
}
$console = if ($SeriesX) { 'series-x' } else { 'series-s' }
$log = "E:\victory-data\logs\run-$Version-$console.log"  # E: (not the game's HDD D:): log writes do not interrupt game reads
"running $Version as $console -> log $log"
# No raised priority: forcing AboveNormal every 5 s was the one new thing in the
# run where the whole PC froze on the menus (2026-11-25 22:26); the title's
# spin-waits may have crowded out Windows. Left at Normal.
& $exe run 'D:\victory-data\game\GTA6.Xbox.v1.0.2.1\game_scarlett_master.exe' --execute --console $console *> $log
"exit: $LASTEXITCODE"
# The game has ended (closed, crashed or killed): a DualShock 4 keeps its last
# light-bar colour otherwise. Builds before test25 have no ds4-off.
& $exe ds4-off 2>$null
