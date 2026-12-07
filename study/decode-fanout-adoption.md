# Study(decode): adopting lazippy's child fan-out walks in xzippy's LZMA2 engine

**Disposition: IMPLEMENTED AND SHIPPED** (default decode path; `decode_7z`).
Follow-up named by lazippy `study/decode-fanout-walk.md` §7 lever 1: 7zippy's
`-m0=lzma2` folders run *this* crate's engine, which called
`RangeDecoder::decode_bit` once per tree level, so those `7zippy t` rows read
0.999× after lazippy's walk landed. They now move:

| measure (aarch64, this box) | main | this PR | ratio |
|---|---|---|---|
| raw LZMA2, 36 streams (12 members × 0.5/2/8 MiB), `decode_7z` | — | — | **1.120× geomean** (1.089–1.162), no stream regresses |
| `7zippy t`, 12 full 7zz-built lzma2 members (CRC-verified) | 1.42× of 7zz | **1.26× of 7zz** | **1.127× geomean** (1.109–1.170) |
| criterion `benches/decode.rs` 2 MiB sample | 127.19 MiB/s | **147.63 MiB/s** | +16.1% (lzma-rust2 control flat: 125.15 → 125.35) |

The 0.999× the LZMA2 rows read after lazippy PR #19 is gone. The census-driven
delta (lazippy's LZMA folders moved and the LZMA2 folders didn't) is closed:
lazippy's own lzma rows went 1.35× → 1.25× of 7zz under the same walk, and
the lzma2 rows here now go 1.42× → 1.26×. **The owner's rule is not met yet**:
7zz still wins every lzma2 member (1.15–1.35×). §6 names the residual.

## 1. What changed (`src/decode/engine.rs`)

**Adoption mode: the public API, not vendored.** Every multi-bit tree walk
calls lazippy's `pub` walks on `RangeDecoder` (lazippy @ `00890ea`, main):

| walk | before (xzippy main) | now |
|---|---|---|
| normal literal (8 bits) | `decode_bit` loop over a `0x300` row | `decode_literal_fanout(&mut [u16; 0x400])` |
| matched literal | `offset`/`match_bit` `decode_bit` loop | `decode_matched_literal_fanout(row, match_byte)` (two-phase agree/tail) |
| length low / mid (3 bits), high (8 bits) | `decode_bit_tree` | `decode_tree_fanout::<8, false>` / `::<256, false>` |
| distance slot (6 bits) | `decode_bit_tree` | `decode_tree_fanout::<64, false>` |
| align (4 bits, reverse) | `decode_reverse_bit_tree` | `decode_tree_fanout::<16, true>` |
| distance footers (slots 4–13) | `decode_reverse_bit_tree` on a `dist_special[lo..hi]` slice | `decode_reverse_fanout_at(&mut dist_special, lo, limit)` |
| coder state | the caller's `&mut RangeDecoder` | the chunk walk runs on a frame-local copy (`mem::replace` with a parked 5-zero-byte coder, written back on every exit) |

Table layout changes the walks require, all internal: literal rows are
`Box<[[u16; 0x400]]>` (the `0x300` tree plus padding the last-level child
loads read and discard), and `dist_special` is padded 124 → 256. Single-bit
decisions (`is_match`, `is_rep*`, length choices) stay `decode_bit`. lazippy
measured the rep-gate fan-out NO-GO (`direct-output-and-gates.md` §B).

**Why the API and not a vendored copy.** The load-bearing detail of the walk
is the *value* select. Written as a plain `if`, LLVM folds "load both
children, select the value" back into "select the address, load once", which
puts the load back on the chain and keeps only ~⅓ of the gain (lazippy
measured movie +4.6% vs +15%). lazippy pins the select with an asm
`cmp`+`csel` (aarch64) / `cmp`+`cmovae` (x86_64) in its private
`select_loaded`. Calling the public walks inherits that pin unchanged.
A vendored copy would have had to duplicate the asm and could drift from the
walk lazippy's own differential test gates. Emit check on this crate's own
instantiation (`--emit asm`, aarch64), normal-literal level inside
`decode_chunk_stream`:

