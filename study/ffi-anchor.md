# Study(decode): the 7-Zip FFI anchor for LZMA2 decode, and xzippy's own range decoder

**Question.** The census `lzma2` lane (7zippy `t`, `-m0=lzma2 -mf=off -mmt=1 -mx=5`)
runs 1.065× of 7zz (12 members, median of 5, fresh siblings, jumpzippy
`study/census-lanes.md`). Which section of LZMA2 decode holds the gap, and
against what floor?

**Instrument.** `external/7zip` (ip7z/7zip 26.06, shallow submodule) compiled by
`build.rs` behind `--features ffi-anchor`, two legs:

- `c`: 7-Zip's portable C, `C/LzmaDec.c` + `C/Lzma2Dec.c` at `-O2`
  (`benches/ffi/lzma2_c.c`, every external symbol renamed so both legs link);
- `asm`: the same with `Z7_LZMA_DEC_OPT` and `Asm/arm64/LzmaDecOpt.S`
  (`benches/ffi/lzma2_asm.c`, aarch64 only): the decoder the 7zz arm64 binary runs.

`benches/ffi_anchor.rs` times `c`, `asm`, optionally `fan` (the engine over
lazippy's public fan-out walks, `LAZIPPIER_FFI_FAN=1`) and `ours`
(`decode::decode_7z`) per raw LZMA2 stream, legs interleaved, median of N.
`tests/ffi_oracle.rs` asserts every leg byte-identical. Streams come from
`scripts/ffi_streams.py`: 7zz `a -txz -mx5 -mmt=1` (the census lane's encoder
settings), the LZMA2 block payload cut out of the .xz. Four synthetic section
shapes isolate symbol classes (lazippy `decode-attr` class counts on xz twins,
per 64 output bytes):

| shape | what it isolates | dominant classes |
|---|---|---|
| `shape-lit` | normal-literal walk | 508 normal-literal bits, 64 is_match |
| `shape-match` | match path | 66 direct, 44 slot, 31 len, 29 align bits |
| `shape-rep` | rep path + matched literals | 81 normal + 41 matched literal bits, 14 rep decisions |
| `shape-long` | copy throughput | 273-byte matches |

The census members are the 12 lane members (silesia ooffice/reymont/sao/x-ray/xml,
squishy armexe.elf/engine.wasm/markup.xml/minjs.min.js/photo.jpg/symbols.dwarf/winexe.exe).

Box: aarch64 Neoverse-V1, `taskset -c 2`, rustc 1.100.1, cc (gcc) -O2.

## Table A0: the anchor before any change (median of 9)

| stream | MiB | c ms | asm ms | ours ms | ours/c | ours/asm |
|---|---:|---:|---:|---:|---:|---:|
| armexe.elf | 1.1 | 20.16 | 16.75 | 19.21 | 0.953 | 1.147 |
| engine.wasm | 0.8 | 14.97 | 12.44 | 14.06 | 0.940 | 1.130 |
| markup.xml | 7.6 | 73.71 | 62.18 | 65.54 | 0.889 | 1.054 |
| minjs.min.js | 3.4 | 38.38 | 31.34 | 34.82 | 0.907 | 1.111 |
| ooffice | 5.9 | 112.14 | 90.66 | 103.77 | 0.925 | 1.145 |
| photo.jpg | 6.2 | 304.21 | 186.52 | 217.02 | 0.713 | 1.163 |
| reymont | 6.3 | 59.91 | 49.71 | 53.79 | 0.898 | 1.082 |
| sao | 6.9 | 210.53 | 146.78 | 171.91 | 0.817 | 1.171 |
| shape-lit | 8.0 | 360.79 | 243.19 | 286.59 | 0.794 | 1.178 |
| shape-long | 8.0 | 4.94 | 4.76 | 2.19 | 0.444 | 0.460 |
| shape-match | 8.0 | 92.39 | 75.55 | 82.32 | 0.891 | 1.090 |
| shape-rep | 8.0 | 89.83 | 87.06 | 100.77 | 1.122 | 1.158 |
| symbols.dwarf | 1.0 | 13.81 | 11.51 | 13.01 | 0.942 | 1.130 |
| winexe.exe | 3.9 | 53.15 | 43.39 | 49.38 | 0.929 | 1.138 |
| x-ray | 8.1 | 228.20 | 185.04 | 224.31 | 0.983 | 1.212 |
| xml | 5.1 | 22.12 | 17.93 | 18.50 | 0.837 | 1.032 |
| **geomean** | | | | | **0.860** | **1.067** |

Readings:

1. **xzippy already beats 7-Zip's portable C** (0.860× geomean); only `shape-rep` loses (1.12×).
2. **ours/asm = 1.067× is the census lane's 1.065×.** The whole lzma2-lane gap
   to 7zz is the hand-written `LzmaDecOpt.S`, so the asm leg is the per-section floor.
3. Furthest from the asm: x-ray 1.21× (matched literals, short reps, rep
   decisions), `shape-lit` 1.18× (normal-literal walk), sao/photo 1.16–1.17×,
   `shape-rep` 1.16×, `shape-match` 1.09×. Copies are already 0.46×.

## Step 1: xzippy's own range decoder (`src/decode/rc.rs`)

The literal walk's per-bit critical path, read from the disassembly:
lazippy's fan-out loads both children before the bit, but the next level's
child address is `cset → bfi → add → ldrh`, so the load chain (~8 cycles) is
longer than the range chain (`csel → lsr → mul → cmp`, ~6). The asm's is
`adc → add → ldrh [probs, sym, lsl #1] → csel` (~7). An unchecked-input A/B
(scratch, unsound, reverted) bought ~1%, so input bounds checks are not the gap.

`rc.rs` is a range decoder plus the walks the engine needs, behind a
crate-internal `Walks` trait the engine is now generic over (lazippy's walks
stay as `LazippyWalks<FAN>`, the reference and A/B arms):

- **precomputed grandchild index**: before each bit both grandchild bases
  (`2c`, `2c + 2`) are known, so the bit selects an index and the next
  level's loads are one select from the compare (literal, forward trees,
  reverse trees);
