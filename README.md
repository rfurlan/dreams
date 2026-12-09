# Dreams renderer reverse engineering

Research project targeting the rendering system of **Dreams** (Media Molecule, PS4) and a
proof-of-concept reconstruction in **Rust + WGPU**.

The game package is treated as read-only input and is **not** part of this repository.
Only original code, notes, and tooling bootstrap files are published here.

## Status

| Area | State |
|---|---|
| PS4 PKG / PFS extraction | Working: `extract/DreamsExtract.cs` + LibOrbisPkg |
| SELF → ELF | Working: `ps4_unself` on `eboot.bin` / `.prx` |
| Static renderer inventory | 380 `GfxID_*` resources, 549 PSSL shader names, 54 `src/gfx` paths |
| Ghidra pipeline map | Main renderer + ordered stage anchors in [`docs/pipeline-map.md`](docs/pipeline-map.md) |
| Renderer architecture | Evidence in [`docs/findings.md`](docs/findings.md) |
| WGPU proof of concept | Hybrid SDF/brick structure + visible textured Fleck splats + optional voxel cube layer, portal, glass, SSR, DOF, motion blur, shadows, UI, transition, TAA, bloom |
| Dreams feature match | Core + Fleck/FleckMix/overdraw/prelit/selection proxies; exact AlphaFromZ/overdraw order, SVO/Hilbert, artist atlas, Hull formats and full VR remain |
| Living renderer model | [`RENDERER.md`](RENDERER.md) documents stage mapping, verification, and fidelity gaps |

![WGPU Fleck Dreams PoC](renders/2026-12-09_1612_selection-ui.png)

## Quick start

```bash
# 1. Install the RE toolchain into ./tools (gitignored, no sudo)
./scripts/setup-tools.sh

# 2. Extract the renderer-relevant files from your own copy of the package
./scripts/extract-relevant.sh "source/Dreams (v2.64 Remaster).pkg"

# 3. Render a timestamped PoC into renders/
./scripts/render.sh --width 1280 --height 720 --frames 16

# 4. Inspect a pipeline stage, or tune lens/lighting
./scripts/render.sh --debug 5 --width 480 --height 270
./scripts/render.sh --focus 4.7 --dof 0.3 --motion-blur 0.03 --ui
./scripts/render.sh --transition 0.45 --ui
./scripts/render.sh --stereo
./scripts/render.sh --fleck-mix 1 --fleck-size 1.5 --fleck-proj 2.0

# 5. Run the checks
cargo test -p dreams-poc-renderer
dotnet build extract/DreamsExtract.csproj -c Release
```

`source/` and `work/` are gitignored. The package and all extracted game content stay local.

## Repository layout

```
AGENTS.md                 project instructions and findings for future agents
RENDERER.md               living model: Dreams pipeline -> WGPU PoC mapping
extract/                  C# selective PKG/PFS extractor (LibOrbisPkg)
scripts/setup-tools.sh    pinned LibOrbisPkg, ps4_unself, JDK 25, Ghidra, 7-Zip
scripts/extract-relevant.sh
scripts/ghidra/           headless analysis helpers (xrefs, call order, decompile)
crates/poc-renderer/      headless WGPU SDF raymarcher
renders/                  chronological render archive (see renders/README.md)
docs/findings.md          package, shader, and renderer notes
docs/pipeline-map.md      Ghidra-backed frame pipeline and anchors
renders/2026-12-09_0423_pipeline-debug-montage-v1.png
  G-buffer / LPV / bloom / final montage (see renders/README.md)
tools/                    third-party installs (gitignored)
work/                     extracted game data and analysis output (gitignored)
source/                   the .pkg (gitignored)
```

## Legal

Dreams and its assets are property of Media Molecule / Sony Interactive Entertainment.
This project does not distribute game code or assets. Use it only with content you are
legally entitled to inspect, and keep `source/` and `work/` out of version control.