```
lsr   w13, w17, #11          ; range >> 11
bfi   x12, x14, #1, #2       ; node = 2s + bit (feeds the next loads only)
mul   w18, w13, w16          ; bound
add   x13, x9, x12, lsl #2
ldrh  w1, [x13]              ; P[2s]   — issued alongside the mul
...
ldrh  w2, [x13, #2]          ; P[2s+1]
...
//APP
cmp   w15, w18
csel  w15, w2, w1, hs        ; p' = selected *value*
//NO_APP
cbnz  w3, …                  ; normalize (predicted)
```

Same shape as lazippy's §6. `csel …, hs` sites in the xzippy object: 8 on
main, 115 on this branch.

**The pre-adoption walks stay compiled** as the `FAN = false` instantiation
of a const-generic engine (`ref_walk::{literal, matched_literal}` are the old
literal loops verbatim; the old trees are lazippy's `decode_bit_tree` /
`decode_reverse_bit_tree`), reachable as the doc-hidden
`decode::decode_7z_single_bit_chain`. It is the differential tests' reference
and the A/B arm of `dec_wall`, and it is not a production path. lazippy uses a
cargo feature for this (`single-bit-chain`). A const generic lets both arms
live in one test binary, so the engine-level differential runs on every
`cargo test`.

## 2. Gates

- **Walk-level differential**
  (`decode::engine::fanout_tests::fanout_walks_match_pre_adoption_walks`,
  the lazippy `fanout_walks_match_single_bit_chain` shape): 20,000 cases.
  Each case runs normal literal, matched literal (random match byte),
  length 8 / 256, slot 64, align 16-reverse, and one of the ten footer slots
  (rotating). Each walk starts from a random coder state (0–47 random
  `decode_bit`s on two coders over the same random stream). A quarter of the
  streams are 5–40 bytes, so the walks run past the end into the zero
  padding. Symbol, `range`, `code`, `consumed` and every table slot,
  padding included, must match. **Mutation check:** flipping the reference
  matched walk's `^ !match_bit` to `^ match_bit` fails it on the first
  cases.
- **Engine-level differential**
  (`tests::fanout_walk::fanout_decode_matches_single_bit_chain_on_random_streams`):
  `decode_7z` vs `decode_7z_single_bit_chain` over random LZMA2 streams.
  Random lc/lp/pb (lc+lp ≤ 4, pb ≤ 4), random chunk sizes (1 B–16 KiB or
  unchunked), and payloads mixing small-alphabet literal runs, near/far
  repeats (short and 300-byte lengths), byte runs and raw random spans
  (passthrough chunks). Both arms must equal the input. Each stream also gets
  two bit-flipped variants and one truncated variant, where both arms must
  return the same bytes or the same error message. The corruption arm is
  asserted to hit both Ok and Err exits. Run at **3,000 streams (9,000
  corrupted/truncated variants)**: green, 98 s release. The committed default
  is 300 (`XZIPPY_DIFF_CASES` raises it).
- `frame_local_coder_is_written_back`: the caller's coder comes back
  advanced on the walk's exit.
- `cargo test --release -- --include-ignored`: 80/80 (after rebasing onto main `1c0d1aa`) (7zz on PATH; oracle +
  7zz-accepts-our-encode suites included). clippy `--all-targets -D
  warnings` (pre-commit hook) and rustfmt clean.
- **Byte-CRC vs lzma-rust2**: `dec_wall` asserts xzippy (both arms) ==
  `lzma_rust2::Lzma2Reader` == the original on all 36 streams before timing,
  and prints the output CRC32. The CRCs are identical between the main and
  PR binaries (table below).
- **`7zippy t` round-trips**: all 12 full members `Everything is Ok` (per-file
  CRC32) on both builds, in every one of the 5 × 2 timed runs.
- x86_64: `cargo build --release --target x86_64-unknown-linux-gnu` clean.
  The emit carries the walks' `cmovae` (196 sites in the xzippy object).
  **Not timed** (no x86 host). The x86 census runner cells are the real
  gate.

## 3. Raw LZMA2 walls (`src/bin/dec_wall.rs`)