- **forward trees unroll** on a level counter (`while sym < N` did not: +15% on `shape-match`);
- **direct bits are four instructions of asm** (`lsr; subs; csel hs; adc`):
  every Rust spelling (mask, `select_unpredictable`) was jump-threaded into
  the normalize branch, 2.5× slower than lazippy's asm path on the walk grid.
  Unsigned compare and end-clamped cursor, as lazippy's shipped asm;
- **matched literal is branch-free**: lazippy's walk branches out of its
  agree phase at the first bit that disagrees with the match byte, a
  data-random point. Here the four grandchild indices (this bit × the next)
  are computed before each bit, so the walk is `csel index → ldrh → csel` per level.

Walk-level grid (`cargo test --release walk_grid -- --ignored --nocapture`,
random coder stream, ns per walk, native / lazippy fan-out): literal 0.98,
tree64 0.96, tree256 0.97, align 0.98, reverse5 0.97, direct8 **0.62**,
bit 0.97, tree8 1.02, matched literal 1.24 (random match bytes split at
level 1, which no real stream does; on streams the branch-free walk wins,
below).

Matched-literal A/B on streams (ms, median of 7): ooffice 102.1 → 98.3,
sao 162.2 → 158.8, shape-rep 94.0 → 93.0, x-ray 212.9 → 212.1.

### Table A1: after step 1 (median of 7)

| stream | asm ms | fan ms | ours ms | ours/c | ours/asm |
|---|---:|---:|---:|---:|---:|
| armexe.elf | 16.77 | 19.44 | 18.30 | 0.905 | 1.091 |
| engine.wasm | 12.42 | 14.18 | 13.20 | 0.880 | 1.063 |
| markup.xml | 60.94 | 65.23 | 60.66 | 0.823 | 0.996 |
| minjs.min.js | 31.19 | 34.99 | 32.62 | 0.850 | 1.046 |
| ooffice | 90.75 | 105.50 | 98.70 | 0.879 | 1.088 |
| photo.jpg | 186.55 | 222.99 | 204.15 | 0.672 | 1.094 |
| reymont | 49.83 | 53.85 | 50.18 | 0.837 | 1.007 |
| sao | 146.98 | 175.88 | 161.24 | 0.768 | 1.097 |
| shape-lit | 243.15 | 294.10 | 270.85 | 0.751 | 1.114 |
| shape-long | 4.76 | 2.21 | 2.03 | 0.409 | 0.426 |
| shape-match | 75.36 | 82.36 | 74.55 | 0.806 | 0.989 |
| shape-rep | 87.01 | 102.36 | 92.90 | 1.033 | 1.068 |
| symbols.dwarf | 11.50 | 13.23 | 12.41 | 0.900 | 1.079 |
| winexe.exe | 43.25 | 50.04 | 46.79 | 0.880 | 1.082 |
| x-ray | 184.15 | 228.02 | 212.83 | 0.934 | 1.156 |
| xml | 17.88 | 18.56 | 17.13 | 0.771 | 0.958 |
| **geomean** | | | | **0.805** | **1.002** |

