# Ghidra helpers

Run from the repository root. The project lives in `work/ghidra/Dreams` and is ignored.

| Script | Purpose |
|---|---|
| `DisableHeavyAnalyzers.java` | pre-script: disable the three decompiler analyzers before auto-analysis |
| `MapRenderer.java` | export renderer strings, xrefs, functions, and interesting call edges to CSV |
| `CallOrder.java` | export call instructions in address order for selected functions |
| `DecompileAt.java` | decompile selected functions to C files |
| `summarize.py` | summarize `MapRenderer` CSV output |

Bounded import:

```bash
tools/bin/ghidra work/ghidra Dreams -import work/extracted/eboot.elf -overwrite \
  -analysisTimeoutPerFile 300 \
  -scriptPath "$PWD/scripts/ghidra" \
  -preScript DisableHeavyAnalyzers.java \
  -postScript MapRenderer.java "$PWD/work/ghidra/out"
```

Read-only query:

```bash
tools/bin/ghidra work/ghidra Dreams -process eboot.elf -noanalysis -readOnly \
  -scriptPath "$PWD/scripts/ghidra" \
  -postScript CallOrder.java "$PWD/work/ghidra/out/call_order.csv" 0x00c19f60
```
