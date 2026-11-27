# VIctory: RX 7900 XTX + 32 GB DDR4 Stability & Performance Stack

A curated, tested build of the `VIctory` Xbox Series compatibility runtime tuned specifically for **AMD RDNA 3 (RX 7900 XTX, 24 GB VRAM)** systems running on **32 GB DDR4 RAM** (Windows 11).

Built on top of [`Belobug/VIctory-Belobug-AMD`](https://github.com/Belobug/VIctory-Belobug-AMD) (`a-publier` @ `4eb6cfd`), integrating stability, visual, CPU-throughput, and full Memory Stack (Groups A-D + GPU compute texture detiling) improvements across `Belobug`, `avatarmanz/VIctory-7900XTX`, `DexNom/VIctory`, `jtapeg/VIctory-jp`, `MTrv0/VIctory-AMD-UM`, and `skornuta`, plus targeted local fixes for Windows AMD D3D12 stability and list-pool thrashing.

---

## What Is New in This Update (Wave 3: Memory Stack Groups A-D + GPU Detile)

> **Important if updating from an earlier commit:** `VICTORY_BINDLESS_FEEDBACK=1` instruments translated shaders to track bindless texture usage. After pulling and rebuilding, **re-run `victory.exe shaders` and `victory.exe warm --used --again`** with `VICTORY_BINDLESS_FEEDBACK=1` set (or run `presets/play-rx7900xtx-32gb.ps1 ... -WarmOnly`) so your shader and pipeline caches match.

1. **GPU Compute Texture Detiling + Ring Trim (`VICTORY_GPU_DETILE=1`, Memory Stack Group D):**
   * Offloads Xbox texture detiling from CPU worker threads directly onto an AMD GPU compute shader (`crates/victory-gpu/src/detile.rs`), freeing CPU cores during heavy world streaming.
   * Includes dynamic ring trimming (`VICTORY_GPU_DETILE_TRIM=1`, `512 MB` raw/out caps, `64 MB` small threshold) so detile rings stay lean (`~32 MB` steady state).
   * Verified live over a 17-minute run: **`987,338` GPU-detiled uploads (`412.8 GB` of title memory) across `7,154,454` compute dispatches**, with `0` errors.
2. **Two-Line Slot Eviction + Bindless GPU Usage Feedback (`VICTORY_SLOT_EVICT=1`, `VICTORY_BINDLESS_FEEDBACK=1`, Memory Stack Groups B+C):**
   * Shaders record which bindless view-heap slots are actively sampled (`crates/victory-gpu/src/feedback.rs`), letting two-line eviction (`45%` high / `38%` low / `256 MB` step) safely park and evict genuinely unused textures instead of evicting active ones.
   * Verified live over 17 minutes: **`20,913` idle slots evicted (`7,399 MB` VRAM reclaimed)**, holding VRAM steadily under budget (`20.7 / 23.2 GB`).
3. **Allocator Trim, Indirect Budget Packing & Piece Comparison (`skornuta` Group A):**
   * `VICTORY_ALLOCATOR_TRIM=1`: trims unused command allocator memory cleanly.
   * `VICTORY_BUDGET_PACK=1`: packs indirect-work budgets tightly instead of wasting standalone buffers.
   * `VICTORY_COMPARE_PIECES=1`: leaner card-copy piece comparisons.
4. **`MTrv0/VIctory-AMD-UM` Stability & Commit Guards:**
   * `32 MiB` compare `saturating_sub` underflow fix, `PLACED_BY_VIEW` fast lookup, `VICTORY_SPARE_COMMIT_MB=2048` commit headroom reserve, `VICTORY_WINDOW_KB=1024`, `VICTORY_WINDOW_TAILS=1`, `VICTORY_TEXTURE_DUE_TURNS=0`, and `VICTORY_TEXTURE_PARTIAL_SOON=0`.

---

## Why Only These Files Are Included

This repository intentionally contains **only the open-source runtime source code, build configuration, and generic tuning presets** needed to compile and run cleanly:

1. **No game files or saves:** Retail console executables, archives, and save data are copyrighted and ~208 GB in size. Supply your own legally obtained copy locally.
2. **No AMD FidelityFX proprietary DLLs:** The PC FidelityFX FSR 4.1.2 upscaler requires `amd_fidelityfx_upscaler_dx12.dll` and `amd_fidelityfx_loader_dx12.dll` from AMD's official signed FidelityFX SDK (`v2.4.0`), which you should download directly from AMD.
3. **No shader caches, pipeline libraries, or logs:** Pre-translated shaders and DX12 pipeline caches are tied to your exact GPU architecture, Adrenalin driver version, and active shader switches (`VICTORY_NAN_GUARD`, `VICTORY_BINDLESS_FEEDBACK`, etc.). Generating them locally takes ~2-3 minutes once per build/driver update.
4. **Repository hygiene:** Keeping `target/`, caches, and binaries out of git keeps `git clone` and `git pull` fast (a few megabytes) and clean.

---

## Full Merged Stack (and Why Each Fix Matters)

### 1. 32 GB RAM / 16 GB WDDM Shared GPU Memory & VRAM Management (`0x8007000E` Fixes)
Windows WDDM caps D3D12 Shared GPU Memory (`UPLOAD`/`READBACK` heaps) at **50% of physical RAM (`16.0 GB` on a 32 GB PC)**. Dense city scenes previously exhausted shared memory (`no shared buffer`, `no upload buffer`, `no host list for a state prelude`), causing missing textures and `0x8007000E` crashes.

* **Memory Stack Groups A-D** (`VICTORY_ALLOCATOR_TRIM`, `VICTORY_BUDGET_PACK`, `VICTORY_COMPARE_PIECES`, `VICTORY_SLOT_EVICT`, `VICTORY_BINDLESS_FEEDBACK`, `VICTORY_GPU_DETILE`) + **`MTrv0/VIctory-AMD-UM`** (`VICTORY_SPARE_COMMIT_MB`, `PLACED_BY_VIEW`, `32 MiB` compare fix).
* **`avatarmanz/VIctory-7900XTX#433`** (`VICTORY_VIEW_POOL=1`, `VICTORY_UPLOAD_POOL=1`): pools and reuses transient shared/upload buffers instead of allocating 350-400 tiny committed buffers per frame.
* **`avatarmanz/VIctory-7900XTX#474`**: returns each host list's 4 MiB scratch chunks to the spare pool the moment its submission lands instead of holding them across the 64-submission bury lag.
* **`Belobug/VIctory-Belobug-AMD#620`**: shares state preludes from a pool instead of leaking a second `ID3D12CommandAllocator` per host list.
* **`Belobug/VIctory-Belobug-AMD#626`** (`VICTORY_LIST_TIGHT=85`): monitors WDDM aperture segments via `D3DKMTQueryStatistics` (the counter DXGI misses) and trims idle host lists before shared memory hits 100%.
* **`Belobug/VIctory-Belobug-AMD#625`**: bounds texture-store memory under host RAM pressure.

### 2. CPU Submission Throughput & Fixing the `Belobug#637` List-Thrash Regression
On 8-core AM4 CPUs (e.g. Ryzen 7 5700X3D) paired with an RX 7900 XTX, the primary bottleneck is CPU command-list translation and submission rather than GPU shading.

* **`Belobug/VIctory-Belobug-AMD#637`** (9 commits): unlocks `LANE.state` during unfold, adds lock-free wake, fuses `ask_once`/`stale` scans, removes per-frame `card_steps` allocations, adds 128-byte AVX2 `vptest` fast-skip in `shadow.rs`, shards `PLACED_TEXTURES`, and deduplicates `ID3D12RootSignature`.
* **Local fix for `Belobug#637` list-cap thrashing** (`crates/victory-gpu/src/pool.rs`, `crates/victory-gpu/src/list/thin.rs`): upstream `#637` introduced hardcoded `list::trim(32/128)` and `BACKS_MOST = 32` limits while Series X translates ~210 thin lists per frame, causing ~180 lists/frame to be destroyed and reallocated (triggering 555/sec synchronous `MakeResident + mapped()` GPU fence stalls). Removing the non-critical trim (relying on `VICTORY_LIST_TIGHT=85` and `critical_commit()` instead) and raising `BACKS_MOST` to `512` reduced `mapped()` stalls **9x** and cut `VICTORY_THIN` worker CPU time by **35%**.
* **`Belobug/VIctory-Belobug-AMD#477`** (`VICTORY_WC_NO_BACK=1`): keeps shader writes into write-combined title memory on the card, cutting readback stalls from `~28 ms` down to `~2-4 ms`.
* **`avatarmanz/VIctory-7900XTX#440`** (`VICTORY_JOIN_PARTS_DRAWS`, `VICTORY_FRAME_INTERVAL_DRAWS`, card-steps bounds) + **`jtapeg` `3884a0c`**: prevents intro video pacing issues and out-of-bounds card-step copies.

### 3. Visual Quality, Tree/Palm Flicker & AMD RDNA 3 Compiler Stability
* **`avatarmanz/VIctory-7900XTX#444`** (`VICTORY_OUTPUT`, `VICTORY_FSR_4K`, `VICTORY_FSR_VERSION`): unlocks PC FidelityFX FSR 4.1.2 at **`2560x1440` (`quality`)** or **`1920x1080` (`native` AA / `quality`)** instead of forcing 4K (`3840x2160`, 4x the render-target memory footprint).
* **`avatarmanz/VIctory-7900XTX#437` + `jtapeg/VIctory-jp` `d21dcfd`** (`VICTORY_TWIN_EXACT=1`): fixes disappearing trees and palms (`InstanceCulling:CS_Tree_BatchCull` null raw twins on non-16-byte-aligned buffers). Importantly, `d21dcfd` builds the raw view aligned to 16 bytes in a thread-local staged slot, shifts it via `move_raw`, and copies it via `CopyDescriptorsSimple` (preventing the Windows AMD D3D12 Device Lost crash that occurs with raw `#437` alone).
* **`DexNom/VIctory#56` (`b03da94`)**: fixes RDNA merged heap handles so AMD's DX12 shader compiler warms all ~3,600+ drawn pipelines with **0 compiler crashes** (`0xc0000005`).
* **Shader & lighting correctness:** `Belobug #345`, `#366`, `#433` (geometry shaders), `#581`, `#614`; `avatarmanz #272`, `#278`, `#279`, `#286`, `#296`, `#308`, `#314` (`VICTORY_AMBIENT_REFLECT`), `#329` (`VICTORY_NAN_GUARD=1`), `#336`, `#337`, `#390`, `#403`.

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
Series X peaks at `~38-42 GB` private commit on 32 GB physical RAM. Set a fast NVMe pagefile (e.g. `16 GB` fixed on `C:` + `32 GB` fixed on a second NVMe drive, or `32-48 GB` on `C:`). A generic Admin PowerShell helper with a built-in `-Revert` flag is included at [`presets/Set-Pagefile-32GB.ps1`](presets/Set-Pagefile-32GB.ps1).

### 4. Pre-Translate Shaders & Pre-Warm Pipelines (Once per Build / Driver)
Run in a **normal (non-Admin)** PowerShell window with the exact same shader switches you play with (`VICTORY_NAN_GUARD=1`, `VICTORY_PORT_CBV=1`, `VICTORY_BINDLESS_FEEDBACK=1`, `VICTORY_AMBIENT=0.8`, `VICTORY_AMBIENT_AIR=1.5`):

```powershell
.\presets\play-rx7900xtx-32gb.ps1 `
  -VictoryExe .\target\release\victory.exe `
  -GameExe "D:\Path\To\game_scarlett_master.exe" `
  -CacheDir ".\cache" `
  -DataDir ".\data" `
  -FidelityFxDir ".\fidelityfx" `
  -WarmOnly
```
*(Note: `victory.exe warm --used` compiles pipelines recorded by an earlier run with `VICTORY_PIPELINE_BOOK=1`. If this is your very first run, play for 1-2 minutes with `VICTORY_PIPELINE_BOOK=1`, exit cleanly, then run `-WarmOnly` and keep `VICTORY_PIPELINE_BOOK=0` afterwards.)*

### 5. Run the Game
* **Tested 1440p preset (`2560x1440` PC FSR 4.1.2 Quality, `1706x960 -> 2560x1440`, RT off, GPU Detile + Slot Evict + Bindless Feedback):**
  ```powershell
  .\presets\play-rx7900xtx-32gb.ps1 `
    -VictoryExe .\target\release\victory.exe `
    -GameExe "D:\Path\To\game_scarlett_master.exe" `
    -CacheDir ".\cache" `
    -DataDir ".\data" `
    -FidelityFxDir ".\fidelityfx" `
    -Mode 1440p-quality
  ```
* **Lower-overhead 1080p option (`1920x1080` Native FSR 4.1.2 AA or Quality):** pass `-Mode 1080p-native` or `-Mode 1080p-quality`.
* **Using a GUI launcher (`CGBJ-Dev-Launcher`):** copy either JSON preset from `presets/` and replace `<GTAVI_ROOT>` with your local root path.
* **Stability tips:** keep AMD Adrenalin GPU tuning at **stock** during testing, avoid 4K output (`3840x2160`) on 32 GB RAM / <=16 GB VRAM cards, and close heavy browsers before playing.

---

## Verified Baseline Telemetry

Measured on Windows 11, 8-core AM4 X3D CPU, 32 GB DDR4, RX 7900 XTX 24 GB (stock clocks, Series X, RT off, `2560x1440` PC FSR 4.1.2 Quality, full Memory Stack Groups A-D + GPU Detile, **17-minute run**, `exit_code = 0`):
* **Stability:** `0` crashes, `0` errors, `0` OOM buffer/prelude failures, `0` Device Lost, clean exit (`1,026 s`).
* **Frame rates:** **Peak `24.3 fps`**, **P90 `17.7 fps`**, steady `10.5-18+ fps` across heavy open-world streaming.
* **GPU compute detiling:** `987,338` texture uploads (`412.8 GB`) across `7,154,454` GPU compute dispatches; rings held at `32/512 MB` steady state.
* **Bindless feedback + slot eviction:** `20,913` idle slots evicted (`7,399 MB` VRAM reclaimed), holding VRAM at `20.7 / 23.2 GB`.

---

## Outlook for the Future

What remains to push 32 GB DDR4 / RX 7000 systems cleanly to a **locked 30 fps** in dense open-world scenes:

1. **Native `0x218` compute pipelines (`DexNom/VIctory #98, #100, #101` / `jtapeg/VIctory-jp`):** Restores the ~70-400 self-compiled compute draws/frame currently skipped on this branch and enables clean console-native upscaling on Series S as well (requires shader re-translation for `TRANSLATOR_VERSION 8`).
2. **Keeping host private commit under 32 GB (`~41.6 GB` -> `<28 GB`):** While Groups A-D now keep VRAM cleanly bounded (`20.7 / 23.2 GB`) and eliminate `0x8007000E` crashes, host private commit still reaches `~41.6 GB` during long 17-minute sessions on 32 GB DDR4, causing occasional NVMe pagefile stalls. Further tightening CPU-side shadow/mirror retention and non-thrashing pressure trims will eliminate paging completely.
3. **8-core CPU command-list scaling (`VICTORY_THIN`):** Dense Series X frames still translate `~66,000-90,000` command-list calls/frame (`~460-568 ms` aggregate worker CPU time per frame). Reducing per-call descriptor/state overhead in `list/thin.rs` and `descriptor/host.rs` is the primary remaining bottleneck to hit a locked 30 fps in dense city areas on 8-core CPUs.
4. **Ray-traced indirect lighting (`-RayTracing`):** Kept off until upstream resolves RT lighting flicker and lowers BVH/RT frame-time overhead (~30-40% cost today).

---

## Credits & Upstream Projects

All core runtime architecture and upstream fixes belong to the respective open-source contributors across:
* [`Belobug/VIctory-Belobug-AMD`](https://github.com/Belobug/VIctory-Belobug-AMD)
* [`avatarmanz/VIctory-7900XTX`](https://github.com/avatarmanz/VIctory-7900XTX)
* [`DexNom/VIctory`](https://github.com/DexNom/VIctory)
* [`jtapeg/VIctory-jp`](https://github.com/jtapeg/VIctory-jp)
* `MTrv0/VIctory-AMD-UM` & `skornuta` (Memory Stack Groups A-D)