Every stream got faster than the lazippy-walk arm (`fan`). The match path
is now at or under the asm: `shape-match` 0.989×, markup 0.996×, xml 0.958×.
Still above the asm: x-ray 1.156× (matched literals, short reps, rep
decisions), `shape-lit` 1.114× (normal-literal walk), sao and photo 1.09–1.10×,
and the exe-like members 1.06–1.09×.

Identity: `tests/ffi_oracle.rs` over all 30 squishy + silesia members plus
the four shapes (34 streams), native == fan == C == asm; the walk
differential (`engine::walk_tests`, 20 000 cases × 8 walks, native and
fan-out vs the single-bit chain, including runs into the zero padding); the
corruption/truncation differential (`tests::fanout_walk`, 3 000 cases,
native == fan-out == chain on every Ok and every error string).

## Step 2: per-symbol state and match copies

- **Hot state in locals** (`engine.rs::Hot`): `state`, `pos` and the end flag live
  in chunk-local registers; the previous byte rides in a register for normal literals
  (`state < 7` means the previous symbol was a literal, so the next literal's
  context does not wait on a store-to-load forward of the byte just written).
  Measured shapes of it:
  - reloading `prev = get_byte(0)` after every match cost x-ray +2% and markup +6%
    (a byte read out of the 16-byte block store just issued); matched literals read
    the window themselves instead;
  - keeping the four reps local too spilled on the rep-heavy path (x-ray
    212.8 → 217.3 ms); they stay in `self`.
- **16-byte block copies for every `dist >= 15` match** (`window.rs`): block `i`
  reads `[src + i, src + i + 16)`, which ends at or before its destination, so
  this is exact LZ77 semantics even for self-overlapping matches. Short reps and
  short matches no longer take a runtime-length `memcpy` call; distances below 15
  copy byte by byte.
- **Matched literal, re-measured**: inside the new loop the phase-split walk
  (agree phase, one data-random branch at the split, then the precomputed-index
  tail) beats the branch-free four-grandchild walk: x-ray 211.6 → 203.9 ms,
  ooffice 96.9 → 95.7, shape-rep 91.2 → 90.9. The branch-free walk's extra index
  arithmetic costs more than the mispredict once the per-symbol state holds more
  registers. The phase-split walk is what ships.

After step 2 (before the matched-literal flip) the geomean was **0.984×** of the asm.

## Step 3: measured NO-GOs (alternating A/B of two bench binaries, 3 rounds × median of 5)

| lever | x-ray | shape-lit | photo | markup | verdict |
|---|---:|---:|---:|---:|---|
| decision bits branch on the compare (asm goto `cmp; b.hs`, update inside each arm, 7-Zip asm style) | +3% | +0.4% | +0.4% | +5% | NO-GO: the select shape wins on this core |
| branch-free normalize in the literal walk (always load, shift 8 or 0) | +1% | **+17%** | **+21%** | +2% | NO-GO: the normalize branch predicts well |
| two literal-row base pointers (opaque `base + 1`, so each child load is `ldrh [base, c, lsl #1]`) | 0% | **+41%** | **+54%** | +3% | NO-GO: LLVM can no longer prove the probability store does not alias the next loads, and serializes them |

## Step 4: fewer live values in the chunk loop

The decode loop is one function with everything inlined, and on aarch64 it
is register-bound. Read from the disassembly: with a chunk-local window
cursor the stack references in `decode_chunk` rose from 133 to 193 (the
input pointer, the output pointer and `target` spilled), and `shape-lit`
lost 4% (it held under `-C llvm-args=-align-loops=64`, so not layout luck).
What shipped cuts live values instead:

