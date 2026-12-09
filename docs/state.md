# Dreams renderer project - interruption checkpoint

Recorded: 2026-12-09
Repository: `/home/rfurlan/Development/dreams`
Branch: `main`
Checkpoint source HEAD: `6c08625` (`Flag the param4 interface mapping contradiction`)
Remote: `https://github.com/rfurlan/dreams.git`
Archive tag: `poc-renderer-v1`

This file is the handoff state for a temporary interruption. It does not replace
`RENDERER.md` (living renderer model), `docs/findings.md` (confirmed evidence and open
questions), or `local://dreams-renderer-port-plan.md` (approved port plan).

## Current workspace

Active crates:

| Crate | State |
|---|---|
| `dreams-formats` | GNF, HSMB, unimesh header, `dd.shaders`, blocked level reader |
| `dreams-csg` | SDF edits, Bricker2, Hull, Hilbert-ordered Fleck sampling |
| `dreams-render` | Headless WGPU frame graph |
| `dreams-cli` | inspect, dump-texture, dump-shaders, render |

The archived synthetic PoC is under `archive/poc-renderer/`; it is not a workspace member.
`source/`, `work/`, extracted assets, and benchmark media remain ignored/local.

## Working renderer

Implemented paths:
- 192³ trilinear SDF-volume structural raymarch into GBuffer A-D.
- Deferred sky gradient/clouds, sun-shadow rays, sky ambient, rim and fog.
- Screen-space glass and mirror reflection pass.
- Real GNF/HSMB Fleck meshes, per-mesh indexed draw ranges, GNF atlas layers.
- Motion blur, focus blur, TAA history, LPV inject/propagate/lookup.
- Portal ring and disc geometry, emissive neon through GBuffer aux and bloom.
- Bloom, ACES/grade, deterministic PNG readback.

Current frame chain:
`LPV inject/propagate -> SDF GBuffer A-D -> deferred shading -> SSR/glass -> Fleck meshes
-> motion/focus blur -> TAA -> bloom -> post`.

Current POC comparison:
- `fixtures/scenes/poc_gallery.json`
- Output: `renders/port/2026-12-09_233000_poc-gallery-hsmb-uv.png`
- SHA-256: `448780a56cd121d98e25845efdf29a5ad1e71f275abbadca48eeb192ed1d6120`
- Command:

```bash
DREAMS_ASSET_ROOT="$PWD/work/extracted" cargo run -q -p dreams-cli -- render \
  --scene fixtures/scenes/poc_gallery.json \
  --width 1280 --height 720 --frames 16 \
  --exposure 0.76 --bloom 0.42 --fleck-mix 1.0 \
  --focus 4.5 --dof 0.25 --motion-blur 0.15 \
  --out renders/port/<timestamp>_poc-gallery.png
```

All older timestamped renders under `renders/port/` are retained as documentation.
`renders/port/README.md` is the image manifest.

## HSMB UV recovery state

The procedural brush fallback was removed. The active Fleck path uses real HSMB indexed
meshes and GNF atlas slices. Current UV approximation:
- normalize each HSMB mesh against its own local position bounds;
- map local X/Y into the alpha-slice bbox;
- sample the real GNF alpha with conservative coverage.

Confirmed shader evidence:
- `dd.shaders` record 240 at `0x13FCC8`, 3,152 bytes, hash `0x68E420E9D91D69E2`.
- Interface names include `VS.m_UVSlice`, `VS.m_PosBS`, `VS.m_CentreAndHeightBS`,
  `VS.m_Packed_Notinterp`, `VS.m_Colour`, `VS.m_CameraPosBS`.
- `scripts/ghidra/orbshdr.py` bounds the post-OrbShdr metadata: 10 packed entries at
  `0xAB8`, interface strings at `0xB60`.
- The parser's interface-order mapping says entry 5 (`VS.m_UVSlice`) -> `param4`.

Important contradiction:
- GCN disassembly of record 240 shows `param4` is built from a 12-byte
  `buffer_load_dwordx3` and exported as position/packed data
  `(position.x, position.y, position.z, colour_byte)`.
- Therefore the interface-order `VS.m_UVSlice -> param4` mapping is **not usable**.
  It is flagged in `docs/findings.md` 9.11.
