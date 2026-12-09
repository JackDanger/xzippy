# Study(confidence-audit): xzippy LZMA2 chunked container — decode + encode, vs the vendor floor

**Question.** "No other implementation may be faster." Confidence audit of xzippy
(the LZMA2 chunked container: xzippy-owned decode chunk walk + the chunk
orchestration over lazippy's LZMA; encode via the two production backends) against
the strongest known implementations, on the standing-rule receipt family
(`study/*.md`).

**Disposition: RECORDED.** Decode direction: ours-under both portable-C
competitors, tie-within-noise with the 7-Zip arm64 asm (the one hand-written
floor), no production-path change landed. Encode direction: WE-ARE-SLOWER on
the wall at the matched envelope with the byte axis ours-under; the mechanism is
named at code level with the landed fixes' citations and the NO-GO receipts;
no new lever clears the byte-identity gates, so nothing lands.

## 1. Inventory + vendoring

Per the standing-rule receipt list:

- **7-Zip `Lzma2Dec.c` + `Asm/arm64/LzmaDecOpt.S`** — vendored (depth-1
  submodule `external/7zip`, was already in tree behind `--features
  ffi-anchor`: `study/ffi-anchor.md`). This audit adds the encode side:
  `LzmaEnc.c` + `Lzma2Enc.c` + `LzFind.c` single-thread (`Z7_ST`), the
  encoder the 7zz binary ships, exposed as `jz_7z_lzma2_encode`
  (`benches/ffi/lzma2_enc.c`).
- **xz 5.6.x (liblzma) lzma2 decoder chains** — vendored this audit as
  depth-1 submodule `external/xz` @ `tukaani v5.6.4` (5.6.4 is the latest
  5.6.x tag on the remote). The raw-LZMA2 coder subset compiles as its own
  translation units behind the same `ffi-anchor` feature
  (`build.rs`, flags matching the CMake path for the same codec subset:
  `HAVE_ENCODERS/HAVE_DECODERS`, `HAVE_{EN,DE}CODER_LZMA{,2}`,
  `HAVE_MF_BT4`, `SIZEOF_SIZE_T=8`, C99 stdbool; the LZMA2 chain is
  `lzma2_decoder.c` → `lzma_decoder.c` over `lz/lz_decoder.c`, its encoder
  the `lzma2_encoder.c` → `lzma_encoder.c`/`lzma_encoder_optimum_normal.c`
  → `lz/lz_encoder.c` (BT4)). Entries in `benches/ffi/xz_lzma.c`
  (`jz_xz_lzma2_decode`, `jz_xz_lzma2_encode`, one-shot buffers through
  `lzma_raw_buffer_decode/encode`).
- **zstd-style chunk-parallel patterns** — methodology citation only (§5);
  no code vendored, the standing rule scopes this to decode scheduling.

Everything competitor-side is bench/test-only: `--features ffi-anchor`
compiles the vendored C behind `cc`, one static lib per competitor family;
the production path stays pure Rust and untouched (no `src/` change in this
audit; the API surface unchanged).

Box: aarch64 Neoverse (4 CPU, shared), rustc 1.100.1, cc (gcc) 13 -O2, 7zz
25.01 arm64 (the 7zippy vendor pin) for stream generation.

**Matched envelope.**

- Decode: settings-free — every leg decodes the SAME stream, the `.l2`
  corpus `scripts/ffi_streams.py` cuts from `7zz a -txz -mx5 -mmt=1`
  archives (the census lane's encoder settings): 12 census members
  (silesia ooffice/reymont/sao/x-ray/xml + squishy armexe.elf/engine.wasm/
  markup.xml/minjs.min.js/photo.jpg/symbols.dwarf/winexe.exe) plus the four
  synthetic section shapes (lit/match/rep/long). 35 MiB of streams,
  `/tmp/xz-audit-streams`.
- Encode: same input, same effective dictionary (the props byte's own size;
  the census cell's 1 MiB, `encode::dict_size_to_props_byte(1 MiB)` = 16 →
  1 MiB exactly), each competitor at its own level-5 ladder value
  (7-Zip `LzmaEncProps` level 5 + `dictSize` 1 MiB; liblzma
  `lzma_lzma_preset(5)` + `dict_size` 1 MiB → normal/BT4/nice 32/depth 0),
  ours at its two production backends' own defaults
  (`EncodeBackend::Wrapper` = the lzma-rust2 preset-6 `Lzma2Writer`;
  `EncodeBackend::NativePriced` = the persistent orchestration driving
  lazippy's priced tier at the route's pinned depth 512). Inputs: the 12
  census members (`/tmp/xz-audit-inputs`, symlinks over the squads'
  `/tmp/7zippy-corpora` tree).

**Gates before any timing** (`benches/ffi/mod.rs`, `tests/ffi_oracle.rs`):

- every decode leg byte-identical on all 16 streams:
  `ours == 7-Zip c == 7-Zip asm == xz 5.6.x` — the xz leg joins the
  pre-existing oracle.
- every encode leg's `[props][stream]` re-decodes to the input through
  xzippy's own production decoder (`assert_round_trip`) before timing.

## 2. §A decode grid (`benches/ffi_anchor.rs`, legs interleaved, median)

Window 1 (`/tmp/xz-audit-grid1.log`, `--reps 11`, 16 streams, the full
section): ours/c geomean **0.772**, ours/xz **0.766**, ours/asm **1.007**.
The box is shared, and the window carried spot contention that inflates
absolute ms unevenly per leg; the ratio stays in-family everywhere except a
handful of rows that re-read out-of-family (e.g. `shape-match` 1.269 vs the
landed 0.989). Window 2 (`/tmp/xz-audit-grid2.log`, `--reps 21`, the seven
rows re-run in a quiet window, same interleaved legs) settles them:

| stream | MiB | c ms | xz ms | asm ms | ours ms | ours/c | ours/xz | ours/asm |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| armexe.elf | 1.1 | 20.19 | 21.05 | 16.76 | 16.94 | 0.839 | 0.805 | 1.011 |
| minjs.min.js | 3.4 | 38.40 | 39.18 | 31.21 | 30.96 | 0.806 | 0.790 | 0.992 |
| ooffice | 5.9 | 112.40 | 118.16 | 90.78 | 92.52 | 0.823 | 0.783 | 1.019 |
| photo.jpg | 6.2 | 306.92 | 313.52 | 187.22 | 192.57 | 0.627 | 0.614 | 1.029 |
| reymont | 6.3 | 58.57 | 58.21 | 48.71 | 47.25 | 0.807 | 0.812 | 0.970 |
| shape-lit | 8.0 | 360.85 | 365.95 | 243.17 | 250.36 | 0.694 | 0.684 | 1.030 |
| shape-match | 8.0 | 92.17 | 94.15 | 75.26 | 72.31 | 0.785 | 0.768 | 0.961 |

The settled rows read back into the landed receipt family (`study/
ffi-anchor.md` Tables A1 → the 6cc6ec4 end state: shape-match 0.96 vs that
study's 0.96, ooffice 1.012–1.019, photo 1.028–1.029). The verdicts below
use window 2 wherever it covers a row, window 1 otherwise.

### Verdict rows

| competitor | geomean | per-row spread | verdict |
|---|---:|---|---|
| 7-Zip portable C (`Lzma2Dec.c`, -O2) | **0.772** | 0.545 (`shape-long`) – 0.953 (`shape-rep`), every row under | **OURS-UNDER**, −23% |
| xz 5.6.x liblzma (`lzma_decoder.c` chains) | **0.766** | 0.602 (photo) – 0.881 (reymont), every row under | **OURS-UNDER**, −24% |
| 7-Zip arm64 asm (`LzmaDecOpt.S`) | **1.007** | 0.715 (`shape-long`) – 1.030 (`shape-lit`) | **TIE-WITHIN-NOISE** (settled quiet-window geomean 1.001); 8 rows ours-under to ±1%, 8 rows at +1–3% |

The ours/asm rows above 1.00, with margins at code level:

| row | ours/asm | mechanism (named at code level) | disposition |
|---|---:|---|---|
| shape-lit +3.0% | 1.030 | the normal-literal walk's per-level loop in `src/decode/rc.rs` (`LazippyWalks`/grandchild-index select): `LzmaDecOpt.S` packs the literal-tree walk hand-scheduled (branch-free normalize `adc` chain); ours pays the predicted-normalize branch (`study/ffi-anchor.md` §3 `branch-free normalize` NO-GO, +17% one uniform direction) | already at the family's own residual (`ffi-anchor.md` census photo/sao/x-ray +3–4%); no NEW lever |
| photo.jpg +2.9%, ooffice +1.9%, armexe +1.1%, symbols +1.3% | 1.002–1.029 | literal-dense + matched-literal phase split (`rc.rs` matched-literal agree/tail), rep decisions (`is_rep*` chain) — the same residual the ffi-anchor census rows carry (photo 1.032, sao 1.039 x-ray 1.044 there) | same family, tie band on this box |
| sao +2.5%, shape-rep +0.6%, minjs/x-ray/markup/engine under | | rep-heavy rows: ours ≥ asm on x-ray 0.960 (UNDER), +2.5% sao | mixed; geomean holds |

So: no decode competitor is faster; the one hand-written floor (7-Zip's asm)
sits at a tie-within-noise whose residual rows are the receipts' own named
+3%-band members. **§A verdict: ours-under (C, xz), tie-within-noise (asm).**

## 3. §B encode grid (`benches/encode_grid.rs`, legs interleaved, median of 5)

Known-good prior shape repeated (window 1, one window, 12 members): the
round-trip gate ran every leg; byte sizes and walls per row —
`/tmp/xz-audit-grid1.log`. Geomeans (computed over the 12 rows):

| axis | wrap/7z | wrap/xz | nat/7z | nat/xz |
|---|---:|---:|---:|---:|
| wall (ms) | **1.289** | **1.083** | **1.402** | **1.179** |
| bytes | 0.9910 | 0.9906 | 0.9875 | 0.9871 |

Per-row wall ratios (`[/tmp/xz-audit-grid1.log]`):

| input | in MiB | wrap/7z | wrap/xz | nat/7z | nat/xz | native bytes vs 7z |
|---|---:|---:|---:|---:|---:|---:|
| armexe.elf | 1.1 | 1.336 | 1.080 | 1.492 | 1.207 | −0.1% |
| engine.wasm | 0.8 | 1.244 | 1.005 | 1.427 | 1.153 | −0.0% |
| markup.xml | 7.6 | 1.285 | 1.069 | 1.414 | 1.177 | −3.4% |
| minjs.min.js | 3.4 | 1.312 | 1.088 | 1.348 | 1.118 | −0.7% |
| ooffice | 5.9 | 1.219 | 1.005 | 1.345 | 1.109 | +0.0% |
| photo.jpg | 6.2 | 1.116 | 0.939 | 1.362 | 1.146 | −0.0% |
| reymont | 6.3 | 1.494 | 1.150 | 1.384 | 1.065 | −1.3% |
| sao | 6.9 | 1.033 | 0.944 | 1.153 | 1.054 | +0.1% |
| symbols.dwarf | 1.0 | 1.328 | 1.092 | 1.380 | 1.135 | −0.5% |
| winexe.exe | 3.9 | 1.211 | 1.229 | 1.488 | 1.511 | −0.4% |
| x-ray | 8.1 | 1.189 | 0.964 | 1.372 | 1.113 | +0.2% |
| xml | 5.1 | 1.867 | 1.559 | 1.728 | 1.443 | −8.5% |
| **geomean (12)** | | **1.289** | **1.083** | **1.402** | **1.179** | **−1.25%** |

### Verdict rows

| competitor | axis | verdict |
|---|---|---|
| 7-Zip C encoder | wall | **WE-ARE-SLOWER**: wrapper 1.289×, native 1.402× (margin +29% / +40%) |
| 7-Zip C encoder | bytes | ours-under (0.991 / 0.987: our streams are smaller at the same dict) |
| xz 5.6.x liblzma | wall | **WE-ARE-SLOWER**: wrapper 1.083× (+8%; five rows tie/under — photo 0.939, sao 0.944, x-ray 0.964, engine/ooffice 1.005), native 1.179× (+18%) |
| xz 5.6.x liblzma | bytes | ours-under (0.9906 / 0.9871, xml −8.5% native) |

The "at-or-under on both axes" verdict stands **NOT met on the wall axis**
(this is the standing status, `STATUS.md`: no native row at-or-under 7zz
both axes in a TOTAL row).

### Mechanism at code level (the wall gap, ours vs both C encoders)

1. **The priced parse's per-position price recompute**
   (`/home/termag/termag/projects/lazippy/src/enc/priced.rs`, driven by
   xzippy `src/encode/lzma2.rs::encode_lzma2_stream_persistent_with`,
   `NativeParse::Priced { depth: 512 }`): every priced decision re-prices
   the bounded symbol-window from the live probability rows. 7-Zip's
   `LzmaEnc.c` `Optimum price path` (GetOptimum: `LzmaEnc` maintains
   incremental price tables — literal/length/pos prices updated on
   context events, not recomputed per position; `LzmaEnc_FastPos` +
   `LzGetPrice`/`LzGetRepPrice` cached arrays) and liblzma's
   `lzma_encoder_optimum_normal.c` (per-window `rerun` with cached
   `price()`沿用 arrays) both amortize. lazippy#23's fused parser (the
   landed fix, lazippy `study/… priced-fused-parser` receipt; census wall
   1.61→1.41) IS this lever's landed form; the audit grid re-measures
   1.402× of the C encoder at the level-5 envelope (7zz census rows read
   1.37–1.41 in `study/native-priced-rewrite-census.md` — same family).
2. **The wrapper's Rust port of the reference optimal parse**
   (`lzma-rust2` 0.16 `Lzma2Writer` at `src/encode/mod.rs::
   encode_7z_fallback`, preset 6 + dict): 1.289× of the C encoder. The C
   encoder's advantage at equal parse shape is micro-work per symbol (the
   branch-optimized `RangeCoderShiftLow`, price arrays, and 7-Zip's
   hand-tuned `LzFind` binary-tree walk in `LzFind.c`); the pure-Rust rule
   (the production path carries no asm) prices out the C-side asm-porting
   lever, and the same-family Rust ports (lzma-rust2) already carry the
   remaining Rust-shape wins.
3. **xml row (+56–87%, both our lanes)** — the known xml resonance
   (7zz-`xml` census cell). Both backends share the match finder's
   hash-chain walk with `xml`'s long shared prefixes; the C encoders'
   binary-tree finder (`LzFind.c` `GetMatches2`, liblzma
   `lz_encoder_mf.c` BT4) walks it cheaper per position than lazippy's
   hash chains (`lazippy/src/enc/mf.rs`), and the wrapper's own link
   adds nothing there.

### Levers + disposition

- **Landed (in-tree, byte-identity-gated) fixes on the encode wall** — the
  ones the slower rows carry into this audit:
  - lazippy #20 `HASH_BITS` fix (the greedy tier's 0.58× outlier rows),
  - lazippy #23 fused priced parser (`study/native-priced-rewrite-census.md`:
    priced 1.61× → 1.41× census wall at byte-identical streams),
  - `XZIPPY_PAR_THREADS` chunk-parallel framing + the fragment-granular
    queue (`NOTES.md`: +57–59% wall at 4 CPUs, +33% at 2, archives
    byte-identical; ratio untouched) — these are why the single-thread
    wall ratios above are not the wall's only axis; the threading lever
    is already the landed production shape the census cells ride.
- **NO-GO receipts on this box (this study): none new.** The levers this
  grid would next name, with the family's own prior receipts:
  - asm/cm-shaped inner loops (7-Zip's `LzmaEnc` price/emit assembly
    micro-shapes) — violates the pure-Rust production rule; **NO-GO**.
  - incremental price tables (the amortized-price redesign of the priced
    tier inside lazippy) — an architectural change to the sibling's
    engine, out of this audit's byte-identity scope (it would rewrite the
    parse path lazippy's own differential tests gate); **NO-GO here**,
    named for a future lazippy-side slice.
  - adaptive nice-window / depth re-sweeps — measured NO-GO by the landed
    receipts (`lazippy#23`'s adaptive-nice NO-GO; the `depth-sweep`
    census rows in `study/native-greedy-encode.md`).
- The honest flip-attempt from the landed fixes is already receipted:
  `study/native-priced-rewrite-census.md` re-censused after #23 and did
  not flip (no native row wins both axes); this audit's grid is the same
  verdict with the xz 5.6.x leg added.

## 4. §C zstd-style chunk-parallel patterns — methodology citation (decode scheduling only)

Per the standing rule this is a citation, not a vendored competitor:

- **RFC 8878** (Zstandard format specification, §3.1.x): a zstd frame's
  blocks are independent decode units; a raw/RLE/compressed block carries
  no cross-block dictionary continuation, and the frame header's
  Window_Descriptor bounds every back-reference — i.e. the format itself
  defines the scheduling fan-out: any block sequence can be farmed out
  once the preceding window's bytes exist.
- **facebook/zstd `lib/compress/zstdmt_compress.c`** (the ZSTDMT job
  model): parallel compression slices the input into jobs at
  `overlapLog`-derived boundaries, each job emits a block-or-frame slice
  with per-job window reset, spliced into one section stream — the shape
  xzippy's `perf/par-encode`/`perf/frag-queue` receipts mirror
  (`NOTES.md`: fragment queue, one queue over the whole call's fragment
  set, per-fragment `0xE0`/`0x01` dict-reset heads, splice =
  walk-overable boundary).
- **The decode-scheduling property in xzippy** (why this pattern is
  available): `src/decode/mod.rs::decode_chunk_stream` owns the control
  walk — `0x01`/`0x02` uncompressed passthrough with dict reset/preserve,
  `0x80–0x9F` state-continuing, `0xC0/0xA0` state resets, `0xE0–0xFF`
  reset-everything (`0x01` also resets the dict) — every chunk declares
  its own reset needs, so chunk decodes are worker-farmable with no
  ordering constraint beyond the window bytes their chunk reaches.
  zstd's own decompressor is single-worker-per-stream (its MT machinery
  is compression-side only); the citation is the scheduling methodology
  for a future decode fan-out, not a competitor row.