- the range coder walks two pointers (`cur`, `end`) instead of slice + index;
- the output-backed window opens a per-chunk `FlatCursor` of pointers (`dst`,
  `start`, `size`) instead of reaching through `&mut Vec` after every byte
  store; the whole chunk plus one symbol's room is reserved when it opens,
  so the per-symbol capacity check is gone (the walk only starts a symbol
  while `len < target`, and one symbol writes at most `SYMBOL_ROOM`);
- the end marker leaves the loop (no per-symbol flag test); the "too early"
  error is decided once, with the same message and the same persisted flag.

Alternating A/B vs step 3 (ms, 2 rounds × median of 5): x-ray 204.3 → 200.8,
ooffice 96.0 → 94.9, winexe 45.4 → 44.7, shape-rep 90.9 → 90.0,
shape-match 74.1 → 73.1; the pure-literal streams pay ~1–2% (shape-lit
256.9 → 260.5, photo 195.9 → 200.2: the previous byte still round-trips
through a stack slot before the row index). 115 stack references.

NO-GO: hoisting `lc`/`lp_mask`/`pos_mask` into locals plus unchecked
`is_match`/literal-row indexing on top of this (more live values again):
no better on any stream, worse on markup/photo/shape-lit.

Not the census gap: `crc32fast` runs at 23 GB/s here (hardware CRC), and
`7zippy t` vs `7zz t` on photo have the same minor-fault and syscall profile.

## Step 5: `prev` dead on the match path (edfdc2b)

`prev` is only read while `state < 7`; after a match or rep the loop now
overwrites it with 0, so its old value is dead there and the allocator no
longer spills it across the match walks. photo −3.2%, shape-lit −2.5%.

## Step 6: per-branch literal state update, short-rep and 8-byte copies (370d96b)

Each literal arm knows its state class: the normal arm (`state < 7`) is
`state.saturating_sub(3)`, the matched arm (`7..=11`) a two-way select,
instead of one three-way chain after the walk. `FlatCursor` gains a one-byte
short rep and an 8-byte block tier for `7 <= dist < 15`. Alternating A/B vs
step 5 (vs asm, 2 rounds): x-ray 1.079 → 1.047, sao 1.055 → 1.045, ooffice
1.042 → 1.028, photo 1.041 → 1.031, shape-lit 1.039 → 1.030, winexe 1.026 →
1.017.

## Step 7: zero-padded chunk, one bounds guard per symbol (6cc6ec4)

Every normalize was `cbnz; cmp cur, end; b.hs; ldrb; b` where the asm has a
bare `ldrb` (7-Zip decodes the bulk only while `LZMA_REQUIRED_INPUT_MAX`
bytes remain). The native coder now decodes each chunk (at most 64 KiB) from
a reused copy followed by `CHUNK_PAD = 64` zero bytes: the read is unchecked
and `Walks::guard` clamps `cur` to `end` at each symbol start. Sound because
a bit normalizes at most once (one byte), the longest symbol is 48 bits, and
past the end every byte is zero either way, so the clamp changes no decoded
bit. `coder_running_past_a_short_chunk_matches_the_chain` drives the coder
~100 KB of output past a ≤45-byte chunk on all three arms. Alternating A/B
vs step 6 (vs asm, 2 rounds; a same-binary A/B on this box spreads ±0.5%):
ooffice 1.032 → 1.012, winexe 1.017 → 1.003, x-ray 1.054 → 1.049, photo
1.031 → 1.028, shape-match 0.967 → 0.960; markup and sao within noise.

## Census (7zippy#87, 12 members, median of 5)

| lane | lazippier main / 7zz | edfdc2b | 370d96b | 6cc6ec4 | 6cc6ec4, repeat |
|---|---:|---:|---:|---:|---:|
| lzma2 | 1.066 | 1.013 | 1.005 | 0.985 | 0.984 |
| x86 | 1.040 | 0.990 | 0.985 | 0.962 | 0.962 |
| arm | 1.058 | 1.007 | 1.000 | 0.976 | 0.982 |

Every BCJ lane, and the lzma2 lane under it, is at or under 1.00x of 7zz.

At 6cc6ec4 the members still above 1.00 on the lzma2 lane are x-ray 1.044,
sao 1.039, photo 1.032 (literal-dense) and winexe 1.001.
