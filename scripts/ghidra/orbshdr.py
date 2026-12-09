#!/usr/bin/env python3
"""Inspect the OrbShdr metadata embedded in a dd.shaders record.

The observed record stores GCN code first, then an `OrbShdr` binary-info block, then
interface strings. This script bounds the block, extracts the 16-byte attribute entries
immediately before the string table, and decodes the packed type/semantic/export fields.
It is a read-only RE helper; it does not claim a complete GNM shader parser.
"""
from __future__ import annotations

import json
import struct
import sys
from pathlib import Path

RECORD_INDEX = 240
# The record's post-OrbShdr table is ten 16-byte entries immediately before the
# `vertex_idx` string. The inferred export index is the high byte of the third dword.
TABLE_ENTRIES = 10


def read_record(path: Path, index: int) -> bytes:
    data = path.read_bytes()
    magic, count = struct.unpack_from("<II", data, 0)
    if magic != 0x12345678 or index >= count:
        raise ValueError("not a dd.shaders package or record index out of range")
    offset, size, _hash = struct.unpack_from("<IIQ", data, 0x20 + index * 16)
    return data[offset:offset + size]


def main() -> int:
    path = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("work/extracted/shaders/dd.shaders")
    out = Path(sys.argv[2]) if len(sys.argv) > 2 else Path("work/ghidra/out/orbshdr_record240.json")
    blob = read_record(path, RECORD_INDEX)
    orb = blob.find(b"OrbShdr")
    strings = blob.find(b"vertex_idx")
    if orb < 0 or strings < 0:
        raise SystemExit("OrbShdr or interface string table not found")
    # The string table is preceded by ten 16-byte entries plus an 8-byte size pair.
    table_start = strings - TABLE_ENTRIES * 16 - 8
    names = [part.decode("ascii", "replace") for part in
             blob[strings:].split(b"\0") if part and len(part) < 80]
    entries = []
    for i in range(TABLE_ENTRIES):
        first, second, packed, _unused = struct.unpack_from("<4I", blob, table_start + i * 16)
        entries.append({
            "index": i,
            "name_offset": first,
            "semantic_offset": second,
            "type": packed & 0xFF,
            "semantic": (packed >> 8) & 0xFF,
            "semantic_index": (packed >> 16) & 0xFF,
            "export_index": (packed >> 24) & 0xFF,
        })
    # The interface list is system attributes first, then vertex exports. For this
    # record the only interface with the UVSlice name is entry 5 in the table; its
    # high-byte export index is 4 (GCN `exp param4`).
    uv_entry = entries[5] if len(entries) > 5 else None
    payload = {
        "record": RECORD_INDEX,
        "record_bytes": len(blob),
        "orbshdr_offset": orb,
        "code_end": orb,
        "table_offset": table_start,
        "string_table_offset": strings,
        "strings": names,
        "entries": entries,
        "inferred_uv_slice": {
            "interface": "VS.m_UVSlice",
            "table_entry": 5,
            "export_index": uv_entry["export_index"] if uv_entry else None,
            "export": f"param{uv_entry['export_index']}" if uv_entry else None,
            "confidence": "inferred from interface order; contradicted by code inspection (param4 is a position/packed export); not used for rendering",
        },
    }
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(payload, indent=2) + "\n")
    print(json.dumps(payload["inferred_uv_slice"], indent=2))
    print(f"wrote {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
