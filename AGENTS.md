# AGENTS.md — Dreams renderer reverse engineering

## Mission

Reverse engineer the rendering system of **Dreams** (Media Molecule, PS4, engine
"BubbleBath") and reconstruct the reproducible parts as a proof of concept in **Rust +
WGPU**. The long-term target is an open, documented model of Dreams' voxel/CSG rendering,
not a playable game or an asset redistribution project.

## Non-negotiable rules

- **Never commit game data.** `source/`, `work/`, `tools/`, and all extracted assets are
  gitignored. Only code, scripts, documentation, and small original renders belong in git.
- **Do not dump proprietary shader/binary content into docs.** Cite names, offsets,
  hashes, and behavior; keep extracted bytes in `work/`.
- **Reproduce from a legally obtained package.** The repo must remain useful without
  shipping `Dreams (v2.64 Remaster).pkg`.
- **Maintain `RENDERER.md` as the living model.** When the pipeline map or PoC stages
  change, update the recovered stages, implementation mapping, and limitations.
- **Update `docs/findings.md` when a hypothesis is confirmed or falsified.** Keep
  confirmed facts separate from inference.

## Environment

- OS: Ubuntu 26.04, x86_64, NVIDIA RTX 2070 (Vulkan), .NET SDK 10, Rust 1.100, Python 3.14.
- Third-party tools install into `tools/` via `./scripts/setup-tools.sh` (no sudo):
  - LibOrbisPkg at `6434772` (PKG/PFS/PFSC; retargeted to `net10.0`)
  - `ps4_unfself` at `794ed54`
  - Temurin JDK 25 + Ghidra 12.2
  - 7-Zip 23.01, Python `lz4`, `xxhash`, `pyelftools`, `capstone`
- The `tools/bin/ghidra` wrapper is headless `analyzeHeadless`; `tools/bin/ghidra-gui`
  launches the GUI. Both export `JAVA_HOME=tools/jdk`.

## Verified package facts

- Input: `source/Dreams (v2.64 Remaster).pkg`, 21,117,075,456 bytes (19.67 GiB).
- PS4 PKG magic `\x7fCNT`; content ID `EP9000-CUSA04301_00-DREAMS0000000000`.
- 33 entries, 6 SC entries; outer PFS at `0x01200000`, size `0x4E98D0000`.
- `GetEkpfs()` succeeds without a passcode (fake/decrypted image key).
- 2,824 inner files, 20.67 GiB: 2,299 `.mp4` (13.4 GiB), 9 `.zip` (7.2 GiB),
  143 `.gnf`, 31 `.unimesh`, 3 SELF `.prx`.
- `eboot.bin` is SELF `4F 15 3D 1D`; `ps4_unself` produces
  `ELF 64-bit LSB x86-64, FreeBSD` (~40 MB). `sce_module/*.prx` unwrap the same way.

### Extraction gotcha (important)

LibOrbisPkg's `PfsGenEncKey` treats bit `0x2000000000000000` of `pfs_flags` as the
new-crypt/HMAC path. This package advertises `pfs_flags = 0xA0000000000003CC`, but its
outer PFS is keyed with the **legacy** EKPFS derivation. Passing the flags verbatim makes
`PfsReader` fail with `inode 0 is corrupt`. `extract/DreamsExtract.cs` masks that bit:

```csharp
var flags = pkg.Header.pfs_flags & ~0x2000000000000000UL;
var outer = new PfsReader(view, flags, ekpfs);
```

This is the supported extraction path in this repo. Do not "fix" it by supplying a
passcode; the image key is already recoverable.

## Renderer findings (initial)

See [`docs/findings.md`](docs/findings.md) for evidence and
[`docs/pipeline-map.md`](docs/pipeline-map.md) for the Ghidra-backed pipeline map. Summary:

- Main frame renderer: `FUN_00c19f60` (`src/game/renderer.cpp`), 655 call sites; the
  scene sequence runs twice (stereo/multi-slice), then final composite.
- Deferred, multi-slice G-buffer pipeline: `GfxID_Shading_GBufferA/B/C/D`,
  `...MultiSlice`, `GfxID_Reflect_GBufferC`.
- PoC coverage: hybrid SDF/brick + brick-ordered Fleck splats with a procedural brush atlas, complex gallery scene,
  GBuffer A-D, LPV, cone visibility, sun/spot/fill shadows, SSR, screen-space glass,
  portal view, UI/alpha, transition, photo preset, stereo proxy, DOF, motion blur,
  TAA, bloom and post; see `RENDERER.md`.
- Voxel/CSG core: `src/gfx/csg/bricker2.cpp`, `chunk.cpp`, `sweep.cpp`, `brdf.cpp`;
  `Bricker2*` compute shaders; `.pssl` names `ps.start_voxelspace`,
  `ps.brick_index_bounds`, `ps.boundary_voxelspace_and_vsfs_lod0`, `ps.mdir_voxelspace`.
- Raster/trace passes: `src/gfx/draw/hull.cpp` with `GfxID_Hull_*` (cube emit,
  intersection, scan/scatter, raster-Z, occluders); `src/gfx/collision/model_raycast.cpp`.
- Lighting: `src/gfx/draw/lpv.cpp` (22 `GfxID_LPV_*`), `cone_trace.cpp`
  (`GfxID_ConeTrace_SkyVisibility*`), sun/spot/ortho shadows, `SolidOcclusion_Voxels`,
  volumetric fog, TAA, bloom/grade/post.
- Shader packaging: `shaders/dd.shaders` magic `0x12345678`, 604 table entries,
  145 `OrbShdr` blobs (PS4 PSSL binaries); table layout is partially understood.
