# Study(decode-fanout): the single-folder decode empty row — xzippy one-worker `decode_chunk_stream` vs `7zz -mmt` container-chunking

**Disposition: NO-GO, RECEIPTED (measured, two quiet windows).** The
reset-chunk density decides it before any prototype: on the census corpus
(12 census members + 4 synthetic shapes, each cut to one folder) every
stream has exactly ONE dict-reset group — the fan-out unit the audit §C
names — and 726 of the 731 LZMA chunks are `0x80–0x9F` state-continuations,
whose decode needs the probability tables their predecessor trained: the
format itself makes a state-continuation chain strictly sequential. Width 1
⇒ a pipelined reset-group fan-out at 2/4 workers is wall-identical to one
worker by construction (1.00x ceiling), so the prototype is not built. The
measured walls agree: `7zz -mmt=2/4` does NOT scale the single-folder
(single-block) decode of these streams either (t4/t1 = 0.969–1.034 over both
windows); ours ties-or-beats `7zz -mmt=1` at matched width (32/32 rows
under 1.00, geomean 0.807 / 0.801). Where the ledger's threadscal 7zz-t4
gap lives is measured too: 7zz's container-chunk decode scaling is a
WRITE-SHAPE lever — it needs multi-block archives (writer split), and ours
already has the write-side knobs that produce fan-out-friendly streams
(`XZIPPY_PAR_CHUNK` fragment framing: per-fragment dict-reset heads).

**Question** (the umbrella ledger's unmeasured residual): at matched CPU
widths on the census bundle cells, both engines' decode scales — but a
SINGLE large folder decodes one-worker here while "7zz chunks a folder
across workers when the archive shape allows it" (threadscal rows: decode
t=4 ours 1.23–1.64x of 7zz; v21 census-v21-baseline: us 252.3 ms vs 7zz
154.0 ms; v23: us 202.3 ms vs 7zz 153.9 ms; `fanout/8files` bundle,
28 790 096 B in). Can xzippy's chunk-parallel scheduling
(`decode_chunk_stream`, `study/confidence-audit-xzippy.md` §C's zstdmt-style
property) farm out a single folder's chunks at 2/4 workers?

## 1. Corpus (matched, verified)

The same 16 streams §A of the confidence audit timed (`12 census members +
4 synthetic shapes`, cut by `scripts/ffi_streams.py` from `7zz a -txz -mx5
-mmt=1` archives). This slice re-compiled the same archives and re-cut the
streams: byte-identical to the audit corpus (sha256 agrees on all 16), so
both engines decode the SAME bytes.

- ours: `decode_7z` (`src/decode/mod.rs::decode_chunk_stream`, one worker)
  through the measurement bin `src/bin/fanout_wall.rs`, decode size asserted
  per rep, inner-process walls (no spawn in the leg).
- 7zz: `7zz t -mmt={1,2,4}` on the `.xz` containers, the 7zippy vendor pin
  (25.01 arm64), taskset-pinned per width: t1/t2/t4 to cores `0`,
  `0-1`, `0-3`. The 7zz leg includes container parse, decode, CRC32 and
  spawn; ours is the in-process decode — inherited from the census
  instrument family, which is why §A (buffer legs both engines) holds the
  one-worker tie-within-noise vs the 7-Zip asm leg (geomean 1.007) and this
  row reads the WIDTH pattern.
- Interleave: per round, per stream, `[7zz t1, t2, t4, ours (3 reps)]`;
  3 rounds; 2 windows; medians per window; fleet lock
  `/tmp/jz-fleet/bench.lock`; the quiet-box rule aborts a window whose
  rounds overlap any concurrent cargo/rustc/7zz/make (checked at the window
  start AND between member legs), so contended windows never survive into
  the receipt.
