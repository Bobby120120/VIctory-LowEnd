<div align="center">

# VIctory Low-End

**The Xbox Series build of GTA VI, running on an old, low-end PC.**<br>
Now based on [larp](https://github.com/larpcity/larp) v1.3.0-rc.1, with settings tuned for low-end PCs.

[![Release](https://img.shields.io/github/v/release/Bobby120120/VIctory-LowEnd?label=release&color=2ea44f)](https://github.com/Bobby120120/VIctory-LowEnd/releases/latest)
[![License](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

No game files here: bring your own dump.

**[⬇ Download](https://github.com/Bobby120120/VIctory-LowEnd/releases/latest)** · [Run it](#run-it) · [Questions and results](https://github.com/Bobby120120/VIctory-LowEnd/discussions)

</div>

---

## Why larp now

Up to v18 this repo was my own low-end fork of [VIctory](https://github.com/Marvisak/VIctory).
[larp](https://github.com/larpcity/larp) comes from the same code and builds every
pipeline before you spawn, so the game doesn't drop draws while you play. On my PC
it runs more than twice as fast as v18, so from v19 this repo is larp's source
(v20: v1.3.0-rc.1, commit `a6a5cf92`) plus my low-end settings.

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
| **v19 (larp)** | busy | **10.0** |
| **v20 (larp 1.3.0)** | busier | **8.5** |

v19 was measured on 2026-12-08 at 1080p with the settings below and `stream_budget = 6236`: median over the first 5 minutes of play, no crashes. The card was 89% busy, so it is the limit.
v20 was measured the same way on 2026-12-09, but later in the story: about 7,500 draws a frame against about 4,800, so the two numbers are not the same scene. 9.0 fps over the next 10 minutes, no crashes, card 82% busy.

## Run it

1. Download the `VIctory-LowEnd` zip from the [latest release](https://github.com/Bobby120120/VIctory-LowEnd/releases/latest) and unzip it. Everything but the game is in it.
2. Run `configure.cmd` and give it your game folder.
3. `options.ini` already has `stream_budget = 6236` (the game's own; `default` lets larp cut it to a third of the card).
4. Start with `series-x.cmd`. The first start builds every pipeline (on my PC: 2.5 hours). Later starts load them in about a minute.
5. Optional, for faster loading: right-click `2b-Optional-Defender-Exclusion-RunAsAdmin.bat` → Run as administrator.

### Low-end settings

[`scripts/lowend/larp-fast-settings.py`](scripts/lowend/larp-fast-settings.py) sets them all in one go (needs Python, larp closed). Use the copy in the release zip:

```powershell
python larp-fast-settings.py data\7952987A\settings.ini
```

The main ones: DLSS ultra performance, almost everything else low, shadows low or off.
You can also set them in the game with **F10**.

### What I learned

- **Walls, ground and textures flicker:** global illumination set to low. Leave it at default. The script in this source still sets it to low; the one in the release zip does not.
- **Map flickers between two shapes:** Reflex Boost or frame generation (larp issue #1708). Leave Reflex at default.
- **Map won't open, saving says out of storage, phone apps slow, textures load and drop:** `stream_budget` too low. On an 8 GB card `default` means 2424 MB, which fills and refuses millions of loads a minute. 6236 (the game's own) fixed all of it and the card still used only about 5.9 GB.
- **Slow menu and map, stutter after changing settings:** larp builds new pipelines for the new settings. It goes away once they're built.
- **Frame cap:** larp goes up to 60. With 2x frame generation that shows up to 120.
- **Icon map stuck on a blue screen:** Series S (`series-s.cmd`) gives the game less streaming memory. Use `series-x.cmd`.
- **Ground black on the map:** Map multisampling turned on. The game's own value is off; leave it.
- **Faster starts with two hard disks (build of this repo):** keep the pipelines on the disk the game is not on (`LARP_PIPELINE_CACHE_DIR`), and the set a start loads on the other one (`LARP_PIPELINE_STARTUP_DIR`, filled by [`scripts/lowend/copy-startup-pipelines.ps1`](scripts/lowend/copy-startup-pipelines.ps1) after the game closes). Both disks then read at once. v20 loads its pipelines in 53 s (v19 from one disk: about 3 minutes); larp 1.3.0's own warm list helps too, so the split's part alone is not measured.

### Keys

F9 performance panel, F10 settings, Esc / P / M pause and map.
All keys: [`docs/controls-and-input.md`](docs/controls-and-input.md).

## Help and results

- **Something broke?** [Open an issue](https://github.com/Bobby120120/VIctory-LowEnd/issues/new/choose) with your CPU, GPU, RAM and `logs\play.log`.
- **Got it running?** Post your PC and fps in [Discussions](https://github.com/Bobby120120/VIctory-LowEnd/discussions).

---

<sub>The code is [larp](https://github.com/larpcity/larp) by larpcity and its contributors
(their README: [`docs/LARP-README.md`](docs/LARP-README.md)), based on
[VIctory](https://github.com/Marvisak/VIctory). Versions up to v18 are in this repo's
history and tags. GPL-3.0, see [`LICENSE`](LICENSE).</sub>