- Do not apply that mapping to the renderer.

The exact export-semantic table, packed 8-byte HSMB attribute decode, and
`VS.m_UVSlice` formula remain unresolved. The current per-mesh approximation is the
accepted render state, not a validated Dreams port.

Useful shader investigation commands:

```bash
# Inspect the custom OrbShdr metadata table
python3 scripts/ghidra/orbshdr.py work/extracted/shaders/dd.shaders /tmp/orbshdr240.json

# The GCN disassembler used for record 240 was built in /tmp/freegnm:
# git clone --depth 1 https://github.com/antrusd/freegnm.git /tmp/freegnm
# cd /tmp/freegnm
# cp config.generic.mak config.mak
# make -j gcn-dis psb-dis
# gcn-dis /tmp/brush_vs.gcn
```

`/tmp/freegnm`, `/tmp/brush_vs.gcn`, and `/tmp/brush_vs.dis` are local scratch and may not
survive the interruption; the commands above recreate them. `psb-dis` rejects this
record's OrbShdr metadata variant (`invalid compiler type`); the custom parser is the
current working path.

## Benchmark state

Package-derived inputs:
- `work/extracted/data/dev_levels/level00/entries/`: 5,513 local ZIP entries; no central
  directory; `bloblist*.dat` and high-entropy `dat9` payloads remain opaque.
- `work/bench/start-dreaming-01.mp4`, `start-dreaming-02.mp4`: only `ftyp/free/mdat`,
  no `moov`; not decodable.
- `work/bench/start-dreaming-frame.png`: empty; extraction failed.
- `work/bench/dreams-reference-229383.jpg`: official 4K Dreams screenshot, SHA-256
  `7c60309d95435fd231bf79f41b12ea8a693d6b1d05136d225542e1cda12eee05`.
  This is a **style reference only**; it has UI overlay and no camera/level metadata, so
  it is not HSMB UV ground truth.

No real Dreams gameplay capture is available. `benchmarks/README.md` records the
extraction attempts and local-only policy. Do not commit any benchmark media or game data.

## Verification state

Latest code-level checks before this checkpoint:
- `cargo test --workspace` passes.
- `./scripts/verify-port.sh` passes with `DREAMS_ASSET_ROOT="$PWD/work/extracted"`.
- Asset tests: 143 GNF, 31 unimesh, 1 HSMB, 604/557/145 shader counts.
- Fleck golden passes at 512x288.
- GPU smoke test passes.
- `cargo fmt --all -- --check` passes.

The parser/docs commits after the last code commit do not change renderer behavior.
Re-run the full verification after any renderer edit:

```bash
DREAMS_ASSET_ROOT="$PWD/work/extracted" ./scripts/verify-port.sh
```

## Open blockers and next steps

1. **OrbShdr export semantics**
   - Recover the actual export-semantic table for record 240; do not rely on interface
     order.
   - Map `VS.m_UVSlice` to the correct GCN export and recover the packed HSMB attribute
     registers.
   - Candidate next implementation: a focused GCN evaluator or a parser for the OrbShdr
     metadata variant; no PS4 capture is required for this step.

2. **HSMB UV formula**
   - Implement the recovered `VS.m_UVSlice` formula.
   - Validate silhouette/alpha coverage against the actual HSMB/GNF pair.
   - Regenerate the golden and POC render only after the formula is applied.

3. **UGC/level**
   - Decode `bloblist*.dat` / `dat9` or obtain an expanded level container.
   - Keep authored CSG fixtures as the verified fallback until then.

4. **Remaining renderer gaps**
   - True portal camera/composite rather than a shaded disc.
   - Exact motion tiles, `BrushstrokeMeshAlphaFromZ`, prelit ordering and overdraw.
   - Exact Dreams LPV light records/grid, shadow layouts, stereo/multi-slice and VR.
   - Shader-name/hash mapping remains unresolved.

## Resume checklist

1. `git status` must be clean; `git log -5 --oneline` should show this checkpoint and
   `6c08625`.
2. Read `RENDERER.md`, `docs/findings.md` 9.9-9.11, and `benchmarks/README.md`.
3. Run `cargo test --workspace` and the full `scripts/verify-port.sh`.
4. Continue from open blocker 1; do not apply the contradicted `param4` mapping.
