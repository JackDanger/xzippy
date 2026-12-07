# Decode: output-backed window (the ring dictionary's double write dropped)

Follow-up to `decode-fanout-adoption.md` §6, lever 1. It ports lazippy#21's
output-backed window (lazippy `study/direct-output-and-gates.md` §A: +8.7%
on raw LZMA2 there) into xzippy's own LZMA2 chunk decode.

| measure | before (main, ring `Dict`) | after (this PR) | gain |
|---|---|---|---|
| raw LZMA2 `decode_7z`, 36 streams (0.5/2/8 MiB × 12 members) | — | — | **1.073× geomean** (0.996–1.131) |
| `7zippy t`, 12 full lzma2 members (7zz-built) | 1.26× of 7zz | **1.15× of 7zz** | **1.102×** |

Byte identity is gated by `src/tests/window_shapes.rs`, which compares ring
and output-backed decodes on every input class. Three planted
`FlatWindow` bugs were each caught.

## Shape, and which callers route where

xzippy's engine used to decode through lazippy's public ring `Dict`. Every
literal was written to the ring and then pushed to `out`. Every match was
`copy_within`'d inside the ring in wrap-sized pieces and then flushed. On
top of that the ring paid the wrap bookkeeping on every write, plus a
dictionary-sized allocation (4 GiB of lazy-zero pages for props 40).
lazippy's own `Window`/`FlatWindow` is crate-internal, so xzippy now owns a
copy in `src/decode/window.rs` over lazippy's public `Dict`:

- **`FlatWindow { out, base, size }`, the production shape.** The decode
  destination `Vec` is the dictionary's backing store. A match reads
  `out[len - 1 - dist]` and copies inside `out`, so every byte is written
  once.
  - `base` moves to the current output end on an LZMA2 dictionary reset
    (`0x01` / `0xE0..`).
  - The readable window is `min(len - base, size)`, which is the ring's
    `full`. So `dist >= full` errors with the same message
    (`distance N exceeds available window (F)`), and reads before the
    window's first byte return 0 in both shapes.
  - Ring-aliased reads at `dist >= size` are unreachable. Every distance the
    engine reads (`reps[0]` for matched literals) was validated by an earlier
    `repeat`, and state resets zero the reps.
- **The write path is lazippy's v2.**
  - `ensure_room()` runs at every symbol boundary of the engine walk. It
    keeps `SYMBOL_ROOM = 273 + 16` bytes of spare capacity, using one
    predicted compare and a cold `reserve`.
  - After that, literals and matches write unchecked. A short
    non-overlapping match (`len <= 16`, `dist >= 15`) is one 16-byte block
    copy into the room. Overlapping (RLE) matches copy forward byte by byte.
  - `decode_7z` reserves `n + SYMBOL_ROOM` up front.
  - The room invariant is `debug_assert`ed. The differential suite ran in a
    debug build with the asserts on (§Gates).
  - My first cut kept a capacity check on each literal and match, the safe
    v1. It measured 1.065× geomean, with movie/photo/mozilla at
    0.988–1.019×, which is lazippy's "v1 −1.2% on literals". The unchecked
    v2 lifts those members to 0.996–1.027× and the geomean to 1.073×.
- **`RingWindow { dict, out }`, the reference shape.** This is the old path,
  unchanged. It is reachable only through `decode_7z_ring_window`
  (`#[doc(hidden)]`), which serves as the differential test's reference and
  the `dec_wall` A/B arm.

**Routing.** Every decode entry point of this crate returns the whole output
in memory, so every caller routes to `FlatWindow`. That covers `decode_7z`,
which is the public API behind 7zippy's `[0x21]` coder in `t`/`x` and the
`fuzz_lzma2_chunks` target, and the `decode_7z_single_bit_chain` A/B arm. No
caller needs the window past the decode, so no production path keeps the
ring. **The public signatures are unchanged.** The engine is generic over
`W: Window`, and both shapes monomorphize.

## Gates

- **Window differential** (`src/tests/window_shapes.rs`, lazippy's
  `window_shapes.rs` as the template). For every input, both shapes must
  return the same bytes or the same error string. The inputs:
  - **Streams from every writer.** The wrapper, the native greedy, and
    priced:0 encoders, plus `lzma-rust2` at lc/lp/pb
    0/0/0, 1/2/2, 4/0/0 and 2/2/1, plus the chunk-parallel splice
    (**mid-stream dict resets**, one `0xE0`/`0x01` head per 64 KiB fragment).
    These are encoded at 4 KiB / 8 KiB / 256 KiB dicts, so the ring wraps
    hundreds of times, over 1 B–900 KB inputs that contain incompressible
    stretches (**uncompressed `0x01`/`0x02` chunks** and the
    `0xA0`/`0xC0` state resets after them).
  - **Variants of each stream:** short and long declared sizes, four
    truncations, and 24 random bit flips.
  - **Hand-built `0x01`/`0x02` raw chunks** between two dict-reset LZMA
    bodies.
  - **Out-of-window distances:** a 1 MiB stream declared under 4/8/32 KiB
    props.
  - **7zz's trained-resume fixture**: an uncompressed chunk, then an LZMA
    chunk with no state reset.
  - **Garbage streams in the fuzz target's input shape** (any props byte,
    any declared size). The suite ran 30,000 cases in a **debug** build, with
    overflow checks and the room `debug_assert`s live: no panic, and both
    shapes agreed.
