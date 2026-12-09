# Dreams renderer port — living model

Living model of the recovered Dreams (BubbleBath) renderer and the Rust/WGPU port.
Ghidra evidence and function anchors remain in [`docs/pipeline-map.md`](docs/pipeline-map.md);
confirmed offsets and format notes are in [`docs/findings.md`](docs/findings.md).
The synthetic-output PoC is archived at tag `poc-renderer-v1` under [`archive/`](archive/).

## Recovered pipeline

```text
FrameConstants / GfxContext / FrameGraph
  -> Sky (background, particles, reflection, SH)
  -> Fog / VolumeOcclusion
  -> SolidOcclusion + ConeTrace SkyVisibility
  -> LPV (RGB flux injection, ping-pong propagation, smoothing)
  -> SunShadow / SpotShadow / OrthoShadow
  -> Hull (voxel cube emit/intersect/scan/scatter, RasterZ, HalfResDepth)
  -> Fleck surface samples (Hilbert-ordered) -> textured brush quads/splats
  -> Brushstroke / ModelBrushstroke (compute instance remap, prelit colour)
  -> Shading GBuffer A/B/C/D (+ multi-slice), ShadingQuery
  -> Reflect / SSR / HalfRes+QuatRes RasterZ
  -> Grade / FocusBlur
  -> Transition / Portal / Glass
  -> TAA
  -> UI / Alpha / Screen / Panorama
  -> Photo / Moblur / Selection / Post + bloom
  -> TV / VR / Debug / Sprite / Avatar
```

Confirmed anchors:

- Main renderer `FUN_00c19f60` (`src/game/renderer.cpp`); 655 call sites and two scene
  sequences consistent with stereo/multi-slice.
- `Bricker2` (`FUN_0126f740`): collect bricks, gather voxels, hash bricks, write tree,
  write open faces, compact voxels.
- `Hull` (`FUN_012f80d0`, `FUN_012f7590`): cube emit/intersect/scan/scatter, RasterZ,
  occluders.
- `LPV` (`FUN_013015c0`, 17 subfunctions): RGB ping-pong propagation.
- `Brushstroke` (`FUN_012ea5d0`): Mesh -> AlphaFromZ -> Mesh VS -> Overdraw -> CopyStats.
  Prelit path `FUN_0132c620` -> `BrushstrokePreLitMesh`.
- Shading (`FUN_0133f440`, `FUN_01341210`) writes GBuffer A/B/C/D.

## Port architecture

| Crate | Responsibility |
|---|---|
| `crates/dreams-formats` | GNF, HSMB, unimesh, `dd.shaders`, level container; typed errors and inspection JSON |
| `crates/dreams-csg` | SDF primitives/edit list, Bricker2 bricks, Hull cubes, Hilbert Fleck sampling |
| `crates/dreams-render` | Headless WGPU frame graph: trilinear SDF-volume GBuffer, deferred shade, Fleck splats, bloom, post |
| `crates/dreams-cli` | `inspect`, `dump-texture`, `dump-shaders`, `render` |

Assets are loaded through `DREAMS_ASSET_ROOT` for authored scene fixtures. No game
asset is committed. `scripts/verify-port.sh` is the release gate.

## Recovered pass mapping

| Pass | Port target | Evidence |
|---|---|---|
| Bricker2 blocks | CPU `Bricker2::build`, named recovered stages | `FUN_0126f740` |
| Hull cubes / RasterZ | `Hull::emit` CPU reference; default WGPU structure is a trilinear SDF-volume raymarch | `FUN_012f80d0`, `FUN_012f7590` |
| Fleck samples | Hilbert-ordered samples from brick surface cells | INTEL + brushstroke strings |
| Fleck splats | Instanced brush quads, real GNF alpha array | `FUN_012ea5d0` |
| AlphaFromZ / overdraw | `FleckMix` uniform + facing/alpha gate; full overdraw history still open | `FUN_012e7d10`, `FUN_012e80c0` |
| Prelit | parameterized color path; exact `BrushstrokePreLitMesh` ordering open | `FUN_012e8470`, `FUN_012e8820` |
| GBuffer A-D | SDF-volume raymarch MRT albedo/shadow, normal, world, emissive aux | `FUN_0133f440` |
| LPV | implemented partial | 32x16x32 RGB flux inject from SDF volume, 12 ping-pong propagations, trilinear deferred lookup; no recovered light records |
| Deferred shading | procedural sky/clouds, sun shadow rays, sky ambient, rim and distance fog from GBuffer A-D | `FUN_01341210` |
| TAA / bloom / post | bloom compute + ACES/gamma post; TAA not yet ported | pipeline map |

## Status matrix

| Area | State | Boundary |
|---|---|---|
| Workspace/archive | scaffolded | PoC is reference-only |
| GNF | implemented | 143 parse; brush atlas BC7 256x256x512, 9 mips, tile 13; slice 0 hash `0xbbda21b69de7af8c` |
| HSMB | implemented table/indices | header counts, table at `0x14`, 8-byte raw vertices, u16 local indices; vertex semantics unresolved |
| unimesh | header only | 31 parse; section/vertex semantics unresolved |
| `dd.shaders` | table only | 604 slots / 557 non-empty / 145 `OrbShdr`; 1472 name candidates, 0 hash matches |
| CSG/SDF | implemented CPU | authored scene schema; real UGC reader blocked |
| Bricker2/Hull | implemented CPU reference | recovered stage names, conservative bounds, 16x8x16 default |
| Fleck renderer | implemented WGPU | dense surface sampling, camera-facing billboards, depth test, cropped brush UVs, temporal accumulation; POC comparison uses procedural brush fallback until HSMB UV semantics are decoded |
| Glass/SSR | implemented partial | screen-space refraction glass and screen-space mirror ray march |
| Frame graph | implemented partial | 192³ trilinear SDF raymarch -> GBuffer A-D -> sky/sun-shadow deferred -> emissive portal/neon -> SSR/glass -> Fleck -> motion blur -> focus blur -> TAA -> bloom -> post; LPV inject/propagate precedes deferred shading |
| Golden tests | implemented | 512x288 Fleck golden MAE <= 2 |

## Verification

```bash
cargo fmt --all -- --check
cargo test --workspace
DREAMS_ASSET_ROOT="$PWD/work/extracted" \
  cargo test -p dreams-formats --test assets -- --ignored
./scripts/verify-port.sh
```

New renders are written to `renders/port/YYYY-MM-DD_HHMM_<slug>.png`.

## Known gaps and fidelity risks

- Exact CSG/UGC container, SVO/Hilbert surface sampler and Hull key/cube format are not
  decoded; authored CSG fixtures are the verified fallback.
- GNF tile-mode-13 BC7 decode is validated on slice 0/1; the full 512-slice set is uploaded
  only up to the adapter array-layer limit.
- HSMB vertex field semantics and prelit ordering remain unresolved; parsers expose raw
  vertices, local indices and validated table bounds.
- Shader name-to-`dd.shaders` hash mapping is unsolved; hash/offset records remain usable.
- Dreams is a hybrid renderer, not a pure raymarcher. The port targets Hull cubes plus
  Fleck brush quads; the default structural path is a trilinear SDF-volume raymarch, with
  Hull cubes retained as a CPU reference.
- Exact GBuffer channel packing, LPV light records and grid layout, TAA history, shadow layouts,
  stereo/multi-slice scheduling, and VR layers remain open.
- Glass and SSR are screen-space approximations; the portal interior is a shaded disc, not a
  second camera view. DOF, motion blur, UI, transition and the portal graph remain downstream.