## 5. Gates (all green on the audit branch)

- `cargo test --release`: **86 passed / 0 failed / 1 ignored**;
  `--features native-lzma2-encode`: **91 passed / 0 failed / 1 ignored**.
- `cargo clippy --all-targets -- -D warnings` and
  `cargo clippy --all-targets --features ffi-anchor -- -D warnings`: clean;
  `cargo fmt` clean; the pre-commit hook runs both configs.
- Byte-identity: `tests/ffi_oracle.rs` — all 16 streams byte-identical
  `ours == 7-Zip c == 7-Zip asm == xz 5.6.x` (run at debug AND before the
  timed windows); the encode grid's `assert_round_trip` re-decodes every
  leg's bytes through the production decoder before any timing row.
- Production path untouched: no `src/` change; the API surface unchanged;
  the vendored competitor builds live behind `ffi-anchor` (bench-only).

## 6. Overall verdicts (the receipt the audit asked for)

| section | competitor | verdict (margin) |
|---|---|---|
| decode | 7-Zip portable C | **OURS-UNDER** (0.772× geomean, −23%) |
| decode | xz 5.6.x liblzma | **OURS-UNDER** (0.766× geomean, −24%; every row under) |
| decode | 7-Zip arm64 asm (what 7zz runs) | **TIE-WITHIN-NOISE** (1.007× geomean window 1 / 1.001× quiet window; residual rows +1–3%, the receipts' own band) |
| encode, wrapper | 7-Zip C encoder | **WE-ARE-SLOWER** (1.289× geomean wall at bytes ours-under 0.991) |
| encode, wrapper | xz 5.6.x liblzma | **WE-ARE-SLOWER** (1.083×; photo/sao/x-ray rows tie or under) |
| encode, native priced | 7-Zip C encoder | **WE-ARE-SLOWER** (1.402× at bytes ours-under 0.987) |
| encode, native | xz 5.6.x liblzma | **WE-ARE-SLOWER** (1.179× at bytes ours-under 0.987) |

Decode: no other implementation is faster. Encode: the C encoders are
faster on the wall at matched settings; the byte axis is ours-under, the
threading axis is already landed (fragment queue), and the wall levers
inside the owner's rules are the named-and-dispositioned set above (the
byte-identity gates hold either way; nothing production-path moved in
this audit).

## Reproduce

```
git submodule update --init --depth 1 external/7zip external/xz
python3 scripts/ffi_streams.py /tmp/xz-audit-streams \
    <12 census member files (silesia + squishy)>
LAZIPPIER_FFI_STREAMS=/tmp/xz-audit-streams \
  cargo test --features ffi-anchor --test ffi_oracle
# timed: bench runs under the fleet lock
while ! mkdir /tmp/jz-fleet/bench.lock 2>/dev/null; do sleep 60; done
LAZIPPIER_FFI_STREAMS=/tmp/xz-audit-streams cargo bench --features ffi-anchor --bench ffi_anchor -- --reps 11
LAZIPPIER_FFI_INPUTS=<12 member dir> cargo bench --features ffi-anchor --bench encode_grid -- --reps 5
rmdir /tmp/jz-fleet/bench.lock
```