- **Mutation check.** Each of these planted `FlatWindow` bugs fails the gate:
  - window `min(size + 1)`;
  - `get_byte` ignoring `base`;
  - `reset_dict` not moving `base`.
- `cargo test --release` passes with the feature off (85) and on (90). The
  fan-out differentials also pass in debug. clippy `-D warnings` is clean
  both ways, and fmt is clean.
- `dec_wall` asserts that all four arms (output-backed, ring, chain,
  lzma-rust2) match the original before timing. The CRC column below is
  identical across main and this PR.
- **`7zippy t` and `7zz t`:**
  - The 12 timed 7zz 25.01 archives pass `7zippy t` (CRC-checked).
  - Our own encodes pass: 30 members × {1m, 64k} through `7zippy a
    -mlzma2`, then `7zz t` (25.01) and `7zippy t` on this build, 60 of 60
    ok.
- **`fuzz_lzma2_chunks` (7zippy `fuzz/`) was not run under libFuzzer.**
  The box has only a stable toolchain, with no nightly and no `cargo fuzz`.
  The fuzz-shaped differential sweep above is the stand-in. Running the
  real target on a nightly box is still owed.

### Found on the way (pre-existing, encode side, not changed here)

`lzma-rust2` 0.16.5, the production **encode** wrapper, panics at a 4 KiB
dict on some inputs: `lz_encoder.rs:341: range start index … out of range`.
The trigger was the differential's 900 KB mixed sample at `dict = 4096`.
8 KiB and 64 KiB dicts encode the same input fine. 7z-facing callers reach
this only through `-mlzma2:4k` (props byte 0). The differential therefore
routes its 4 KiB rows through the native writers. A wrapper-side guard, or
routing 4 KiB to the native encoder, is a separate fix.

## Raw LZMA2 walls (`src/bin/dec_wall.rs`, MiB/s of output)

The box is aarch64 with 4 CPUs (Neoverse class), rustc 1.100.1, and the
default release profile. The streams are `xz --format=raw
--lzma2=preset=6,dict=1MiB` over 0.5/2/8 MiB prefixes of the 12 members
that `decode-fanout-adoption.md` §3 used. The CRCs below match that
receipt's.

Each cell is a median of 7, then the mean of two runs, with the main and
PR binaries alternated. "main" is xzippy `e5594e5` (the ring), built in a
worktree against the same lazippy `00890ea`. The "ring arm" is this PR's own
`decode_7z_ring_window`, so it isolates the window shape from everything
else in the binary.

