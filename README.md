# Dreams renderer reverse engineering

Research project targeting the rendering system of **Dreams** (Media Molecule, PS4) and a
testable Rust + WGPU port of its recovered renderer, CSG/Bricker2, Hull and Fleck paths.

The game package is read-only input and is **not** part of this repository. Only original
code, tests, notes and tooling bootstrap files are published here.

## Status

| Area | State |
|---|---|
| PS4 PKG / PFS extraction | Working: `extract/DreamsExtract.cs` + LibOrbisPkg |
| SELF → ELF | Working: `ps4_unself` on `eboot.bin` / `.prx` |
| Ghidra pipeline map | Main renderer + ordered stage anchors in [`docs/pipeline-map.md`](docs/pipeline-map.md) |
| Evidence archive | [`docs/findings.md`](docs/findings.md) |
| Renderer port | Trilinear SDF-volume raymarch + GBuffer A-D + deferred shading + Hilbert Fleck layer + bloom/post; LPV/TAA and the UGC reader remain open |
| Living model | [`RENDERER.md`](RENDERER.md) |
| Archived synthetic PoC | Tag `poc-renderer-v1`, source under [`archive/`](archive/) |

The active work is a port, not an art-direction exercise. GNF/HSMB tables, CSG edits,
Bricker2/Hull cubes, the Hilbert Fleck sampler and the WGPU GBuffer/deferred/bloom/post
path are implemented, with the structural pass now using a trilinear SDF volume rather
than Hull cube proxies, the deferred pass adding a procedural sky/sun-shadow lighting
model, a ring/disc portal with emissive neon, screen-space glass/SSR, LPV GI, aggregate
motion/focus blur and TAA. The real UGC edit list, HSMB alpha-to-UV semantics and the
shader-name hash map remain open; authored scenes remain the verified fallback where the
container is unresolved.

## Quick start

```bash
# 1. Install the RE toolchain into ./tools (gitignored, no sudo)
./scripts/setup-tools.sh

# 2. Extract renderer-relevant files from your own package copy
./scripts/extract-relevant.sh "source/Dreams (v2.64 Remaster).pkg"

# 3. Inspect a real asset through the new format library
cargo run -p dreams-cli -- inspect \
  work/extracted/data/splats/brushstroke_alpha.gnf --json

# 4. Render an authored CSG fixture (real brush assets when DREAMS_ASSET_ROOT is set)
cargo run -p dreams-cli -- render --scene fixtures/scenes/csg_gallery.json \
  --width 512 --height 288 --frames 1 --out /tmp/dreams-port.png

# 5. Verify the port
./scripts/verify-port.sh
```

`source/` and `work/` are gitignored. No extracted game content is committed.

## Repository layout

```text
AGENTS.md                   project instructions and evidence rules
RENDERER.md                 living port model and status matrix
archive/                    archived synthetic PoC; tag poc-renderer-v1
extract/                    C# selective PKG/PFS extractor (LibOrbisPkg)
scripts/setup-tools.sh      pinned RE toolchain installer
scripts/extract-relevant.sh selective package extraction + unself
scripts/render.sh           timestamped port render into renders/port/
scripts/verify-port.sh      format/CSG/render verification gate
scripts/ghidra/             bounded analysis, xrefs, call order, decompile helpers
crates/dreams-formats/      GNF, HSMB, unimesh, shader package, level readers
crates/dreams-csg/          SDF edits, Bricker2 bricks, Hull cubes, Fleck samples
crates/dreams-render/       headless WGPU frame graph
crates/dreams-cli/          inspect/dump/render CLI
fixtures/                   authored scene and expected-metadata fixtures
renders/port/               chronological port outputs
docs/                       findings and Ghidra-backed pipeline map
tools/ work/ source/        local RE toolchain, extracted data, package (ignored)
```

## Legal

Dreams and its assets are property of Media Molecule / Sony Interactive Entertainment.
This project does not distribute game code or assets. Use it only with content you are
legally entitled to inspect, and keep `source/` and `work/` out of version control.