Box: aarch64, 4 CPU (Neoverse class, `perf_event_paranoid=4`), rustc 1.100.1,
default release profile. Streams:
`xz --format=raw --lzma2=preset=6,dict=1MiB` over 0.5/2/8 MiB prefixes of the
12 census members (`make corpora`: silesia + squishy; enwik8 failed its
checksum and calgary was skipped, as in the lazippy receipt). Decode through
`xzippy::decode::decode_7z` (props 16 = 1 MiB). Median-of-7 per run, mean of
two runs (main and PR binaries alternated). MiB/s of output.
"chain" = this branch's `FAN = false` arm: the old walks plus the frame-local
coder and the walks' `#[inline(always)]`.

| stream | crc32 | main | this PR | chain (A/B) | lzma-rust2 | PR/main | PR/chain |
|---|---|---|---|---|---|---|---|
| access.log.2048.lzma2raw | 942adf6e | 319.4 | 356.8 | 331.4 | 326.7 | 1.117 | 1.077 |
| access.log.512.lzma2raw | 7cd4f06e | 284.5 | 318.8 | 295.6 | 295.5 | 1.120 | 1.078 |
| access.log.8192.lzma2raw | 1357db28 | 338.6 | 380.2 | 352.5 | 345.9 | 1.123 | 1.079 |
| aozora.txt.2048.lzma2raw | c63398db | 103.8 | 115.8 | 108.5 | 108.2 | 1.115 | 1.067 |
| aozora.txt.512.lzma2raw | 061e7c50 | 89.2 | 98.9 | 92.7 | 93.8 | 1.109 | 1.067 |
| aozora.txt.8192.lzma2raw | 7a8564ce | 110.8 | 124.3 | 116.2 | 115.3 | 1.122 | 1.070 |
| data.csv.2048.lzma2raw | d51b1ca5 | 187.3 | 204.9 | 195.1 | 189.7 | 1.094 | 1.050 |
| data.csv.512.lzma2raw | 760ffed3 | 180.5 | 196.6 | 187.2 | 184.1 | 1.089 | 1.050 |
| data.csv.8192.lzma2raw | bd46a133 | 199.9 | 219.1 | 208.1 | 202.1 | 1.096 | 1.053 |
| data.sqlite.2048.lzma2raw | 7e6a5b8d | 92.8 | 102.7 | 94.8 | 95.4 | 1.106 | 1.083 |
| data.sqlite.512.lzma2raw | 39bcde26 | 108.8 | 119.2 | 110.8 | 112.0 | 1.096 | 1.075 |
| data.sqlite.8192.lzma2raw | d3d429d2 | 83.5 | 92.0 | 85.4 | 85.8 | 1.101 | 1.077 |
| ecoli.fastq.2048.lzma2raw | c7337eb0 | 140.3 | 155.8 | 144.6 | 143.1 | 1.110 | 1.078 |
| ecoli.fastq.512.lzma2raw | 1e9bdde5 | 132.4 | 146.8 | 136.1 | 136.5 | 1.108 | 1.079 |
| ecoli.fastq.8192.lzma2raw | d6f2725c | 142.9 | 158.9 | 147.3 | 144.8 | 1.113 | 1.079 |
| monorepo.tar.2048.lzma2raw | 73f53d3a | 162.4 | 180.9 | 169.4 | 169.1 | 1.115 | 1.068 |
| monorepo.tar.512.lzma2raw | 9760a8c7 | 140.6 | 156.0 | 146.2 | 147.1 | 1.110 | 1.067 |
| monorepo.tar.8192.lzma2raw | 3a71afc7 | 170.6 | 191.1 | 178.6 | 177.6 | 1.120 | 1.070 |
| movie.mp4.2048.lzma2raw | 232b85de | 110.5 | 128.2 | 111.8 | 109.2 | 1.160 | 1.147 |
| movie.mp4.512.lzma2raw | 0a138a99 | 31.2 | 36.3 | 31.6 | 30.9 | 1.162 | 1.149 |
| movie.mp4.8192.lzma2raw | 388e98f1 | 180.8 | 209.6 | 182.8 | 178.3 | 1.159 | 1.147 |
| mozilla.2048.lzma2raw | eb6f7fd5 | 40.2 | 46.7 | 40.7 | 40.0 | 1.162 | 1.147 |
| mozilla.512.lzma2raw | bc1394b4 | 49.4 | 57.1 | 50.0 | 49.1 | 1.156 | 1.142 |
| mozilla.8192.lzma2raw | 6d43e68b | 52.7 | 60.2 | 53.4 | 52.9 | 1.142 | 1.127 |
| photo.jpg.2048.lzma2raw | 3ee46fbe | 29.7 | 34.4 | 30.0 | 28.8 | 1.158 | 1.147 |
| photo.jpg.512.lzma2raw | 3cd16024 | 30.2 | 35.0 | 30.5 | 29.9 | 1.159 | 1.148 |
| photo.jpg.8192.lzma2raw | 4874308e | 29.6 | 34.3 | 29.9 | 29.3 | 1.159 | 1.147 |
| tool.bin.2048.lzma2raw | 1374636a | 68.7 | 75.4 | 70.3 | 70.2 | 1.098 | 1.073 |
| tool.bin.512.lzma2raw | 0562c898 | 65.5 | 72.0 | 66.8 | 67.1 | 1.100 | 1.079 |
| tool.bin.8192.lzma2raw | a2ecad91 | 77.8 | 85.4 | 79.7 | 79.4 | 1.098 | 1.072 |
| x-ray.2048.lzma2raw | fe5bc60c | 36.6 | 40.4 | 36.8 | 38.5 | 1.104 | 1.096 |
| x-ray.512.lzma2raw | 3935efc5 | 34.1 | 37.6 | 34.2 | 36.0 | 1.103 | 1.099 |
| x-ray.8192.lzma2raw | 3537f3ed | 36.2 | 40.1 | 36.5 | 38.1 | 1.108 | 1.100 |
| xml.2048.lzma2raw | 36bd6061 | 218.8 | 243.5 | 226.2 | 224.6 | 1.113 | 1.076 |
| xml.512.lzma2raw | 00723c4b | 573.7 | 643.6 | 593.5 | 597.1 | 1.122 | 1.084 |
| xml.8192.lzma2raw | ff8f3051 | 271.5 | 304.2 | 281.4 | 279.9 | 1.121 | 1.081 |
| **geomean (36)** | | | | | | **1.120** (1.089–1.162) | 1.092 |