- Writer-split demo row (where 7zz's container-chunk decode scaling lives):
  the two biggest members + the biggest shape re-written as multi-block xz
  (`xz -6 --block-size=1M -T2`: 7–9 blocks), decoded by `7zz t` at each
  width. These are NOT the matched-corpus streams; they demo the archive
  shape 7zz's read-side decode pipeline actually parallelizes across.

## 2. Reset-class dependence (read off `decode_chunk_stream`, and the format)

`decode_chunk_stream` (`src/decode/mod.rs`) walks self-describing control
heads (the unpacked/packed sizes live in the stream, so the chunk map is
walkable with no decode); the classes and their decode dependences:

| control | class | depends on |
|---|---|---|
| `0xE0–0xFF` | reset all (dict+state+props) | input bytes only — a fresh stream start |
| `0x01` | uncompressed, dict reset | input bytes only |
| `0x02` | uncompressed, dict preserved | input bytes only |
| `0xA0–0xBF` | reset state (dict preserved) | the dict bytes its window reaches (ancestors in the same dict-reset group) — fresh probs |
| `0xC0–0xDF` | reset state + props | same as `0xA0` (+ the props byte in the stream) |
| `0x80–0x9F` | state-continuation | its predecessor's TRAINED PROBABILITY TABLES — strictly sequential |

So a NEXT chunk can start early only when its needed window bytes exist OR
it resets its own state (the audit §C sentence), and a `0x80` state-cont
chunk never resets state: the LZMA probability tables it decodes with were
trained by its predecessor's decode — the RFC's own `0x80` semantics — so a
state-continuation chain is strictly sequential IN THE FORMAT. The parallel
unit is the maximal run from each `0xE0–0xFF`/`0x01` dict-reset head; the
fan-out prototype's task shape ("workers take maximal reset-head chunk
groups; state-continuation chunks ride the sequential chain") has exactly
this width.

## 3. Measured chunk-walk density (the decisive rows)

`scripts/fanout_chunk_census.py` (each walk validated to end exactly at the
`0x00` end marker; per-stream class counts; unpacked sums equal the declared
size — the same walk `decode_7z` runs, asserted by the decode size check):

| stream | prop | unpacked MiB | chunks | dict-reset groups | cont chunks | cont tokens |
|---|---:|---:|---:|---:|---:|---:|
| armexe.elf | 17 | 1.1 | 9 | **1** | 8 | 1.0 |
| engine.wasm | 16 | 0.8 | 7 | **1** | 6 | 0.7 |
| markup.xml | 22 | 7.6 | 35 | **1** | 34 | 7.4 |
| minjs.min.js | 20 | 3.4 | 18 | **1** | 17 | 3.3 |
| ooffice | 21 | 5.9 | 50 | **1** | 49 | 5.8 |
| photo.jpg | 22 | 6.2 | 132 | **1** | 131 | 6.1 |
| reymont | 22 | 6.3 | 28 | **1** | 27 | 6.1 |
| sao | 22 | 6.9 | 90 | **1** | 89 | 6.8 |
| shape-lit | 22 | 8.0 | 159 | **1** | 158 | 8.0 |
| shape-long | 22 | 8.0 | 9 | **1** | 3 | 5.8 |
| shape-match | 22 | 8.0 | 51 | **1** | 50 | 7.9 |
| shape-rep | 22 | 8.0 | 29 | **1** | 28 | 7.7 |
| symbols.dwarf | 17 | 1.0 | 6 | **1** | 5 | 0.9 |
| winexe.exe | 20 | 3.9 | 23 | **1** | 22 | 3.7 |
| x-ray | 23 | 8.1 | 91 | **1** | 90 | 8.0 |
| xml | 21 | 5.1 | 10 | **1** | 9 | 4.4 |
| **sum** | | 87 | 747 | **16** | 726 | 84 |

`shape-long` is the one non-uniform stream (`0x01` dict-reset head, four
`0x02` passthroughs, a `0xDF` state+props head, then `0x80/0x9x`
continuations — still one dict-reset group); the only mid-stream
state+props head in the corpus is its `0xDF`. Across all 16 streams:
**15 × `0xE0–0xFF` heads + 1 × `0x01` head = one dict-reset group each;
zero mid-stream dict resets**. The fan-out WIDTH on this corpus is 1.

## 4. Walls (the empty row, measured)

Both windows, medians of 9 values per 7zz leg (3 interleaved rounds) and 9
per-stream reps for ours (3 rounds × 3 in-process reps); window start checks
the box and every member round re-checks it — no contended window survived.
`7zz t -mmt` includes container parse + CRC32 + spawn; ours is the
in-process decode (§1 notes which axis that shifts; §A holds the lean-leg
one-worker tie).

Window 1:

| stream | 7zz t1 | 7zz t2 | 7zz t4 | ours 1w | ours/t1 | ours/t4 |
|---|---:|---:|---:|---:|---:|---:|
| armexe.elf | 23 | 23 | 23 | 17 | 0.764 | 0.755 |
| engine.wasm | 18 | 18 | 18 | 13 | 0.699 | 0.685 |
| markup.xml | 70 | 71 | 70 | 61 | 0.875 | 0.866 |
| minjs.min.js | 39 | 39 | 40 | 32 | 0.829 | 0.807 |
| ooffice | 101 | 100 | 101 | 94 | 0.936 | 0.934 |
| photo.jpg | 198 | 199 | 200 | 194 | 0.978 | 0.972 |
| reymont | 57 | 58 | 58 | 50 | 0.886 | 0.857 |
| sao | 159 | 159 | 158 | 155 | 0.975 | 0.977 |
| shape-lit | 255 | 256 | 255 | 253 | 0.994 | 0.993 |
| shape-long | 14 | 14 | 14 | 4 | 0.317 | 0.314 |
| shape-match | 87 | 87 | 87 | 76 | 0.872 | 0.872 |
| shape-rep | 97 | 97 | 97 | 90 | 0.930 | 0.927 |
| symbols.dwarf | 18 | 17 | 18 | 12 | 0.671 | 0.670 |
| winexe.exe | 51 | 51 | 52 | 45 | 0.876 | 0.862 |
| x-ray | 197 | 198 | 198 | 196 | 0.994 | 0.990 |
| xml | 26 | 26 | 26 | 18 | 0.703 | 0.695 |
| geomean | | | | | **0.807** | 0.799 |

Window 2 (settles window 1; every stream re-runs):

| stream | 7zz t1 | 7zz t2 | 7zz t4 | ours 1w | ours/t1 | ours/t4 |
|---|---:|---:|---:|---:|---:|---:|
| armexe.elf | 23 | 23 | 23 | 17 | 0.757 | 0.757 |
| engine.wasm | 18 | 18 | 18 | 13 | 0.705 | 0.697 |
| markup.xml | 70 | 71 | 71 | 60 | 0.850 | 0.842 |
| minjs.min.js | 38 | 40 | 39 | 32 | 0.841 | 0.820 |
| ooffice | 101 | 101 | 100 | 95 | 0.943 | 0.951 |
| photo.jpg | 199 | 199 | 199 | 194 | 0.977 | 0.976 |
| reymont | 58 | 59 | 60 | 49 | 0.851 | 0.828 |
| sao | 159 | 159 | 159 | 155 | 0.978 | 0.976 |
| shape-lit | 255 | 255 | 255 | 253 | 0.993 | 0.992 |
| shape-long | 15 | 15 | 14 | 4 | 0.304 | 0.314 |
| shape-match | 87 | 87 | 87 | 75 | 0.867 | 0.869 |
| shape-rep | 97 | 97 | 97 | 90 | 0.931 | 0.930 |
| symbols.dwarf | 18 | 18 | 17 | 12 | 0.659 | 0.675 |
| winexe.exe | 51 | 51 | 51 | 45 | 0.878 | 0.881 |
| x-ray | 198 | 197 | 197 | 196 | 0.990 | 0.995 |
| xml | 26 | 26 | 26 | 18 | 0.704 | 0.705 |
| geomean | | | | | **0.801** | 0.801 |

Verdicts (both windows agree):

- **ours-under `7zz -mmt=1` on 32/32 stream-window rows** (geomean 0.807 /
  0.801): the census recipe's single-folder single-worker decode is
  ours-under the vendor binary (the rows sit inside the audit §A family;
  the 7zz leg's container+CRC+spawn share is included on the other side).
- **`7zz -mmt` does not scale the single-folder decode**: t4/t1 = 0.998–
  1.034 per stream (window 1, the +3.4% max is the scheduler floor on
  15–58 ms rows), every other row within ±2%; t2 identical. A single
  `.xz` block gives 7zz nothing to farm — its own read side confirms the
  width-1 reading the density says.

### Writer-split shape demo (where 7zz's container-chunk decode mt lives)

The two biggest census members + the biggest shape re-written as multi-block
xz (`xz -6 --block-size=1M -T2`: 7–9 blocks), decoded by `7zz t` per width;
the cells are NOT the matched-corpus streams:

| stream | win | t1 | t2 | t4 | t4/t1 |
|---|---|---:|---:|---:|---:|
| photo.jpg | 1 / 2 | 70 / 70 | 64 / 64 | 55 / 56 | 0.79 / 0.80 |
| x-ray | 1 / 2 | 192 / 193 | 101 / 102 | 70 / 68 | **0.36** |
| shape-lit | 1 / 2 | 256 / 255 | 134 / 132 | 89 / 88 | **0.35** |

Mechanism (read off the two cells side by side): 7zz's xz decode scales
across BLOCKS the writer produced (its per-block decoder pipeline); a
single-block `.xz` — the census recipe shape, one folder — has nothing to
farm: `-mmt=2/4` measures at the t1 wall. The threadscal rows' 7zz-t4 edge
on the bundle rides the bundle's per-file block/folder shape (and the
family's own encode/extract fan-outs), not per-folder chunk parallelism —
so the "7zz chunks a folder across workers" residual is an encode-side
stream shaping lever, not a decode scheduling lever on shipped streams.

## 5. Ceiling analysis

The prototype's scheduling width = dict-reset groups per stream = 1 on
every census stream (density, §3): a fan-out at 2/4 workers produces the
same wall as 1 worker — the scheduling ceiling is 1.00x, before any engine
work. The range-coder-vs-per-chunk share therefore decides nothing here (a
width-1 DAG has no parallelizable fraction regardless of where its
carousel time sits); the share becomes MEASURABLE only on fan-out-friendly
streams, and the write-side lever that produces those already exists in
the family (`XZIPPY_PAR_THREADS`/`XZIPPY_PAR_CHUNK` fragment framing:
per-fragment `0xE0`/`0x01` dict-reset heads, splice = walk-overable
boundaries; `NOTES.md`). A future slice that wants the decode fan-out
starts at the write shape; on the census members' shipped stream shape
there is nothing to farm.

## 6. Landings and residue

- No production-path change: no feature, no `src/decode/` edit, no gate
  weakened; the prototype is NOT built — the density says its ceiling is
  1.00x on the corpus the ledger named.
- Built and shipped as measurement-only: `src/bin/fanout_wall.rs` (the
  ours leg, `dec_wall.rs` shape), `scripts/fanout_chunk_census.py` (the
  density instrument), `scripts/fanout_bench.py` (the interleaved-walls
  runner).
- Residue (named, not built):
  1. The decode fan-out on fan-out-FRIENDLY streams (≥ 2 dict-reset
     groups): needs the write-side knobs engaged, so the census flip
     decision rides a write-side slice first (also `NOTES.md`'s par-encode
     residue items).
  2. The rows closest to tie (shape-lit 0.993–0.994, x-ray 0.990–0.995 of
     `7zz -mmt=1`) sit inside the audit §A's own asm-tie band (geomean
     1.007) — inner-loop levers live in `study/ffi-anchor.md`'s
     disposition, untouched here.

## Reproduce

```
python3 scripts/fanout_chunk_census.py /tmp/xz-audit-streams
# the walls: cargo build --release --bin fanout_wall first
python3 scripts/fanout_bench.py /tmp/xz-audit-streams /tmp/xz-fanout-xz /tmp/xz-fanout-grid.csv
```
