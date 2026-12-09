#!/usr/bin/env python3
"""Test candidate PSSL names against dd.shaders record hashes.

The hash implementation mirrors FUN_0010a4e0: MurmurHash3 x64 128 with a zero
seed. This script records matches; it does not assume a name is correct merely
because it parses as a shader name.
"""
from __future__ import annotations

import csv
import json
import struct
import sys
from pathlib import Path

MASK = (1 << 64) - 1
C1 = 0x87C37B91114253D5
C2 = 0x4CF5AD432745937F


def rotl(x: int, n: int) -> int:
    return ((x << n) | (x >> (64 - n))) & MASK


def fmix(k: int) -> int:
    k ^= k >> 33
    k = (k * 0xFF51AFD7ED558CCD) & MASK
    k ^= k >> 33
    k = (k * 0xC4CEB9FE1A85EC53) & MASK
    k ^= k >> 33
    return k


def murmur3_x64_128(data: bytes, seed: int = 0) -> tuple[int, int]:
    h1 = h2 = seed & MASK
    nblocks = len(data) // 16
    for i in range(nblocks):
        k1, k2 = struct.unpack_from("<QQ", data, i * 16)
        k1 = (k1 * C1) & MASK
        k1 = rotl(k1, 31)
        k1 = (k1 * C2) & MASK
        h1 ^= k1
        h1 = rotl(h1, 27)
        h1 = (h1 + h2) & MASK
        h1 = (h1 * 5 + 0x52DCE729) & MASK
        k2 = (k2 * C2) & MASK
        k2 = rotl(k2, 33)
        k2 = (k2 * C1) & MASK
        h2 ^= k2
        h2 = rotl(h2, 31)
        h2 = (h2 + h1) & MASK
        h2 = (h2 * 5 + 0x38495AB5) & MASK

    tail = data[nblocks * 16:]
    k1 = k2 = 0
    if len(tail) > 8:
        k2 = int.from_bytes(tail[8:], "little")
        k2 = (k2 * C2) & MASK
        k2 = rotl(k2, 33)
        k2 = (k2 * C1) & MASK
        h2 ^= k2
    if tail:
        k1 = int.from_bytes(tail[:8], "little")
        k1 = (k1 * C1) & MASK
        k1 = rotl(k1, 31)
        k1 = (k1 * C2) & MASK
        h1 ^= k1

    h1 ^= len(data)
    h2 ^= len(data)
    h1 = (h1 + h2) & MASK
    h2 = (h2 + h1) & MASK
    h1 = fmix(h1)
    h2 = fmix(h2)
    h1 = (h1 + h2) & MASK
    h2 = (h2 + h1) & MASK
    return h1, h2


def parse_records(path: Path) -> list[tuple[int, int, int]]:
    data = path.read_bytes()
    if len(data) < 0x20:
        raise ValueError("shader package too short")
    magic, count = struct.unpack_from("<II", data, 0)
    if magic != 0x12345678:
        raise ValueError(f"bad shader magic {magic:#x}")
    records = []
    for index in range(count):
        offset, size, value = struct.unpack_from("<IIQ", data, 0x20 + index * 16)
        records.append((index, value, offset, size))  # type: ignore[arg-type]
    return records  # type: ignore[return-value]


def candidate_names(path: Path) -> list[str]:
    names: set[str] = set()
    with path.open(newline="", encoding="utf-8", errors="replace") as handle:
        for row in csv.reader(handle):
            for field in row:
                text = field.strip()
                for token in text.split("|"):
                    token = token.strip()
                    if ".pssl" in token and " " not in token and len(token) < 160:
                        names.add(token)
                        if token.endswith(".sb"):
                            names.add(token[:-3])
    return sorted(names)


def main() -> int:
    root = Path(__file__).resolve().parents[2]
    shader_path = Path(sys.argv[1]) if len(sys.argv) > 1 else (
        root / "work/extracted/shaders/dd.shaders")
    names_path = Path(sys.argv[2]) if len(sys.argv) > 2 else (
        root / "work/ghidra/out/renderer_functions.csv")
    out_path = Path(sys.argv[3]) if len(sys.argv) > 3 else (
        root / "work/ghidra/out/shader_hash_experiment.json")

    records = parse_records(shader_path)
    names = candidate_names(names_path)
    by_hash: dict[int, list[int]] = {}
    for index, value, offset, size in records:
        if size:
            by_hash.setdefault(value, []).append(index)

    matches = []
    unmatched = []
    for name in names:
        low, high = murmur3_x64_128(name.encode("utf-8"), 0)
        hit = by_hash.get(low)
        if hit:
            matches.append({"name": name, "hash": f"0x{low:016x}", "records": hit})
        else:
            unmatched.append(name)

    result = {
        "shader_file": str(shader_path),
        "records_total": len(records),
        "records_nonempty": sum(1 for _, _, _, size in records if size),
        "candidates": len(names),
        "matched": len(matches),
        "unmatched": len(unmatched),
        "matches": matches[:100],
        "note": "MurmurHash3 x64 128, seed 0, low 64 bits compared to record hash",
    }
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({k: result[k] for k in
                      ("records_total", "records_nonempty", "candidates", "matched", "unmatched")},
                     indent=2))
    print(f"wrote {out_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