| stream | crc32 | main (ring) | this PR (output-backed) | ring arm, same binary | lzma-rust2 | PR/main | PR/ring arm |
|---|---|---|---|---|---|---|---|
| access.log.2048.lzma2raw | 942adf6e | 356.4 | 393.8 | 355.8 | 324.9 | 1.105 | 1.107 |
| access.log.512.lzma2raw | 7cd4f06e | 319.6 | 352.9 | 318.6 | 293.0 | 1.104 | 1.107 |
| access.log.8192.lzma2raw | 1357db28 | 379.4 | 415.5 | 379.4 | 343.4 | 1.095 | 1.095 |
| aozora.txt.2048.lzma2raw | c63398db | 114.8 | 128.0 | 115.5 | 107.8 | 1.114 | 1.108 |
| aozora.txt.512.lzma2raw | 061e7c50 | 98.9 | 109.1 | 98.2 | 93.2 | 1.103 | 1.110 |
| aozora.txt.8192.lzma2raw | 7a8564ce | 124.2 | 136.7 | 124.2 | 114.6 | 1.101 | 1.101 |
| data.csv.2048.lzma2raw | d51b1ca5 | 205.7 | 226.1 | 205.1 | 189.8 | 1.099 | 1.102 |
| data.csv.512.lzma2raw | 760ffed3 | 197.8 | 216.6 | 197.0 | 183.2 | 1.095 | 1.099 |
| data.csv.8192.lzma2raw | bd46a133 | 219.9 | 241.1 | 219.2 | 202.4 | 1.096 | 1.100 |
| data.sqlite.2048.lzma2raw | 7e6a5b8d | 102.8 | 112.3 | 102.3 | 95.0 | 1.093 | 1.098 |
| data.sqlite.512.lzma2raw | 39bcde26 | 119.3 | 129.0 | 118.4 | 111.8 | 1.081 | 1.090 |
| data.sqlite.8192.lzma2raw | d3d429d2 | 92.0 | 101.2 | 91.9 | 85.2 | 1.099 | 1.101 |
| ecoli.fastq.2048.lzma2raw | c7337eb0 | 155.4 | 167.7 | 155.4 | 142.4 | 1.079 | 1.079 |
| ecoli.fastq.512.lzma2raw | 1e9bdde5 | 146.7 | 159.6 | 147.0 | 136.2 | 1.088 | 1.085 |
| ecoli.fastq.8192.lzma2raw | d6f2725c | 158.9 | 169.2 | 158.7 | 143.9 | 1.065 | 1.066 |
| monorepo.tar.2048.lzma2raw | 73f53d3a | 181.3 | 199.1 | 180.4 | 168.4 | 1.098 | 1.104 |
| monorepo.tar.512.lzma2raw | 9760a8c7 | 156.4 | 171.2 | 155.2 | 146.1 | 1.095 | 1.103 |
| monorepo.tar.8192.lzma2raw | 3a71afc7 | 191.6 | 209.4 | 190.8 | 176.7 | 1.093 | 1.098 |
| movie.mp4.2048.lzma2raw | 232b85de | 128.4 | 128.8 | 127.7 | 109.0 | 1.003 | 1.008 |
| movie.mp4.512.lzma2raw | 0a138a99 | 36.3 | 36.3 | 36.2 | 30.9 | 1.000 | 1.003 |
| movie.mp4.8192.lzma2raw | 388e98f1 | 209.9 | 209.1 | 208.6 | 177.6 | 0.996 | 1.002 |
| mozilla.2048.lzma2raw | eb6f7fd5 | 46.8 | 46.9 | 46.5 | 39.9 | 1.002 | 1.008 |
| mozilla.512.lzma2raw | bc1394b4 | 57.2 | 57.7 | 56.9 | 49.0 | 1.008 | 1.013 |
| mozilla.8192.lzma2raw | 6d43e68b | 60.3 | 61.9 | 60.1 | 52.8 | 1.027 | 1.030 |
| photo.jpg.2048.lzma2raw | 3ee46fbe | 34.4 | 34.4 | 34.3 | 29.2 | 1.000 | 1.003 |
| photo.jpg.512.lzma2raw | 3cd16024 | 35.0 | 35.1 | 34.9 | 29.9 | 1.003 | 1.006 |
| photo.jpg.8192.lzma2raw | 4874308e | 34.4 | 34.3 | 34.2 | 29.2 | 0.997 | 1.003 |
| tool.bin.2048.lzma2raw | 1374636a | 75.5 | 81.5 | 75.3 | 70.0 | 1.080 | 1.082 |
| tool.bin.512.lzma2raw | 0562c898 | 72.0 | 78.1 | 71.8 | 67.2 | 1.084 | 1.087 |
| tool.bin.8192.lzma2raw | a2ecad91 | 85.4 | 92.0 | 85.2 | 78.7 | 1.077 | 1.080 |
| x-ray.2048.lzma2raw | fe5bc60c | 40.4 | 45.5 | 40.0 | 38.5 | 1.127 | 1.137 |
| x-ray.512.lzma2raw | 3935efc5 | 37.7 | 42.7 | 37.2 | 36.3 | 1.131 | 1.147 |
| x-ray.8192.lzma2raw | 3537f3ed | 40.2 | 45.1 | 39.8 | 37.9 | 1.122 | 1.135 |
| xml.2048.lzma2raw | 36bd6061 | 243.6 | 263.8 | 241.8 | 222.3 | 1.083 | 1.091 |
| xml.512.lzma2raw | 00723c4b | 641.2 | 723.2 | 636.1 | 586.5 | 1.128 | 1.137 |
| xml.8192.lzma2raw | ff8f3051 | 304.8 | 330.4 | 303.1 | 277.9 | 1.084 | 1.090 |
| **geomean (36)** | | | | | | **1.073** (0.996–1.131) | 1.077 |

By size, PR/main geomean: 0.5 MiB 1.076, 2 MiB 1.073, 8 MiB 1.070

Per member (geomean of 0.5/2/8 MiB), PR/main: access.log 1.101, aozora.txt 1.106, data.csv 1.097, data.sqlite 1.091, ecoli.fastq 1.077, monorepo.tar 1.095, movie.mp4 1.000, mozilla 1.012, photo.jpg 1.000, tool.bin 1.080, x-ray 1.127, xml 1.098

