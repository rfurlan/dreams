# Ghidra helpers

Run from the repository root. The project lives in `work/ghidra/Dreams` and is ignored.

| Script | Purpose |
|---|---|
| `DisableHeavyAnalyzers.java` | pre-script: disable the three decompiler analyzers before auto-analysis |
| `MapRenderer.java` | export renderer strings, xrefs, functions, and interesting call edges to CSV |
| `CallOrder.java` | export call instructions in address order for selected functions |
| `DecompileAt.java` | decompile selected functions to C files; 256 MB payload cap and 600 s budget, with `*.error.txt` failures |
| `AssetXrefs.java` | emit xrefs for `/app0/`, `.gnf`, `.unimesh`, `HSMB`, `.shaders` paths |
| `RunManifest.java` | emit Ghidra/input/script/output SHA-256 manifest |
| `run-bounded.sh` | reproducible import/query/decompile/xrefs/manifest wrapper |
| `summarize.py` | summarize `MapRenderer` CSV output |

Bounded import + manifest:

```bash
scripts/ghidra/run-bounded.sh
```

Reuse the saved program without re-import:

```bash
scripts/ghidra/run-bounded.sh --skip-import
```

Read-only query:

```bash
tools/bin/ghidra work/ghidra Dreams -process eboot.elf -noanalysis -readOnly \
  -scriptPath "$PWD/scripts/ghidra" \
  -postScript CallOrder.java "$PWD/work/ghidra/out/call_order.csv" 0x00c19f60
```

Shader hash experiment:

```bash
python3 scripts/ghidra/hash-shaders.py
```

It parses `dd.shaders`, tests candidate PSSL names from `renderer_functions.csv` with
MurmurHash3 x64 128, and writes `work/ghidra/out/shader_hash_experiment.json`. The
current sweep has zero matches, so the name map is not assumed.
