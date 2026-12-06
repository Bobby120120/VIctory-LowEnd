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

---

## My PC

| Part | What |
|---|---|
| CPU | Intel i7-4770 (4 cores, 8 threads) |
| GPU | NVIDIA RTX 3050 8 GB, in a PCIe 2.0 x4 slot |
| RAM | 16 GB DDR3, single channel |
| Game drive | hard disk |
| OS | Windows 10 |

## Contents

- [Results](#results)
- [What I did to get there](#what-i-did-to-get-there)
- [What made it worse](#what-made-it-worse)
- [Run it](#run-it)
- [Keyboard](#keyboard)
- [Help and results](#help-and-results)

## Results

Median fps in the world, Series S profile. Higher is better.

| Build | Scene | fps |
|---|---|:---:|
| First working build | cutscene | 3.5 |
| test9 | busy | 1.9 |
| v15 | light | 6.5 |
| test20 | busy | 3.0 |
| test22 | light / busy | 5.6 / 3.1 |
| **v17** | medium | **3.9** |
| test27 | busy | 3.6 |
| test28p | very busy | 3.8 |
| test36 | very busy | 3.3 |
| **v18** | busy | **4.6** |

## What I did to get there

One change at a time (about 37 test builds), each played into the world and
measured; I kept only what helped. Every setting is explained in
[`play.ps1`](scripts/lowend/play.ps1).

- **Made it start:** the D3D12 Agility SDK beside the exe (Windows 10 needs it),
  the game's hang watchdog off (slow loading tripped it), the Series S black
  screen fixed.
- **Less waiting:** shader results read a frame ahead, each new shader waited
  for once, nothing copied back that the game never reads, fewer lock waits.
- **Less for the card and the slow PCIe slot:** every game buffer kept on the
  card, packed render targets, the game rendered at half size, more card memory
  for textures.
- **Faster loading:** Windows' file cache for the game's files, 3 DirectStorage
  workers, nearest reads first on the hard disk.
- **An optimized build** for the CPU (whole-program optimization).

### Set up Windows

The biggest fix for freezes:

- **A page file on the SSD**, 24 GB or more in all (the game commits up to 39 GB).
- **The game's drive for reading only:** log, shader cache and page file on
  other drives; the game folder left out of Windows Search and Defender.
- **Browsers and other GPU apps closed** before playing: free RAM is the wall.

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
39 GB; see [Set up Windows](#set-up-windows)).

**The quick way (no build):**

1. Download `VIctory-LowEnd-v18.zip` from the [latest release](https://github.com/Bobby120120/VIctory-LowEnd/releases/latest) and unzip it into a folder of its own.
2. Edit the paths at the top of `play.ps1` (builds folder, game folder, data and cache folders).
3. In PowerShell, from that folder:

   ```powershell
   .\play.ps1 v18     # Series S by default
   ```

Getting into the world takes about 7 minutes with the game on a hard disk.

### Keyboard

The game window must be in front. With a controller connected, the keys work
on top of it.

| Key | Xbox button |
|---|---|
| W A S D | left stick (move) |
| I J K L | right stick (camera) |
| Z / C | left / right trigger |
| Q / E | LB / RB |
| F / H | left / right stick press |
| Enter | A |
| Backspace | B |
| X / Y | X / Y |
| Arrow keys | D-pad |
| Esc | Menu |
| Tab | View |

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

---

<sub>Based on [VIctory](https://github.com/Marvisak/VIctory) and its forks (upstream notes in
[`docs/UPSTREAM-README.md`](docs/UPSTREAM-README.md)). GPL-3.0, see [`LICENSE`](LICENSE).</sub>
