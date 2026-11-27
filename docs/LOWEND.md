# Running on a low-end PC: what worked

Everything here was measured on one PC. Numbers are medians of the run log's
frame lines (one every 5 s) while in the world, Series S profile, PC FidelityFX
upscaler (1280x720 to 1920x1080). No game files are in this repository.

## The PC

| Part | What it is | Why it matters |
|---|---|---|
| CPU | Intel i7-4770, 4 cores / 8 threads (Haswell, 2013) | The console has 8 cores / 16 threads; no CLZERO, MONITORX, CLWB (emulated) |
| GPU | RTX 3050 8 GB, in a PCIe 2.0 x4 slot | 8 GB overflows; every card read of PC memory crosses a narrow bus |
| RAM | 16 GB DDR3, single channel (the board won't start with channel B filled) | The game process wants ~22 GB; paging is the main cause of freezes |
| Disks | C: 120 GB SATA SSD; D: (game, 208 GB) and E: 1 TB 7,200 rpm HDDs | Streaming and paging are disk-bound |
| OS | Windows 10 22H2 | Needs the Agility SDK (see below) |

## Where it stands

| Build | Scene | Median frame | Notes |
|---|---|---|---|
| v6 (start) | cutscene | 273-290 ms (3.5 fps) | spikes of 1-3.7 s from paging |
| test9 | busy, ~4,500 draws | 536 ms (1.9 fps) | |
| test14 / v15 | ~630 draws | 153 ms (6.5 fps) | best light scene |
| test20 + page file on SSD | 5 min, ~4,000 draws | 337 ms (3.0 fps), worst 0.59 s after load-in | no multi-second freezes |
| test20 | ~1,000 draws | 238 ms (4.2 fps) | |

## What worked (biggest first)

1. **Agility SDK beside the exe** (`D3D12\` folder, SDK 620, exports in
   `apps/victory/build.rs`): Windows 10's own D3D12 refuses the title's root
   signature flags (`0xc01`); without it the game crashes in Game Init.
2. **Quiet the title's hang watchdog** (`crates/victory-game/src/watchdog.rs`):
   on a slow PC its three checks deliberately crash the game (36 s and 32 min in).
3. **rpcrt4 GUID calls** (`modules/rpcrt4.rs`): the title loads rpcrt4.dll.
4. **Series S picture**: stack both present planes (world 1920x1080 under the
   3840x2160 UI plane) instead of showing only the first.
5. **Fill-ahead waits only on missed ranges** (v15): one miss used to switch it
   off for the whole run (165-227 ms of waiting a frame).
6. **Small shader-written copies read one frame ahead**
   (`VICTORY_COPY_STALE_SMALL=1`, v16): removed 250-340 ms copy waits a frame.
7. **Lock fixes** (v15/v16): lock-free descriptor slot look, buffer copies made
   with the lookup lock released, dropped D3D12 objects freed on a reaper thread.
8. **Textures stream** with `VICTORY_PAGE_WRITES=1` (map loaded slowly without it).
9. **Page file on the SSD first**: C: 18 GB fixed, E: 1 GB growing to 46 GB.
   Windows paged mostly to the busy HDD before (E: 100-2,000% busy); now mostly
   to C:. Frames over 2 s went away after the world loaded in.
10. **DirectStorage workers = 3** (`VICTORY_DSTORAGE_WORKERS=3`) and the read
    elevator (nearest read on the same file first): streaming kept up.
11. **Run log on another drive than the game** (`play.ps1` writes to E:), game
    folder excluded from Windows Search indexing and Defender scans.

## What did not work (don't retry)

| Tried | Result |
|---|---|
| Raising the process priority (AboveNormal) | froze the whole PC |
| `VICTORY_INPLACE=1` (card reads title memory in place) | stretched triangles when areas stream in |
| `VICTORY_CARD_METER=1` | save would not load |
| `VICTORY_CARD_HASH_WIDE=1` | GPU hang after 7 min |
| `VICTORY_WINDOW_KB=1024` | GPU hang |
| RwLock on the shadow buffer maps | 5-17 s freezes |
| `VICTORY_FRESH_ALLOCATOR`, releasing empty slabs | no gain (the driver keeps freed upload memory) |
| `VICTORY_CARD_FETCH_INFLIGHT=1` | fetched nothing, slower |
| Prefetching memory ahead | slower |
| `VICTORY_PAGE_WRITES=all` | many re-uploads, slower |
| Other forks run here (Neptune, ScarlettPort family) | under 1 fps, or crashed in Game Init on Windows 10 |

## Windows setup

- **Page files** (admin, then restart): registry `PagingFiles` =
  `c:\pagefile.sys 18432 18432` and `e:\pagefile.sys 1024 47104`. The game's
  commit peaks near 39 GB, so the total must stay above that.
- **Defender exclusions**: the game folder and the shader cache folder.
- **Keep the game's drive for reading only**: logs, cache and page file elsewhere.
- **Close other GPU and browser apps** while playing: free RAM is the wall.

## The launcher

`scripts/lowend/play.ps1` is the launcher used for every number above (paths
are this PC's: the builds in `D:\victory-builds\<version>`, the game in
`D:\victory-data\game\...`; edit them). `scripts/lowend/versions.txt` lists what
each numbered build changed. Usage:

```powershell
.\play.ps1 test21        # a given build, Series S
.\play.ps1 -SeriesX      # the 4K Series X path
```

## Game settings (not yet verified)

The title keeps PC-style settings in its storage:
`<data>\7952987A\storage\settings\settings.xml`. Lowered for this PC:
`lodScale` 0.65, `grassLod` 0.3, `vehicleHDCount` 1, water reflection 256x128
without SSR, `ssroSampleCount` 1, and off: motion blur, ray-traced dynamic
shadows, particle and tinted shadows, sharpening. Whether the console build
honours them is not measured yet.

## Ideas from other forks, not ported yet

Measured by their authors on much faster PCs:

| Idea | Fork | Their result |
|---|---|---|
| Whole-program-optimized build (LTO, one codegen unit) | VIctoryUnified | -7% frame time |
| Render at half scale through the PC FSR DLL (`VICTORY_RENDER_SCALE=0.5`) | VIctoryUnified / megafork | 51 to 45 ms; card 69% busy |
| 11-11-10 float targets instead of 16-bit (`VICTORY_E5_TARGETS`) | VIctoryUnified | -15% |
| Skip the top texture level on 8 GB cards (`VICTORY_TEXTURE_SKIP_MIPS`) | LNX-victory | ~4 GB less card memory |
| Wait for a pipeline once at most (`VICTORY_PIPELINE_WAIT_ONCE`) | nvidia-megafork | no repeated stalls |

## Still unsolved

- A save sometimes won't load (fails 1 min 45 s after the story file opens;
  seen after a cold restart). A new game works.
- RAM: 0.3-1.5 GB free in the world, thousands of page-ins a second.
- The game's own reads saturate the HDD (D: 140-280% busy).
