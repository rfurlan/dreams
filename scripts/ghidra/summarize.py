#!/usr/bin/env python3
"""Summarize MapRenderer.java CSV output into a human-readable pipeline map."""
import csv
import json
import sys
from collections import Counter, defaultdict
from pathlib import Path

out = Path(sys.argv[1] if len(sys.argv) > 1 else "work/ghidra/out")
rows = list(csv.DictReader((out / "renderer_strings.csv").open()))
calls = list(csv.DictReader((out / "renderer_calls.csv").open())) if (out / "renderer_calls.csv").exists() else []

by_func = defaultdict(list)
for r in rows:
    if r["function"]:
        by_func[(r["function"], r["function_entry"])].append(r["string"])

pass_funcs = defaultdict(set)
source_funcs = defaultdict(set)
for r in rows:
    if not r["function"]:
        continue
    key = (r["function"], r["function_entry"])
    s = r["string"]
    if s.startswith("GfxID_"):
        pass_funcs[s].add(key)
    elif s.startswith("src/gfx/") or s.startswith("src/game/"):
        source_funcs[s].add(key)

top = sorted(by_func.items(), key=lambda kv: len(kv[1]), reverse=True)
print(f"strings={len(rows)} functions={len(by_func)} edges={len(calls)}")
print("\n== top functions by renderer-string hits ==")
for (name, entry), strings in top[:40]:
    gfx = [s for s in strings if s.startswith("GfxID_")]
    src = [s for s in strings if s.startswith("src/")]
    print(f"{entry}  {name:40s} hits={len(strings):3d} GfxID={len(gfx):3d} src={len(src):2d}")
    for s in (gfx[:4] + src[:2]):
        print(f"    {s}")

print("\n== source-path anchors ==")
for src in sorted(source_funcs):
    funcs = sorted(source_funcs[src], key=lambda k: k[1])
    print(f"{src}")
    for name, entry in funcs[:8]:
        print(f"    {entry} {name}")

print("\n== GfxID anchors ==")
for gid in sorted(pass_funcs):
    funcs = sorted(pass_funcs[gid], key=lambda k: k[1])
    print(f"{gid}: " + ", ".join(f"{e}({n})" for n, e in funcs[:5]))

# machine-readable summary
summary = {
    "counts": {"strings": len(rows), "functions": len(by_func), "edges": len(calls)},
    "top": [{"name": n, "entry": e, "hits": len(ss)} for (n, e), ss in top[:100]],
    "sources": {s: [{"name": n, "entry": e} for n, e in sorted(v, key=lambda k: k[1])] for s, v in source_funcs.items()},
    "gfxids": {g: [{"name": n, "entry": e} for n, e in sorted(v, key=lambda k: k[1])] for g, v in pass_funcs.items()},
}
(out / "summary.json").write_text(json.dumps(summary, indent=2))
print(f"\nwrote {out/'summary.json'}")