The window is the whole gain: PR/ring-arm tracks PR/main.

- **Match-dominated members gain the most:** x-ray +12.7%, aozora +10.6%,
  access.log +10.1%, xml +9.8%.
- **Pure-literal members stay flat:** movie and photo at 1.000×, mozilla at
  1.012×. As in lazippy, the ring's two stores per literal were never their
  bottleneck; the literal walk is.

## End to end: `7zippy t` on the lzma2 members

Each archive is `7zz a -t7z -m0=lzma2 -md=1m -mmt=1` of the full member,
written with 7-Zip 25.01 arm64 from 7-zip.org (under /tmp, the
`install_7zz.sh` pin). I built 7zippy twice, with fat LTO and
`--no-default-features --features lzma,lzma2` (the box has no cmake):

- **main:** a scratch family tree under /tmp in which `lazippier` points at
  xzippy main.
- **this PR:** the thread's own 7zippy clone in which `lazippier` points at
  this branch.

Both builds use lazippy `00890ea`. Neither 7zippy checkout was modified.
Each cell is a median of 5, with the three commands interleaved per rep
after one warm-up.

| archive | 7zippy t main (ms) | 7zippy t this PR (ms) | 7zz 25.01 t (ms) | PR/main speedup | main/7zz | PR/7zz |
|---|---|---|---|---|---|---|
| access.log.lzma2.7z | 83.3 | 74.9 | 68.2 | 1.111 | 1.22x | 1.10x |
| aozora.txt.lzma2.7z | 97.9 | 86.7 | 79.2 | 1.128 | 1.24x | 1.10x |
| data.csv.lzma2.7z | 136.0 | 121.0 | 104.9 | 1.124 | 1.30x | 1.15x |
| data.sqlite.lzma2.7z | 438.0 | 395.3 | 345.3 | 1.108 | 1.27x | 1.14x |
| ecoli.fastq.lzma2.7z | 167.1 | 151.8 | 130.1 | 1.100 | 1.28x | 1.17x |
| monorepo.tar.lzma2.7z | 275.2 | 245.1 | 218.3 | 1.123 | 1.26x | 1.12x |
| movie.mp4.lzma2.7z | 106.9 | 103.6 | 83.0 | 1.032 | 1.29x | 1.25x |
| mozilla.lzma2.7z | 584.3 | 529.8 | 453.8 | 1.103 | 1.29x | 1.17x |
| photo.jpg.lzma2.7z | 188.7 | 183.2 | 151.6 | 1.030 | 1.24x | 1.21x |
| tool.bin.lzma2.7z | 661.8 | 598.6 | 514.4 | 1.106 | 1.29x | 1.16x |
| x-ray.lzma2.7z | 207.8 | 180.1 | 154.7 | 1.153 | 1.34x | 1.16x |
| xml.lzma2.7z | 21.7 | 19.5 | 18.8 | 1.113 | 1.15x | 1.04x |
| **geomean (12)** | | | | **1.102** | 1.26x | **1.15x** |

main/7zz = **1.26×** reproduces the last receipt's 1.26× exactly. This PR
is at **1.15×** of 7zz.

- The gain (1.102×) is a little below lazippy's own `7zippy t` +10.0%.
- movie and photo gain the least (1.03×), in line with their flat raw-stream
  rows. The rest of their `t` gain is the dropped dict-sized ring
  allocation.
- The literal-heavy members are now the furthest from 7zz: movie 1.25×,
  photo 1.21×. Next come mozilla, ecoli and tool.bin at 1.16–1.17×.

## Residual and next levers

The owner's rule (no slower than 7zz) is still not met on any member.
`7zippy t` runs 1.04× (xml) to 1.25× (movie) of 7zz. The remaining levers
are the ones `decode-fanout-adoption.md` §6 named after this one:

1. **The literal walk.** movie and photo did not move with the window, and
   they now carry the largest gap.
2. **The `pos` spill at byte pulls.** The emit stores the coder's `pos` to
   a stack slot on every pull.
3. **The `is_match` → `is_rep*` decision chain** (x-ray). lazippy measured
   its rep-gate fan-out as NO-GO.

## Reproduce

```
# streams: xz --format=raw --lzma2=preset=6,dict=1MiB -c <member prefix> > <name>.lzma2raw
cargo run --release --bin dec_wall -- 7 <raw_dir> <streams>/*.lzma2raw
cargo test --release window_shapes
XZIPPY_DIFF_CASES=30000 cargo test window_shapes_decode_identically_garbage   # debug build
```
