# VIctory: RX 7900 XTX + 32 GB DDR4 Stability & Performance Stack

A curated, tested build of the `VIctory` Xbox Series compatibility runtime tuned specifically for **AMD RDNA 3 (RX 7900 XTX, 24 GB VRAM)** systems running on **32 GB DDR4 RAM** (Windows 11).

Built on top of [`Belobug/VIctory-Belobug-AMD`](https://github.com/Belobug/VIctory-Belobug-AMD) (`a-publier` @ `4eb6cfd`), integrating key stability, visual, and CPU-throughput PRs from `Belobug`, `avatarmanz/VIctory-7900XTX`, `DexNom/VIctory`, and `jtapeg/VIctory-jp`, plus targeted local fixes for Windows AMD D3D12 stability and list-pool thrashing.

---

## Why Only These Files Are Included

This repository intentionally contains **only the open-source runtime source code, build configuration, and generic tuning presets** needed to compile and run cleanly:

1. **No game files or saves:** Retail console executables, archives, and save data are copyrighted and ~208 GB in size. Supply your own legally obtained copy locally.
2. **No AMD FidelityFX proprietary DLLs:** The PC FidelityFX FSR 4.1.2 upscaler requires `amd_fidelityfx_upscaler_dx12.dll` and `amd_fidelityfx_loader_dx12.dll` from AMD's official signed FidelityFX SDK (`v2.4.0`), which you should download directly from AMD.
3. **No shader caches, pipeline libraries, or logs:** Pre-translated shaders and DX12 pipeline caches are tied to your exact GPU architecture and Adrenalin driver version, and logs/saves contain machine-specific paths. Generating them locally takes ~2-3 minutes once per build/driver update.
4. **Repository hygiene:** Keeping `target/`, caches, and binaries out of git keeps `git clone` and `git pull` fast (a few megabytes) and clean.

---

## What Is Merged (and Why Each Fix Matters)

### 1. Fixing 32 GB RAM / 16 GB WDDM Shared GPU Memory Crashes (`0x8007000E`)
Windows WDDM caps D3D12 Shared GPU Memory (`UPLOAD`/`READBACK` heaps) at **50% of physical RAM (`16.0 GB` on a 32 GB PC)**. Dense city scenes previously exhausted shared memory (`no shared buffer`, `no upload buffer`, `no host list for a state prelude`), causing missing textures and `0x8007000E` crashes.

* **`avatarmanz/VIctory-7900XTX#433`** (`VICTORY_VIEW_POOL=1`, `VICTORY_UPLOAD_POOL=1`): pools and reuses transient shared/upload buffers instead of allocating 350-400 tiny committed buffers per frame.
* **`avatarmanz/VIctory-7900XTX#474`**: returns each host list's 4 MiB scratch chunks to the spare pool the moment its submission lands instead of holding them across the 64-submission bury lag (cuts spare scratch RAM from hundreds of MB down to ~29 MB).
* **`Belobug/VIctory-Belobug-AMD#620`**: shares state preludes from a pool instead of leaking a second `ID3D12CommandAllocator` per host list.
* **`Belobug/VIctory-Belobug-AMD#626`** (`VICTORY_LIST_TIGHT=85`): monitors WDDM aperture segments via `D3DKMTQueryStatistics` (the counter DXGI misses) and trims idle host lists before shared memory hits 100%.
* **`Belobug/VIctory-Belobug-AMD#625`**: bounds texture-store memory under host RAM pressure.

### 2. CPU Submission Throughput & Fixing the `Belobug#637` List-Thrash Regression
On 8-core AM4 CPUs (e.g. Ryzen 7 5700X3D) paired with an RX 7900 XTX, the bottleneck is CPU command-list translation and submission rather than GPU shading.

* **`Belobug/VIctory-Belobug-AMD#637`** (9 commits): unlocks `LANE.state` during unfold, adds lock-free wake, fuses `ask_once`/`stale` scans, removes per-frame `card_steps` allocations, adds 128-byte AVX2 `vptest` fast-skip in `shadow.rs`, shards `PLACED_TEXTURES`, and deduplicates `ID3D12RootSignature`.
* **Local fix for `Belobug#637` list-cap thrashing** (`crates/victory-gpu/src/pool.rs`, `crates/victory-gpu/src/list/thin.rs`): upstream `#637` introduced hardcoded `list::trim(32/128)` and `BACKS_MOST = 32` limits while Series X translates ~210 thin lists per frame, causing ~180 lists/frame to be destroyed and reallocated (triggering 555/sec synchronous `MakeResident + mapped()` GPU fence stalls). Removing the non-critical trim (relying on `VICTORY_LIST_TIGHT=85` and `critical_commit()` instead) and raising `BACKS_MOST` to `512` reduced `mapped()` stalls **9x** (`266,400` -> `35,200`) and cut `VICTORY_THIN` worker CPU time by **35%**.
* **`Belobug/VIctory-Belobug-AMD#477`** (`VICTORY_WC_NO_BACK=1`): keeps shader writes into write-combined title memory on the card, cutting readback stalls from `~28 ms` down to `~2-4 ms`.
* **`avatarmanz/VIctory-7900XTX#440`** (`VICTORY_JOIN_PARTS_DRAWS`, `VICTORY_FRAME_INTERVAL_DRAWS`, card-steps bounds) + **`jtapeg` `3884a0c`**: prevents intro video pacing issues and out-of-bounds card-step copies.

### 3. Visual Quality, Tree/Palm Flicker & AMD RDNA 3 Compiler Stability
* **`avatarmanz/VIctory-7900XTX#444`** (`VICTORY_OUTPUT`, `VICTORY_FSR_4K`, `VICTORY_FSR_VERSION`): unlocks PC FidelityFX FSR 4.1.2 at **`1920x1080` (`native` AA or `quality`)** or **`2560x1440` (`quality`)** instead of forcing 4K (`3840x2160`, 4x the render-target memory footprint).
* **`avatarmanz/VIctory-7900XTX#437` + `jtapeg/VIctory-jp` `d21dcfd`** (`VICTORY_TWIN_EXACT=1`): fixes disappearing trees and palms (`InstanceCulling:CS_Tree_BatchCull` null raw twins on non-16-byte-aligned buffers). Importantly, `d21dcfd` creates the raw view aligned to 16 bytes in a thread-local staged slot, shifts it via `move_raw`, and copies it via `CopyDescriptorsSimple` (preventing the Windows AMD D3D12 Device Lost crash that occurs with raw `#437` alone).
* **`DexNom/VIctory#56` (`b03da94`)**: fixes RDNA merged heap handles so AMD's DX12 shader compiler warms all ~3,600+ drawn pipelines with **0 compiler crashes** (`0xc0000005`).
* **Shader & lighting correctness:** `Belobug #345`, `#366`, `#433` (geometry shaders), `#581`, `#614`; `avatarmanz #272`, `#278`, `#279`, `#286`, `#296`, `#308`, `#314` (`VICTORY_AMBIENT_REFLECT`), `#329` (`VICTORY_NAN_GUARD=1`), `#336`, `#337`, `#390`, `#403`, and `VICTORY_PORT_CONSTANTS_ORDER`.

---

## Quick Start (Windows 11 + AMD RX 7000 + 32 GB RAM)

### 1. Build `victory.exe`
Requires Rust (`1.98+`, see `rust-toolchain.toml`) and MSVC C++ Build Tools + Windows 11 SDK (`x86_64-pc-windows-msvc`):

```powershell
cargo build --release -p victory
```

The release binary is written to `target\release\victory.exe`.

### 2. Add Official AMD FidelityFX SDK DLLs (for PC FSR 4.1.2)
Download AMD's signed **FidelityFX SDK `v2.4.0`** (DX12) and place these two files in a local folder (for example `<ROOT>\fidelityfx\`):
* `amd_fidelityfx_upscaler_dx12.dll`
* `amd_fidelityfx_loader_dx12.dll`

### 3. Configure Pagefile on 32 GB RAM PCs (Recommended)
Series X peaks at `~38-43 GB` private commit on 32 GB physical RAM. Ensure you have a fast NVMe pagefile (e.g. `16 GB` on `C:` + `32 GB` on a second NVMe drive, or `32-48 GB` on `C:`). A generic Admin PowerShell helper with a built-in `-Revert` flag is included at [`presets/Set-Pagefile-32GB.ps1`](presets/Set-Pagefile-32GB.ps1).

### 4. Pre-Translate Shaders & Pre-Warm Pipelines (Once per Build / Driver)
Run once before playing to eliminate live shader compilation stutter:

```powershell
.\presets\play-rx7900xtx-32gb.ps1 `
  -VictoryExe .\target\release\victory.exe `
  -GameExe "D:\Path\To\game_scarlett_master.exe" `
  -CacheDir ".\cache" `
  -DataDir ".\data" `
  -FidelityFxDir ".\fidelityfx" `
  -WarmOnly
```

### 5. Run the Game
* **Recommended for best FPS + Series X graphics (`1920x1080` Native FSR 4.1.2 AA, RT off):**
  ```powershell
  .\presets\play-rx7900xtx-32gb.ps1 `
    -VictoryExe .\target\release\victory.exe `
    -GameExe "D:\Path\To\game_scarlett_master.exe" `
    -CacheDir ".\cache" `
    -DataDir ".\data" `
    -FidelityFxDir ".\fidelityfx" `
    -Mode 1080p-native
  ```
* **Higher-res option (`2560x1440` Quality FSR 4.1.2, `1706x960 -> 2560x1440`, RT off):** pass `-Mode 1440p-quality`.
* **Using a GUI launcher (`CGBJ-Dev-Launcher`):** copy either JSON preset from `presets/` and replace `<GTAVI_ROOT>` with your local root path.
* **Stability tip:** keep AMD Adrenalin GPU tuning at **stock** during testing, and close heavy browser sessions (~2-3 GB RAM) before playing on 32 GB systems.

---

## Verified Baseline Telemetry

Measured on Windows 11, 8-core AM4 X3D CPU, 32 GB DDR4, RX 7900 XTX 24 GB (stock clocks, Series X, RT off, `2560x1440` PC FSR 4.1.2 Quality, 9.5-minute run):
* **Stability:** `0` crashes, `0` errors, `0` OOM buffer/prelude failures, `0` Device Lost, `0.0` null raw twins.
* **Frame rates:** `14.0-21.9 fps` in normal `3.3k-5.7k` draw scenes (`preparing 25-38 ms`, `copying back 2.7-4.0 ms`), `~12 fps` in dense `10k`-draw scenes. Dropping output to `1920x1080` reduces GPU wait (`~18 ms` avg at 1440p) and render-target memory overhead while retaining full Series X assets and lighting.
* **Pipeline warming:** `25,985` shaders translated (`0` failures); `3,619` drawn DX12 pipelines warmed in `8 s` (`0` compiler crashes).

---

## Outlook for the Future

What is still left to push 32 GB / RX 7000 systems cleanly to a **locked 30 fps** in dense open-world scenes:

1. **Native `0x218` compute pipelines (`DexNom/VIctory #98, #100, #101` / `jtapeg/VIctory-jp`):** Currently ~70-400 compute draws/frame are skipped because device method `0x218` (self-compiled title compute programs) is unimplemented on this branch. Porting `0x218` (and re-translating the shader cache for `TRANSLATOR_VERSION 8`) will restore those passes and enable clean console-native upscaling on Series S as well.
2. **Eliminating 32 GB pagefile paging (`peak_private_gb` `~42 GB` -> `<28 GB`):** On 32 GB DDR4, Windows still pages ~10 GB to NVMe during heavy world streaming, causing occasional `100-750 ms` `MakeResident` / landing stalls. Combining `avatarmanz#474` with carefully tuned pressure-aware sweeps (such as `avatarmanz#476`, tuned so it never thrashes active host lists) and tighter texture residency bounds will remove those transition dips.
3. **8-core CPU command-list scaling (`VICTORY_THIN`):** In 10k-draw Series X scenes, ~66,000-71,000 command-list calls/frame still consume `~460 ms` of aggregate worker CPU time per frame (`~60-80 ms` wall time on 8 cores). Further reducing per-call descriptor/state overhead in `list/thin.rs` and `descriptor/host.rs` is the main path to locked 30 fps in dense city areas on AM4 X3D / mid-range CPUs.
4. **Ray-traced indirect lighting (`-RayTracing`):** Currently kept off because RT adds ~30-40% frame-time overhead and still suffers from upstream lighting flicker and dark-interior settling issues. Once upstream stabilises RT lighting and BVH overhead, RDNA 3's 24 GB VRAM has plenty of headroom to revisit it.

---

## Credits & Upstream Projects

All core runtime architecture and upstream fixes belong to the respective open-source contributors across:
* [`Belobug/VIctory-Belobug-AMD`](https://github.com/Belobug/VIctory-Belobug-AMD)
* [`avatarmanz/VIctory-7900XTX`](https://github.com/avatarmanz/VIctory-7900XTX)
* [`DexNom/VIctory`](https://github.com/DexNom/VIctory)
* [`jtapeg/VIctory-jp`](https://github.com/jtapeg/VIctory-jp)