- Asset formats: GNF textures (`GNF `), `unimesh` magic `0xBAD50BAD`, brushstroke mesh
  bundle `HSMB`, plus LZ4-compressed bespoke data.

## Repository map

| Path | Purpose |
|---|---|
| `extract/` | C# PKG/PFS/PFSC extractor; masks the new-crypt flag |
| `scripts/setup-tools.sh` | pinned, no-sudo toolchain installer |
| `scripts/extract-relevant.sh` | selective extraction (no videos/dev levels) + unself |
| `scripts/ghidra/` | headless analysis helpers: disable heavy analyzers, string xrefs, ordered calls, decompile |
| `scripts/render.sh` | render to a UTC-timestamped file in `renders/port/` |
| `scripts/verify-port.sh` | format/CSG/render acceptance gate |
| `crates/dreams-formats/` | GNF, HSMB, unimesh, `dd.shaders`, level readers |
| `crates/dreams-csg/` | SDF edits, Bricker2 bricks, Hull cubes, Fleck sampling |
| `crates/dreams-render/` | headless WGPU frame graph |
| `crates/dreams-cli/` | inspect/dump/render CLI |
| `archive/` | archived synthetic PoC at tag `poc-renderer-v1`, reference-only |
| `RENDERER.md` | living model: Dreams pipeline and port mapping |
| `docs/findings.md` | evidence, formats, renderer hypotheses |
| `docs/pipeline-map.md` | Ghidra-backed frame pipeline and function anchors |
| `scripts/ghidra/README.md` | helper usage and bounded-analysis recipe |
| `renders/` | chronological render archive; naming and configs in `renders/README.md` |
| `work/` | extracted data, Ghidra projects, logs (ignored) |
| `tools/` | third-party installs (ignored) |

## Workflow

1. **Extract** with `./scripts/extract-relevant.sh`. Keep `work/` out of git.
2. **Unself** SELF/PRX before analysis; `ps4_unself` outputs `.elf` next to the input.
3. **Triage** with `strings`, `readelf`, `xxd`, `file`, `7zz`, Python `lz4`/`xxhash`.
4. **Static analysis** with Ghidra. Full auto-analysis spends unbounded time in
   `DecompilerSwitchAnalyzer`; use the bounded recipe:
   ```bash
   tools/bin/ghidra work/ghidra Dreams -import work/extracted/eboot.elf -overwrite \
     -analysisTimeoutPerFile 300 \
     -scriptPath "$PWD/scripts/ghidra" \
     -preScript DisableHeavyAnalyzers.java \
     -postScript MapRenderer.java "$PWD/work/ghidra/out"
   ```
   Then query the saved program read-only:
   ```bash
   tools/bin/ghidra work/ghidra Dreams -process eboot.elf -noanalysis -readOnly \
     -scriptPath "$PWD/scripts/ghidra" \
     -postScript CallOrder.java "$PWD/work/ghidra/out/call_order.csv" <addresses...>
   ```
   `GfxID_*` names have no direct xrefs; use `src/gfx/*` anchors and ordered calls.
5. **Document** confirmed behavior in `docs/findings.md` and `docs/pipeline-map.md`;
   keep speculation labelled.
6. **Port**: change one variable at a time in the active `crates/dreams-*` crates, render
   to PNG, compare. Use `--debug` to inspect the G-buffer, coverage, LPV, bloom and
   pre-post shading. Every experiment goes to `renders/port/YYYY-MM-DD_HHMM_<slug>.png`
   via `scripts/render.sh`; add its configuration to `renders/port/README.md`. Update
   `RENDERER.md` with any new confirmed stage or simplification.
7. **Verify** before claiming progress: `./scripts/verify-port.sh`, inspect the PNG; for
   extractor changes, run `info`/`list` against the real package.

## Port conventions

- `wgpu` 31, edition 2024, headless; no windowing dependency.
- Pipeline target: Hull cubes -> GBuffer A-D -> Fleck coverage -> LPV inject/propagate
  -> deferred shade -> TAA -> bloom -> post. Debug outputs must be reproducible.
- The shader must parse under `naga`; `cargo test -p dreams-render` enforces this.
- Asset tests are gated by `DREAMS_ASSET_ROOT`; authored fixtures run without it.
- Outputs are deterministic for a given resolution and adapter; do not add frame-time
  dependence unless a test pins it.
- Keep the port honest: files under `renders/port/` are our renderer, not Dreams
  captures; the reconstruction is feature-level, not binary/asset/pixel-format
  equivalent, and its limits are listed in `RENDERER.md`.

## Open questions

1. Exact `dd.shaders` table layout and mapping from `GfxID_*` to `OrbShdr` batches.
2. Brick encoding / atlas layout in `Bricker2`; how SDF voxels become `Hull` cubes.
3. G-buffer channel packing and the multi-slice schedule.
4. LPV grid resolution, propagation steps, and how cone-traced sky visibility is combined.
5. `unimesh` / `HSMB` decode and how brushstrokes feed the voxel/CSG path.
6. Whether the renderer is fully deferred or hybrid forward for glass/fog/UI.

## Do not

- Do not add a "download the game" script.
- Do not commit extracted `.gnf`, `.unimesh`, `.pssl`, `.elf`, `.prx`, `.mp4`, or `.zip`.
- Do not run the extractor over `source/` with `--include data/videos` unless the user asks;
  it writes ~13 GiB of video.
- Do not claim a Dreams-accurate render until the G-buffer/voxel stages are implemented and
  compared against captured frames.
