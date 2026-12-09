# Local benchmark inputs

Benchmark media and extracted game data stay under `work/` and are never committed.
The repository only carries the extraction procedure and metadata.

## Available from the package (local only)

- `work/extracted/data/dev_levels/level00/entries/`: 5,513 local ZIP entries
  (330 MB) from `dev_levels_00.zip`. The archive has no central directory; four
  `bloblist*.dat` files and high-entropy `dat9` payloads are still opaque.
- `work/bench/start-dreaming-01.mp4`: an extracted packaged video, 6,143,939 B.
  It contains `ftyp`, `free`, and `mdat` boxes only; there is no `moov` atom.
  `gst-discoverer` reports it as invalid, so no frame can be decoded.
- No gameplay screenshot or captured frame exists in the package tree.

## Required capture

Place a legally obtained PNG/EXR capture at `work/bench/dreams_frame.png` or
`work/bench/dreams_frame.exr`, preferably:
- no HUD/UI,
- native 1280x720 or larger,
- a scene with visible brush/Fleck detail,
- known or recoverable camera framing.

If the scene level is available, also place its decoded container under
`work/bench/level/`. Keep both local.

Without a real rendered capture there is no ground truth for the HSMB
alpha-to-UV transform; a video/tutorial frame or a synthetic POC render is not a
substitute.
