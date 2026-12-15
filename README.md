<div align="center">

# VIctory Low-End

**The Xbox Series build of GTA VI, running on an old, low-end PC.**<br>
Now based on [VODKA](https://github.com/skuza-oss/vodka) v0.6.0, with fixes and settings for low-end PCs.

[![Release](https://img.shields.io/github/v/release/Bobby120120/VIctory-LowEnd?label=release&color=2ea44f)](https://github.com/Bobby120120/VIctory-LowEnd/releases/latest)
[![License](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

No game files here: bring your own dump.

**[⬇ Download](https://github.com/Bobby120120/VIctory-LowEnd/releases/latest)** · [Run it](#run-it) · [Questions and results](https://github.com/Bobby120120/VIctory-LowEnd/discussions)

</div>

---

## Why VODKA now

[VODKA](https://github.com/skuza-oss/vodka) by skuza is a fork of [larp](https://github.com/larpcity/larp), which v19 and v20 used.
On my PC it feels smoother, so from v21 this repo is VODKA's source (v0.6.0, commit `88d765f7`) plus:

- **Faster start (v22):** what a start reads from the disk is written down and read ahead the next time. On my PC the game takes input after 71 seconds, was 121.
- **New shadows don't stop the game (v22):** a shadow that isn't built yet is left out for a moment (0.4 seconds, mostly) instead of freezing the picture.
- **Fewer freezes from the log (v22):** writing the log no longer holds up the game.
- **Shadows built ahead:** `prepare-shadows.cmd` builds, once, the shadows that otherwise freeze the game the first time you see them (up to 2.4 seconds on my PC).
- **Crash fixes:** a script that read from an empty address, and a race in the game's own memory allocator (the second one from larp and later VODKA versions).
- **Object detail stays where you set it:** the game put it back to full after about a minute.
- **Save backups:** the saves of your last 10 starts are kept.
- **Smaller changes:** graphics memory the driver refused is asked for again after 10 seconds, the start waits 10 seconds (not 3) for pipelines that come late from a hard disk, one graphics thread runs at a lower priority, and the log shows disk reads and page faults for slow frames.

It needs an NVIDIA RTX card. For AMD, use [larp](https://github.com/larpcity/larp/releases).

## My PC

| Part | What |
|---|---|
| CPU | Intel i7-4770 |
| GPU | RTX 3050 |
| RAM | 16 GB DDR3 |
| Game drive | hard disk |
| OS | Windows 10 |

## Results

Median fps in the world. Higher is better.

| Version | Scene | fps |
|---|---|:---:|
| v15 | light | 6.5 |
| v17 | medium | 3.9 |
| v18 | busy | 4.6 |
| v19 (larp) | busy | 10.0 |
| v20 (larp 1.3.0) | busier | 8.5 |
| **v21 (VODKA 0.6.0)** | 2 hours of play | **about 10.7** |
| **v22 (VODKA 0.6.0)** | busier, while sharing the screen | **about 8.3** |

v19 was measured on 2026-12-08 at 1080p with low settings and `stream_budget = 6236`: median over the first 5 minutes of play, no crashes. The card was 89% busy, so it is the limit.
v20 was measured the same way on 2026-12-09, but later in the story: about 7,500 draws a frame against about 4,800, so the two numbers are not the same scene. 9.0 fps over the next 10 minutes, no crashes, card 82% busy.

v21 is the median of one long session on 2026-12-12 at 1080p (about 4,300 draws a frame), from frames that took 65 ms or longer: the log leaves out faster ones. Different place and method, so don't compare it directly with v19 and v20. No crashes. It still stutters: about 11 freezes over 0.3 seconds every 10 minutes, down from 17 before the shadow step and fixes.

v22 is the median of 1 hour 52 minutes on 2026-12-14, measured like v21 but in busier places and while sharing the screen in a call. No crashes. In equally busy places, without the screen sharing, a frame takes about as long as in v21: v22 is about freezes and loading, not more fps.

## Run it

You need an NVIDIA RTX card, a CPU with AVX2 and Windows 10 or 11.

1. Download the `VIctory-LowEnd` zip from the [latest release](https://github.com/Bobby120120/VIctory-LowEnd/releases/latest) and unzip it. Everything but the game is in it.
2. Run `configure.cmd` and give it your game folder. It also asks to raise NVIDIA's shader memory for `vodka.exe`: say yes, or the game can crash.
3. Run `prepare-shadows.cmd` once. Wait until the game takes input, then close it. You can stop it and run it again later.
4. Start with `series-x.cmd`. The first start is the slowest, and new places stutter the first time you see them.

Coming from v21? Copy its `data` and `cache` folders into the new folder and run `configure.cmd`. Nothing is built again.

Coming from v19 or v20? Copy the `saves` folder from the old `data\7952987A` into the new one. Don't copy `settings.ini` or `cache`.

### Low-end settings

They are already set in the zip: DLSS ultra performance, FSR frame generation 2x, low shadows, 50% crowds and traffic.
Change them in the game with **F10**. Resolution, frame rate and texture budget are in `options.ini`.

### What I learned

- **Walls, ground and textures flicker:** global illumination set to low. Leave it at default.
- **Map flickers between two shapes:** Reflex Boost. Leave Reflex at default.
- **Map won't open, saving says out of storage, textures load and drop:** `stream_budget` too low. 6236 (the game's own) fixed all of it on my 8 GB card.
- **Stutter after changing settings:** new pipelines are built for the new settings. It goes away once they're built.
- **Ground black on the map:** map multisampling turned on. Leave it at default.

### Keys

F9 performance panel, F10 settings and controls, Esc pause.
More about keys, mods and ultrawide: [VODKA's own README](docs/VODKA-README.md).

### Build it

`cargo build --release -p larp` makes `target\release\vodka.exe` and `target\shader-replace`. It needs the Visual Studio C++ tools and `dxc` (Windows SDK). The release was built with `RUSTFLAGS=-C target-cpu=x86-64-v3`, fat LTO and one codegen unit. Put both beside the launcher files in [`scripts/lowend/package`](scripts/lowend/package), with the `D3D12`, `dlss` and `fsr` folders from the release zip.

## Help and results

- **Something broke?** [Open an issue](https://github.com/Bobby120120/VIctory-LowEnd/issues/new/choose) with your CPU, GPU, RAM and `logs\play.log`.
- **Got it running?** Post your PC and fps in [Discussions](https://github.com/Bobby120120/VIctory-LowEnd/discussions).

---

<sub>The code is [VODKA](https://github.com/skuza-oss/vodka) by skuza and its contributors
(their README: [`docs/VODKA-README.md`](docs/VODKA-README.md)), a fork of
[larp](https://github.com/larpcity/larp) by larpcity, which is based on
[VIctory](https://github.com/Marvisak/VIctory). Older versions are in this repo's
history and tags. GPL-3.0, see [`LICENSE`](LICENSE).</sub>
