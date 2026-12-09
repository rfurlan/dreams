# Archived proof-of-concept renderer

Archived on 2026-12-09 at tag `poc-renderer-v1` ("Archived synthetic-output PoC
renderer before the asset/CSG port").

This tree is reference-only. It is not a member of the active workspace and is never
built by the new crates. It records the recovered pass order, WGSL concatenation and
buffer contracts of the synthetic-output PoC that preceded the asset/CSG port.

`archive/poc-renderer` remains independently buildable with:

```bash
cargo test --manifest-path archive/poc-renderer/Cargo.toml
```

The images under `renders/` are historical PoC output. They are not Dreams captures and
do not represent the new port's output. New renders go to `renders/port/`.
