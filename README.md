<div align="center">

# VIctory Low-End

**The Xbox Series build of GTA VI, running on an old, low-end PC.**<br>
What I changed to get there, and every number measured on this one PC.

[![Release](https://img.shields.io/github/v/release/Bobby120120/VIctory-LowEnd?label=release&color=2ea44f)](https://github.com/Bobby120120/VIctory-LowEnd/releases/latest)
[![License](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)
[![Rust](https://img.shields.io/badge/built%20with-Rust-orange)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-0078d4)](#run-it)

Based on [VIctory](https://github.com/Marvisak/VIctory). No game files here: bring your own dump.

**[⬇ Download the latest build](https://github.com/Bobby120120/VIctory-LowEnd/releases/latest)** · [Run it](#run-it) · [Questions and results](https://github.com/Bobby120120/VIctory-LowEnd/discussions)

</div>

**Is this for you?** You have your own Xbox Series dump of the game and a PC that is
not a high-end one: 16 GB of RAM, an 8 GB card, maybe a hard disk. This fork is
what it took to get into the world on such a PC, with every change measured.

---

## At a glance

| CPU | GPU | RAM |
|:---:|:---:|:---:|
| Intel i7-4770 | RTX 3050 8 GB | 16 GB DDR3 |

| Where | fps |
|---|:---:|
| Menus and loading screens | **30** (the game's own cap) |
| In the world, light areas | **3.9 - 5.6** |
| In the world, busy areas | **3.3 - 4.6** |
| Cutscenes | **~3.5** |
| Launch to the world | **~7 min** (game on an HDD) |

**Busy areas, by build** (median fps, 4,000+ draws a frame):

```mermaid
xychart-beta
    x-axis ["test9", "test20", "test22", "v17", "test27", "test28p", "v18"]
    y-axis "fps" 0 --> 5
    bar [1.9, 3.0, 3.1, 3.5, 3.6, 3.8, 4.6]
```

## Contents

- [Results](#results)
- [What I did to get there](#what-i-did-to-get-there)
- [What made it worse](#what-made-it-worse)
- [Run it](#run-it)
- [Help and results](#help-and-results)
- [Still open](#still-open)

## Results

Series S profile, PC FidelityFX upscaler (1280x720 to 1920x1080; from test36 the
game renders at half its output size). Medians of the run log's frame lines while
in the world.

| Build | Scene | Median frame | Notes |
|---|---|---|---|
| First working build | cutscene | 273-290 ms (3.5 fps) | 1-3.7 s freezes from paging |
| test9 | busy, ~4,500 draws | 536 ms (1.9 fps) | |
| v15 | light, ~630 draws | 153 ms (6.5 fps) | best light scene |
| test20 + page file on the SSD | ~4,000 draws | 337 ms (3.0 fps) | no multi-second freezes |
| test22 (optimized build) | ~1,000 then ~4,700 draws | 178 ms (5.6 fps), then 323 ms (3.1 fps) | |
| **v17** (test25) | ~1,800 draws | 257 ms (3.9 fps) | copy-back 62 to 10 ms a frame, loads 1 min 39 s faster |
| test27 (open world) | ~4,000 draws | 280 ms (3.6 fps) | worst frame 0.68 s |
| test28p (profiling build) | ~6,300 draws | 266 ms (3.8 fps) | heaviest scene yet; paging down to 305/s, worst frame 0.38 s |
| test36 | ~6,200 draws | 306 ms (3.3 fps) | packed render targets, half render scale; 401 ms in the first 5 min (paging) |
| **v18** (test37) | ~4,600 draws | 217 ms (4.6 fps) | + every game buffer on the card; no frame over 2 s in the last 10 min |

<details>
<summary><b>Overall, 15 minutes in the world (test22)</b></summary>

| | |
|---|---|
| Median | 3.2 fps (314 ms a frame) |
| Average | 2.1 fps |
| Range of 5-minute stretches | 3.1 to 5.6 fps |
| Worst frame | 6.9 s once in the first minutes; 3.4 s after that |

</details>

## What I did to get there

I tested one change at a time (about 37 test builds), played each into the
world, measured it, and kept only what helped.

### 1. Made it run at all

1. **Added the D3D12 Agility SDK beside the exe** (`D3D12\`, SDK 620; exports in
   `apps/victory/build.rs`). Without it, Windows 10's own D3D12 refused the
   game's root signatures and it crashed during startup.
2. **Switched off the game's hang watchdog** (`crates/victory-game/src/watchdog.rs`).
   Loading is slow enough here that the game thought it froze and crashed
   itself on purpose.
3. **Answered the game's rpcrt4 calls** (`crates/victory-hle/src/modules/rpcrt4.rs`).
4. **Fixed the Series S black screen**: both present planes are drawn (world
   under menus/HUD); only the first was shown before.

### 2. Raised the frame rate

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
    which its CPU does not read back. Copy-back went from 62 to 10 ms a frame.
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

15. **Kept every game buffer's copy on the card** (`VICTORY_CARD_BUFFERS_MIN_KB=64`,
    `VICTORY_CARD_CHANGED_LIST=1`): buffers under 1 MiB were read from PC RAM over
    the PCIe 2.0 x4 slot every frame. With them on the card, frames went from
    331-355 ms (test33) to 217 ms (test37).
16. **Packed render targets** (`VICTORY_E5_TARGETS=r11g11b10`): the console's
    shared-exponent color targets were stood in by 64-bit float ones; a packed
    32-bit float format halves what they cost the card.
17. **Rendered at half size** (`VICTORY_RENDER_SCALE=0.5`, from Keel62155/VIctoryUnified):
    sets the game's own FidelityFX render scale. Only for the build it was made
    for (`crates/victory-loader/src/hooks.rs` checks the build and every byte first).

### 3. Set up Windows (the biggest fix for freezes)

18. **Freed space on my SSD** (about 12 GB: old app versions, caches, unused
    programs) so it could hold a page file.
19. **Put the page file on the SSD first**: C: 18 GB fixed, E: 1 GB growing to
    46 GB (registry `PagingFiles` = `c:\pagefile.sys 18432 18432`,
    `e:\pagefile.sys 1024 47104`, then restart). Windows had been paging to
    the busy HDD. The game's commit peaks near 39 GB, so keep the total above that.
20. **Kept the game's drive for reading only**: log, shader cache and page file
    on other drives; game folder excluded from Windows Search and Defender.
21. **Closed browsers and other GPU apps** before playing: free RAM is the wall.

## What made it worse

I undid all of these.

| Tried | Result |
|---|---|
| Raising the game's process priority | froze the whole PC |
| `VICTORY_INPLACE=1` | stretched triangles when new areas stream in |
| `VICTORY_CARD_METER=1` | saves would not load |
| `VICTORY_CARD_HASH_WIDE=1`, `VICTORY_WINDOW_KB=1024` | GPU hangs |
| Reading ahead in the game's files (`VICTORY_DSTORAGE_READ_AHEAD_KB` 1024 or 128) | 18-64 GB extra read for 20-28% hits; more paging and freezes |
| VIctory-LITE's list of skipped GPU passes (`VICTORY_SKIP_PIPELINES`) | textures black or missing, no clear fps gain |
| `VICTORY_CARD_WINDOWS_MB=512` (the game's memory windows on the card) | card lost 2.5 min into the world (MMU fault in a shader) |
| `VICTORY_COPY_CHANGED=1` (send only changed bytes) | copies took 72-139 ms a frame, 35-52 without (test33) |
| Other forks (Neptune, ScarlettPort family) on this PC | under 1 fps, or crashed at startup |

## Run it

**Needs:** Windows 10 or 11 x64, a CPU with AVX2 (Intel 4th gen / AMD Ryzen or
newer), a DirectX 12 card, your own Xbox Series dump of the game, and with 16 GB
of RAM a page file of 24 GB or more, on an SSD if you can (the game commits up to
39 GB; see [Set up Windows](#3-set-up-windows-the-biggest-fix-for-freezes)).

**The quick way (no build):**

1. Download `VIctory-LowEnd-v18.zip` from the [latest release](https://github.com/Bobby120120/VIctory-LowEnd/releases/latest) and unzip it into a folder of its own.
2. Edit the paths at the top of `play.ps1` (builds folder, game folder, data and cache folders).
3. In PowerShell, from that folder:

   ```powershell
   .\play.ps1 v18     # Series S by default
   ```

Getting into the world takes about 7 minutes with the game on a hard disk.

**Build it yourself** (Rust stable):

```powershell
$env:RUSTFLAGS = '-Ctarget-cpu=native'
cargo build --profile fast -p victory
```

Put `target\fast\victory.exe` in a folder with the Agility SDK's `D3D12\` folder
(the release zip has one), then run it with [`scripts/lowend/play.ps1`](scripts/lowend/play.ps1) as above.

Every setting the launcher uses has a comment saying why.
[`scripts/lowend/versions.txt`](scripts/lowend/versions.txt) lists what each version changed.

## Help and results

- **Something broke?** [Open an issue](https://github.com/Bobby120120/VIctory-LowEnd/issues/new/choose)
  with your CPU, GPU, RAM and the end of your run log.
- **Got it running?** Post your PC and fps in
  [Discussions](https://github.com/Bobby120120/VIctory-LowEnd/discussions): results
  from other low-end PCs show which changes help beyond this one.
- **A star** helps other low-end PC owners find this.

## Still open

- **RAM is the wall**: 0.3-1.9 GB free in the world, and the busiest areas page.
- **The HDD**: the game's own reads keep it busy; an SSD for the 208 GB game would help most.
- **The CPU**: with v18 the card is about 55% busy; turning the game's draws into
  PC GPU commands is now the limit.
- **Card memory**: in the busiest open-world areas some textures still wait. Smaller
  textures for 8 GB cards are next.

---

<sub>Based on [VIctory](https://github.com/Marvisak/VIctory) and its forks (upstream notes in
[`docs/UPSTREAM-README.md`](docs/UPSTREAM-README.md)). GPL-3.0, see [`LICENSE`](LICENSE).</sub>
