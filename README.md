# VIctory Low-End

Getting the Xbox Series build of GTA VI to run on an old, low-end PC with
[VIctory](https://github.com/Marvisak/VIctory), and what it took. Every number
below was measured on the PC listed here. No game files are in this repository:
bring your own dump.

## The PC

| Part | What it is |
|---|---|
| CPU | Intel i7-4770 |
| GPU | RTX 3050 8 GB |
| RAM | 16 GB DDR3 |

## Results

Series S profile, PC FidelityFX upscaler (1280x720 to 1920x1080). Medians of the
run log's frame lines while in the world.

| Build | Scene | Median frame | |
|---|---|---|---|
| First working build | cutscene | 273-290 ms (3.5 fps) | 1-3.7 s freezes from paging |
| test9 | busy, ~4,500 draws | 536 ms (1.9 fps) | |
| v15 | light scene, ~630 draws | 153 ms (6.5 fps) | best light scene |
| test20 + page file on the SSD | 5 min, ~4,000 draws | 337 ms (3.0 fps) | worst 0.59 s after load-in, no multi-second freezes |
| test20 | ~1,000 draws | 238 ms (4.2 fps) | |
| test22 (optimized build) | 15 min: ~1,000 then ~4,700 draws | 178 ms (5.6 fps), then 323 ms (3.1 fps) | |
| v17 (test25) | 5 min, ~1,800 draws | 257 ms (3.9 fps) | copy-back 62 to 10 ms a frame, loads 1 min 39 s faster |
| test27 (open world, read-ahead off) | 10 min, ~4,000 draws | 280 ms (3.6 fps) | worst 0.68 s, no freezes over 2 s |
| test28p (profiling build, texture budget 3.8 GB) | 10 min, ~6,300 draws | 266 ms (3.8 fps) | heaviest scene yet; paging down to 305/s, worst 0.38 s |

**By part of the game (latest build):**

| Part | fps |
|---|---|
| Menus and loading screens | 30 fps (the game's own cap) |
| Launch to the world | about 7 minutes (game on the HDD) |
| In the world, light areas (~1,000-1,800 draws) | 3.9-5.6 fps |
| In the world, busy areas (~4,700 draws) | 3.1 fps |
| Cutscenes | about 3.5 fps |

**Overall (15 minutes in the world, test22):**

| | |
|---|---|
| Median | 3.2 fps (314 ms a frame) |
| Average | 2.1 fps |
| Range of 5-minute stretches | 3.1 to 5.6 fps |
| Worst frame | 6.9 s once in the first minutes; 3.4 s after that |

## What I did to get there

I tested one change at a time (about 20 test builds over three days), played
each build into the world and measured it, and kept only what helped.

### Made it run at all (Windows 10, old CPU)

1. **Added the D3D12 Agility SDK beside the exe** (`D3D12\`, SDK 620; exports in
   `apps/victory/build.rs`). Without it, Windows 10's own D3D12 refused the
   game's root signatures and it crashed during startup.
2. **Switched off the game's hang watchdog** (`crates/victory-game/src/watchdog.rs`).
   On my PC loading is slow enough that the game thought it froze and crashed
   itself on purpose (36 s and 32 minutes in).
3. **Answered the game's rpcrt4 calls** (`crates/victory-hle/src/modules/rpcrt4.rs`).
4. **Fixed the Series S black screen**: both present planes are drawn (world
   under menus/HUD); only the first was shown before.

### Raised the frame rate

5. **Stopped needless waits**: a copy that missed once had switched off reading
   ahead for the whole run (165-227 ms of waiting a frame).
6. **Read small copies of shader results a frame ahead**
   (`VICTORY_COPY_STALE_SMALL=1`): removed 250-340 ms of waiting a frame.
7. **Cut lock contention**: lock-free descriptor checks, buffer copies made
   outside the lookup lock, freed GPU objects released on their own thread.
8. **Got textures to stream in** with `VICTORY_PAGE_WRITES=1`, 3 DirectStorage
   workers (`VICTORY_DSTORAGE_WORKERS=3`) and nearest-read-first ordering for the HDD.
9. **Built it optimized for my CPU** (`cargo build --profile fast` with
   `RUSTFLAGS=-Ctarget-cpu=native`: whole-program optimization).
10. **Waited for each new shader once, not every frame** (`VICTORY_PIPELINE_WAIT_ONCE`, on).
11. **Stopped copying back what the game never reads** (`VICTORY_WC_NO_BACK=1`):
    94% of what shaders wrote went into memory the game marks write-combined,
    which its CPU does not read back. Copying back went from 62 to 10 ms a frame.
12. **Let Windows cache the game's files**: the game opened them without the
    file cache, so loading made thousands of tiny HDD reads a second.
    Launch to world went from 8 min 44 s to 7 min 5 s.
13. **Gave textures more of the card** (`VICTORY_TEXTURE_BUDGET_MB=3800`, was 3000).
    In the open world 8,700 textures waited (black) while the card still had
    1.4 GB of its budget free. With 3,800, paging fell to about 300 a second;
    some textures still wait in the busiest areas.
14. **Profiled the CPU** (a diagnostics build, in the world only): the threads
    that turn the game's draws into PC GPU commands use about 900 ms of CPU a
    frame across the cores. First fixes: one lookup of a buffer's copy per draw
    instead of up to three, and less waiting on a shared lock (test29, not
    measured yet).

### Set up Windows (the biggest fix for freezes)

15. **Freed space on my SSD** (about 12 GB: old app versions, caches, unused
   programs) so it could hold a page file.
16. **Put the page file on the SSD first**: C: 18 GB fixed, E: 1 GB growing to
    46 GB (registry `PagingFiles` = `c:\pagefile.sys 18432 18432`,
    `e:\pagefile.sys 1024 47104`, then restart). Windows had been paging to
    the busy HDD. The game's commit peaks near 39 GB, so keep the total above that.
17. **Kept the game's drive for reading only**: log, shader cache and page file
    on other drives; game folder excluded from Windows Search and Defender.
18. **Close browsers and other GPU apps** before playing: free RAM is the wall.

### Controller (DualShock 4)

- Works over USB or Bluetooth as the first gamepad; keyboard keys work at the same time.
- The game's rumble, a green light bar (`VICTORY_DS4_LIGHT=RRGGBB` or `off`), red when
  the battery is low, PS button for red-and-blue police lights; the launcher turns the
  light bar off when the game ends (`victory ds4-off`).

## What made it worse (I undid these)

| Tried | Result |
|---|---|
| Raising the game's process priority | froze the whole PC |
| `VICTORY_INPLACE=1` | stretched triangles when new areas stream in |
| `VICTORY_CARD_METER=1` | saves would not load |
| `VICTORY_CARD_HASH_WIDE=1`, `VICTORY_WINDOW_KB=1024` | GPU hangs |
| Other forks (Neptune, ScarlettPort family) on this PC | under 1 fps, or crashed at startup on Windows 10 |
| Reading ahead in the game's files (`VICTORY_DSTORAGE_READ_AHEAD_KB` 1024 or 128) | 18-64 GB extra read for 20-28% hits; more paging and freezes. Off (`0`) |
| VIctory-LITE's list of skipped GPU passes (`VICTORY_SKIP_PIPELINES`) | textures black or missing (the list skips the effects-heap defrag), no clear fps gain |

## Run it

1. Build: `cargo build --release -p victory`, copy `target\release\victory.exe`
   into a folder with the Agility SDK's `D3D12\` folder.
2. Edit the paths at the top of `scripts/lowend/play.ps1` (builds folder, game
   folder, data and cache folders), then:

```powershell
.\play.ps1 test20     # a build folder name; Series S by default
```

`scripts/lowend/versions.txt` lists what each build changed.

## Still open

- RAM is the wall: 0.3-1.5 GB free in the world, thousands of page-ins a second.
- The game's own reads keep the HDD busy; an SSD for the 208 GB game would help most.
- An old save sometimes won't load after a cold restart; a new game works.

Based on [VIctory](https://github.com/Marvisak/VIctory) and its forks (see
`docs/UPSTREAM-README.md`); GPL-3.0, see `LICENSE`.