Per member (geomean of the three sizes), PR/main: access.log 1.120, aozora
1.115, data.csv 1.093, data.sqlite 1.101, ecoli.fastq 1.111, monorepo.tar
1.115, movie.mp4 1.160, mozilla 1.153, photo.jpg 1.159, tool.bin 1.098, x-ray
1.105, xml 1.118. PR vs lzma-rust2: 1.097× geomean. main trailed
lzma-rust2 on 28 of 36 streams; this PR is ahead on all 36.

**Share split:** PR/chain = 1.092 is the fan-out walks; chain/main ≈ 1.026 is
the frame-local coder plus the walk functions' forced inlining. Lazippy saw
≈ +9.5% / +1.7%. The literal-heavy members (movie/photo/mozilla) take the
largest fan-out share (1.13–1.15× over chain), as in lazippy.

## 4. End to end: `7zippy t` (full members, `7zz a -m0=lzma2 -md=1m -mmt=1`)

7zippy `main` (`ec03e21`) built twice in a scratch family tree under /tmp
(`lazippier` → xzippy main / → this branch; lazippy `00890ea` both times;
7zippy's fat-LTO release profile; `--no-default-features --features
lzma,lzma2`, since the box has no cmake for gzippy's zlib-ng). The 7zippy
checkout was not modified. Median-of-5, the three commands interleaved per
rep. 7zz = 7-Zip 25.01 arm64 from 7-zip.org (the `install_7zz.sh` pin,
under /tmp). The box's apt 7zz 23.01 is a slower non-ASM build: same
PR/main ratio (1.129), but it flatters every 7zz ratio, so it is not used
below.

| archive | 7zippy t main (ms) | 7zippy t this PR (ms) | 7zz t (ms) | PR/main speedup | main/7zz | PR/7zz |
| access.log.lzma2.7z | 93.2 | 82.5 | 67.7 | 1.130 | 1.38x | 1.22x |
| aozora.txt.lzma2.7z | 110.1 | 97.3 | 78.5 | 1.131 | 1.40x | 1.24x |
| data.csv.lzma2.7z | 149.4 | 134.6 | 104.5 | 1.109 | 1.43x | 1.29x |
| data.sqlite.lzma2.7z | 490.6 | 434.8 | 344.4 | 1.128 | 1.42x | 1.26x |
| ecoli.fastq.lzma2.7z | 186.5 | 166.0 | 129.2 | 1.124 | 1.44x | 1.28x |
| monorepo.tar.lzma2.7z | 308.1 | 273.4 | 217.7 | 1.127 | 1.42x | 1.26x |
| movie.mp4.lzma2.7z | 123.1 | 106.4 | 81.3 | 1.157 | 1.51x | 1.31x |
| mozilla.lzma2.7z | 650.1 | 581.1 | 451.8 | 1.119 | 1.44x | 1.29x |
| photo.jpg.lzma2.7z | 220.0 | 188.0 | 150.3 | 1.170 | 1.46x | 1.25x |
| tool.bin.lzma2.7z | 729.8 | 657.6 | 513.2 | 1.110 | 1.42x | 1.28x |
| x-ray.lzma2.7z | 229.9 | 207.4 | 153.4 | 1.109 | 1.50x | 1.35x |
| xml.lzma2.7z | 23.6 | 21.2 | 18.4 | 1.113 | 1.28x | 1.15x |
| **geomean (12)** | | | | **1.127** | 1.42x | 1.26x |

The `t` gain (1.127×) is a touch above the raw-stream gain (1.120×) because
the full members are larger than most prefixes, so per-call setup is a
smaller share.

## 5. Where the fan-out did NOT help (or wasn't measured)

- **No regressing stream on aarch64.** The smallest gains are data.csv
  (1.089–1.096) and tool.bin (1.098–1.100). They are match-dominated, so
  literal walks are a smaller share of their bits. x-ray (rep-heavy,
  1.103–1.108) has the smallest fan-out-only share (PR/chain 1.096–1.100):
  its cost sits in the `is_rep*` decision chain, which the fan-out does not
  touch.
- **x86_64 is unmeasured.** The `cmovae` select is checked by emit only. If
  `cmovae` turns out slower than `csel` relative to the load it hides on
  some x86 core, the runner cells will show it. Those cells are the gate.
  Until then, the x86 claim is "byte-identical and compiles to the intended
  shape", not "faster".
- **No-`optimization` lazippy builds**, where lazippy's select falls back to
  a plain `if`, keep only part of the gain (~⅓ per lazippy's own
  measurement). xzippy uses lazippy's default features.

## 6. Residual vs 7zz and the next levers

The lzma2 rows sit at 1.15–1.35× of 7zz (geomean 1.26×). Named, not built
here:

1. **Output-backed window** (lazippy `direct-output-and-gates.md` §A:
   +8.7% raw LZMA2 / +10.0% `7zippy t` there). xzippy still decodes
   through lazippy's ring `Dict` (two writes per byte plus wrap
   bookkeeping), while `decode_7z` always holds the whole output in memory.
   lazippy's `FlatWindow` is crate-internal, so this needs either a public
   lazippy window type or an xzippy-owned flat window. Expected: the
   largest single remaining step.
2. **`pos` spill at byte pulls.** The emit shows the coder's `pos` stored to
   a stack slot on every byte pull (`stur x14, [x29, #-112]`, 40 sites), so
   the frame-local copy is not fully register-resident across
   `decode_chunk_stream`'s fused body. Worth a look alongside lever 1.
3. The per-symbol decision chain (`is_match` → `is_rep*`; x-ray), as in
   lazippy §7 lever 3.

## Reproduce

```
cargo run --release --bin dec_wall -- 7 <raw_dir> <streams>/*.lzma2raw
XZIPPY_DIFF_CASES=3000 cargo test --release fanout
```
