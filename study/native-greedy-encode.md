# Native greedy encode vs the lzma-rust2 wrapper vs 7zz: backend-split receipt

## Re-census 2026-12-07: lazippy main @ `1688a75` (lazippy#20)

lazippy#20 made three changes. The 4-byte hash head now scales with the dict
instead of holding 2^11 slots. The production greedy gained lazy one-step
rules, with CHAIN_DEPTH going from 96 to 48. The priced tier now carries a
BT4-class tree finder, default depth 32. This receipt re-runs the census
below with the same recipe (30 members, 1m dict, median of 3, t=1 and t=4)
against that lazippy. The engines are `wrapper`, `greedy` (lazippy's new
defaults, 96/48 lazy), and `priced:0`. `priced:0` is a new knob form that
runs the priced tier at lazippy's own default depth. Plain `priced` keeps the
feature route's pinned 512. The rule this receipt set: **flip the production
default when a native row is at or under 7zz on both wall and bytes in the
TOTAL row.**

**Decision: not flipped. The wrapper stays the production default, and its
bytes are unchanged.** No native TOTAL row passes on both axes. Per member,
**0 of 30** members have a native row under 7zz on both.

| engine | t=1 wall × 7zz | t=1 bytes × 7zz | t=4 wall × 7zz `-mmt=4` | t=4 bytes × 7zz |
|---|---|---|---|---|
| wrapper (production) | 1.40 | 0.987 | 1.74 | 0.987 |
| native greedy, lazy 96/48 | **0.50** | 1.082 | **0.68** | 1.079 |
| native priced:0 (BT4, depth 32) | 1.61 | **0.983** | 1.99 | **0.983** |
| 7zz 23.01 (reference) | 1.00 (127.4 s) | 1.00 (133.3 MB) | 1.00 (34.6 s) | 1.00 |

Against the 2026-12-06 receipt below:

- **Greedy** went from 0.90× wall / 1.166× bytes to 0.50× / 1.082×. Its size
  gap halved.
- **Priced** went from 25–50× wall on 8 MiB samples to 1.61× on the census,
  at 0.983× bytes. That matches lazippy's own 1.72× / 0.983× on silesia.
- The wall ratios come from the same session. This box ran about 15% slower
  in absolute terms today: 7zz took 127.4 s here vs 111.4 s yesterday. The
  wrapper's bytes are identical to yesterday's member by member.

The residual, per member:

- **Greedy misses on size.** It is 1.7–25% larger everywhere except the
  incompressible media files (≈1.00). The worst members are data.sqlite
  1.252, reymont 1.212, data.csv 1.186 and aozora 1.177.
- **Priced:0 misses on wall.** It is 1.25–1.66× on most members and 2–3.7×
  on the highly redundant text and log members (access.log 3.65, nci 3.30,
  data.json 2.87, xml 2.03, data.csv 1.91). Those are also where it beats
  7zz on bytes the most (0.81–0.92).
- **The closest point** is priced:0 on photo.jpg / movie.mp4 / sao: 1.25–1.27×
  wall at 1.000 bytes. To flip, the priced tier needs about 1.6× more speed
  across the board. Alternatively, the greedy tier needs about 8% fewer bytes
  at its current 2× headroom on wall.

| member | greedy size × 7zz (wall ×) | priced:0 wall × 7zz (size ×) | either native under 7zz on both? |
|---|---|---|---|
| silesia/dickens | **1.147** (0.55) | **1.30** (0.998) | no |
| silesia/mozilla | **1.067** (0.46) | **1.50** (0.995) | no |
| silesia/mr | **1.079** (0.52) | **1.46** (1.001) | no |
| silesia/nci | **1.017** (0.30) | **3.30** (0.829) | no |
| silesia/ooffice | **1.063** (0.60) | **1.30** (1.000) | no |
| silesia/osdb | **1.083** (0.50) | **1.48** (0.989) | no |
| silesia/reymont | **1.212** (0.34) | **1.36** (0.987) | no |
| silesia/samba | **1.067** (0.45) | **1.66** (0.979) | no |
| silesia/sao | **1.089** (0.86) | **1.27** (1.001) | no |
| silesia/webster | **1.101** (0.49) | **1.56** (0.972) | no |
| silesia/x-ray | **1.087** (0.80) | **1.33** (1.002) | no |
| silesia/xml | **1.058** (0.30) | **2.03** (0.915) | no |
| squishy/access.log | **1.020** (0.39) | **3.65** (0.830) | no |
| squishy/aozora.txt | **1.177** (0.44) | **1.29** (0.998) | no |
| squishy/armexe.elf | **1.063** (0.53) | **1.53** (0.999) | no |
| squishy/data.csv | **1.186** (0.25) | **1.91** (0.814) | no |
| squishy/data.json | **1.062** (0.39) | **2.87** (0.880) | no |
| squishy/data.parquet | **1.019** (0.89) | **1.33** (0.994) | no |
| squishy/data.sqlite | **1.252** (0.52) | **1.46** (1.004) | no |
| squishy/dickens | **1.147** (0.54) | **1.26** (0.996) | no |
| squishy/ecoli.fastq | **1.144** (0.29) | **1.57** (0.992) | no |
| squishy/engine.wasm | **1.076** (0.54) | **1.45** (1.001) | no |
| squishy/markup.xml | **1.095** (0.47) | **1.59** (0.966) | no |
| squishy/minjs.min.js | **1.086** (0.50) | **1.45** (0.993) | no |
| squishy/monorepo.tar | **1.106** (0.38) | **1.70** (0.974) | no |
| squishy/movie.mp4 | **1.001** (1.15) | **1.27** (1.000) | no |
| squishy/photo.jpg | **1.002** (1.13) | **1.25** (1.000) | no |
| squishy/symbols.dwarf | **1.077** (0.34) | **1.48** (0.996) | no |
| squishy/tool.bin | **1.077** (0.47) | **1.51** (0.991) | no |
| squishy/winexe.exe | **1.109** (0.54) | **1.54** (1.034) | no |

### Bug found by the re-census, fixed here: passthrough flip inside the finish tail

At t=1, `priced:0` on `squishy/tool.bin` wrote an archive that both `7zz t`
and `7zippy t` rejected. The error was `distance 199320511 exceeds available
window`. I bisected it down to an 8,386,844-byte slice of tool.bin.

**This was an xzippy bug, not a lazippy one.** lazippy's one-shot and chunked
pushes round-trip at depths 0, 32 and 512. The bug was in
`encode_lzma2_stream_persistent_with`:

- `finish_stream` can return **two** regions at once: a budget cut inside the
  held-back tail, then the final flush. lazippy#20's full-precision priced
  hold-back made that reachable.
- When the first of those regions is incompressible, it goes out as `0x02`
  passthrough. But the second region had already been coded on the
  probability state the flip discards.
- The orchestration labelled that second region `0xA0` (state reset), so the
  decoder diverged at its first byte.
- Mid-stream flips were never affected, because `advance_uncompressed` runs
  before the next push.

**Fix:** after a tail flip, the remaining tail regions also go out as
passthrough. The bytes stay exact and the cost is one raw tail. The
regression test is `tests::backends::tail_flip_round_trips_on_every_native_tier`
(synthetic random + suffix tails × priced:0 / priced / greedy). It **fails
without the fix and passes with it**. The default wrapper route never went
through this code. The tool.bin `priced:0` rows in the committed JSONL are
the re-run on the fixed build (marked `"note"`): 1.51× / 0.991× at t=1, both
decoders ok.

### Walls, t=1 (1m, median of 3), lazippy `1688a75`

| member | t | 7zz wall s | 7zz bytes | wrapper wall× / size× | greedy wall× / size× | priced:0 wall× / size× | decode (7zz t / ours t) |
|---|---|---|---|---|---|---|---|
| silesia/dickens | 1 | 4.28 | 2973440 | 1.14 / 0.999 | 0.55 / 1.147 | 1.30 / 0.998 | all ok |
| silesia/mozilla | 1 | 11.78 | 13998323 | 1.32 / 0.997 | 0.46 / 1.067 | 1.50 / 0.995 | all ok |
| silesia/mr | 1 | 2.30 | 2776648 | 1.23 / 1.000 | 0.52 / 1.079 | 1.46 / 1.001 | all ok |
| silesia/nci | 1 | 3.86 | 2153190 | 2.37 / 0.883 | 0.30 / 1.017 | 3.30 / 0.829 | all ok |
| silesia/ooffice | 1 | 1.87 | 2463005 | 1.17 / 1.000 | 0.60 / 1.063 | 1.30 / 1.000 | all ok |
| silesia/osdb | 1 | 2.61 | 2940039 | 1.31 / 0.991 | 0.50 / 1.083 | 1.48 / 0.989 | all ok |
| silesia/reymont | 1 | 2.45 | 1392667 | 1.23 / 0.989 | 0.34 / 1.212 | 1.36 / 0.987 | all ok |
| silesia/samba | 1 | 3.70 | 4112069 | 1.50 / 0.984 | 0.45 / 1.067 | 1.66 / 0.979 | all ok |
| silesia/sao | 1 | 2.40 | 4438258 | 1.15 / 1.000 | 0.86 / 1.089 | 1.27 / 1.001 | all ok |
| silesia/webster | 1 | 12.24 | 9592266 | 1.39 / 0.976 | 0.49 / 1.101 | 1.56 / 0.972 | all ok |
| silesia/x-ray | 1 | 2.65 | 4493718 | 1.14 / 1.001 | 0.80 / 1.087 | 1.33 / 1.002 | all ok |
| silesia/xml | 1 | 0.62 | 484327 | 1.87 / 0.937 | 0.30 / 1.058 | 2.03 / 0.915 | all ok |
| squishy/access.log | 1 | 2.49 | 2035281 | 2.73 / 0.873 | 0.39 / 1.020 | 3.65 / 0.830 | all ok |
| squishy/aozora.txt | 1 | 4.62 | 2953550 | 1.16 / 0.998 | 0.44 / 1.177 | 1.29 / 0.998 | all ok |
| squishy/armexe.elf | 1 | 0.25 | 438246 | 1.29 / 0.998 | 0.53 / 1.063 | 1.53 / 0.999 | all ok |
| squishy/data.csv | 1 | 5.58 | 2510151 | 1.83 / 0.813 | 0.25 / 1.186 | 1.91 / 0.814 | all ok |
| squishy/data.json | 1 | 1.77 | 1192251 | 2.12 / 0.937 | 0.39 / 1.062 | 2.87 / 0.880 | all ok |
| squishy/data.parquet | 1 | 4.68 | 11450687 | 1.17 / 0.994 | 0.89 / 1.019 | 1.33 / 0.994 | all ok |
| squishy/data.sqlite | 1 | 10.44 | 6673226 | 1.34 / 1.017 | 0.52 / 1.252 | 1.46 / 1.004 | all ok |
| squishy/dickens | 1 | 5.16 | 3511333 | 1.14 / 0.997 | 0.54 / 1.147 | 1.26 / 0.996 | all ok |
| squishy/ecoli.fastq | 1 | 6.64 | 3775829 | 1.35 / 0.995 | 0.29 / 1.144 | 1.57 / 0.992 | all ok |
| squishy/engine.wasm | 1 | 0.20 | 341793 | 1.21 / 1.001 | 0.54 / 1.076 | 1.45 / 1.001 | all ok |
| squishy/markup.xml | 1 | 2.25 | 1763074 | 1.32 / 0.974 | 0.47 / 1.095 | 1.59 / 0.966 | all ok |
| squishy/minjs.min.js | 1 | 0.84 | 860753 | 1.29 / 0.994 | 0.50 / 1.086 | 1.45 / 0.993 | all ok |
| squishy/monorepo.tar | 1 | 10.06 | 7523402 | 1.52 / 0.978 | 0.38 / 1.106 | 1.70 / 0.974 | all ok |
| squishy/movie.mp4 | 1 | 3.56 | 12880338 | 1.12 / 1.000 | 1.15 / 1.001 | 1.27 / 1.000 | all ok |
| squishy/photo.jpg | 1 | 1.87 | 6472275 | 1.10 / 1.000 | 1.13 / 1.002 | 1.25 / 1.000 | all ok |
| squishy/symbols.dwarf | 1 | 0.25 | 285697 | 1.29 / 0.998 | 0.34 / 1.077 | 1.48 / 0.996 | all ok |
| squishy/tool.bin | 1 | 15.13 | 15739626 | 1.30 / 0.993 | 0.47 / 1.077 | 1.51 / 0.991 | all ok |
| squishy/winexe.exe | 1 | 0.86 | 1099154 | 1.34 / 1.037 | 0.54 / 1.109 | 1.54 / 1.034 | all ok |
| **TOTAL** (complete members) | | 127.4 | 133324616 | **1.40 / 0.987** | **0.50 / 1.082** | **1.61 / 0.983** | 0 fail |

### Walls, t=4 (`XZIPPY_PAR_THREADS=4` vs 7zz `-mmt=4`), lazippy `1688a75`

| member | t | 7zz wall s | 7zz bytes | wrapper wall× / size× | greedy wall× / size× | priced:0 wall× / size× | decode (7zz t / ours t) |
|---|---|---|---|---|---|---|---|
| silesia/dickens | 4 | 1.39 | 3003336 | 1.45 / 0.999 | 0.77 / 1.140 | 1.58 / 0.998 | all ok |
| silesia/mozilla | 4 | 2.33 | 14089775 | 1.64 / 0.997 | 0.64 / 1.065 | 1.91 / 0.996 | all ok |
| silesia/mr | 4 | 0.60 | 2786752 | 2.07 / 1.000 | 0.89 / 1.077 | 2.35 / 1.002 | all ok |
| silesia/nci | 4 | 1.56 | 2175764 | 1.57 / 0.884 | 0.21 / 1.017 | 2.21 / 0.832 | all ok |
| silesia/ooffice | 4 | 0.56 | 2474689 | 2.69 / 1.000 | 1.55 / 1.061 | 3.07 / 1.000 | all ok |
| silesia/osdb | 4 | 0.66 | 2965455 | 2.12 / 0.991 | 0.85 / 1.077 | 2.38 / 0.989 | all ok |
| silesia/reymont | 4 | 0.96 | 1406384 | 1.95 / 0.990 | 0.56 / 1.205 | 2.19 / 0.988 | all ok |
| silesia/samba | 4 | 1.02 | 4144718 | 1.99 / 0.984 | 0.54 / 1.064 | 2.26 / 0.979 | all ok |
| silesia/sao | 4 | 0.50 | 4455688 | 3.06 / 1.000 | 2.30 / 1.086 | 3.45 / 1.000 | all ok |
| silesia/webster | 4 | 3.62 | 9705755 | 1.41 / 0.977 | 0.51 / 1.097 | 1.54 / 0.973 | all ok |
| silesia/x-ray | 4 | 0.43 | 4498448 | 3.35 / 1.001 | 2.60 / 1.087 | 3.97 / 1.002 | all ok |
| silesia/xml | 4 | 0.33 | 486806 | 2.62 / 0.938 | 0.38 / 1.055 | 2.79 / 0.914 | all ok |
| squishy/access.log | 4 | 0.97 | 2059879 | 2.23 / 0.875 | 0.33 / 1.019 | 2.94 / 0.836 | all ok |
| squishy/aozora.txt | 4 | 1.56 | 2985765 | 1.19 / 0.998 | 0.49 / 1.171 | 1.34 / 0.998 | all ok |
| squishy/armexe.elf | 4 | 0.15 | 438246 | 2.32 / 0.998 | 0.95 / 1.063 | 2.57 / 0.999 | all ok |
| squishy/data.csv | 4 | 1.60 | 2508043 | 2.01 / 0.819 | 0.29 / 1.184 | 2.07 / 0.819 | all ok |
| squishy/data.json | 4 | 0.60 | 1199672 | 1.85 / 0.937 | 0.34 / 1.060 | 2.49 / 0.883 | all ok |
| squishy/data.parquet | 4 | 0.81 | 11520274 | 2.32 / 0.994 | 1.57 / 1.019 | 2.50 / 0.994 | all ok |
| squishy/data.sqlite | 4 | 2.48 | 6750142 | 1.48 / 1.016 | 0.57 / 1.242 | 1.62 / 1.001 | all ok |
| squishy/dickens | 4 | 1.95 | 3546698 | 1.02 / 0.998 | 0.50 / 1.141 | 1.12 / 0.998 | all ok |
| squishy/ecoli.fastq | 4 | 2.04 | 3814850 | 1.37 / 0.993 | 0.31 / 1.132 | 1.59 / 0.992 | all ok |
| squishy/engine.wasm | 4 | 0.10 | 341793 | 2.60 / 1.001 | 1.10 / 1.076 | 3.08 / 1.001 | all ok |
| squishy/markup.xml | 4 | 0.70 | 1774422 | 2.21 / 0.974 | 0.83 / 1.091 | 2.67 / 0.966 | all ok |
| squishy/minjs.min.js | 4 | 0.41 | 860753 | 2.69 / 0.994 | 0.93 / 1.086 | 3.05 / 0.993 | all ok |
| squishy/monorepo.tar | 4 | 2.91 | 7642437 | 1.33 / 0.979 | 0.35 / 1.100 | 1.49 / 0.975 | all ok |
| squishy/movie.mp4 | 4 | 0.43 | 12880599 | 2.99 / 1.000 | 3.10 / 1.001 | 3.40 / 1.000 | all ok |
| squishy/photo.jpg | 4 | 0.23 | 6474968 | 5.68 / 1.000 | 5.79 / 1.001 | 6.32 / 1.000 | all ok |
| squishy/symbols.dwarf | 4 | 0.13 | 285697 | 2.57 / 0.998 | 0.66 / 1.077 | 2.94 / 0.996 | all ok |
| squishy/tool.bin | 4 | 3.26 | 15828683 | 1.57 / 0.993 | 0.56 / 1.075 | 1.82 / 0.991 | all ok |
| squishy/winexe.exe | 4 | 0.35 | 1099154 | 3.37 / 1.037 | 1.24 / 1.109 | 3.85 / 1.034 | all ok |
| **TOTAL** (complete members) | | 34.6 | 134205645 | **1.74 / 0.987** | **0.68 / 1.079** | **1.99 / 0.983** | 0 fail |

### Gates

- **7zz t:** every one of our archives passed (90 at t=1, 90 at t=4).
- **7zippy t:** every one of our archives passed. As before, the one FAIL row
  is our decoder on 7zz's BCJ-filtered `winexe.exe`, because this umbrella
  build has no `bcj`.
- `cargo test --release` passes with the feature off (77) and on (82).
- `clippy -D warnings` is clean with and without the feature, and `fmt` is
  clean.
- The default route still produces the wrapper's bytes
  (`wrapper_backend_is_the_default_route_bytes`, and wrapper rows identical to
  12-06).
- Rows: `study/receipts/recensus-lazippy1688a75-t{1,4}-1m.jsonl`.

---

## 2026-12-06 receipt (lazippy `3074b00`)

**Question.** Can the LZMA2 encode route through lazippy's native encoder (its
greedy hash-chain tier, the one that does not carry the priced tier's cost) and
land at or under 7zz's encode wall at matched settings, so the `lzma-rust2`
wrapper can be retired from production?

**Answer: no, not with lazippy's encoder as it is today. The wrapper stays the
production default.** On the 30-member census, lazippy greedy at its defaults
(nice 96, depth 96) encodes at **0.90× 7zz's wall but writes 16.6% more
bytes**. The fast greedy setting (32/8) runs at 0.16× the wall and writes 23.7%
more. The priced tier keeps ratio parity, but it is 25–50× slower than 7zz on
8 MiB samples. No native tier gets both the wall and the ratio. The greedy tier
also sits behind 7zz's *own fast mode* (`-mx=1`): on dickens, 7zz fast writes
2.80 MB in 0.66 s, and lazippy greedy 96/96 writes 2.95 MB in 1.51 s. So the
greedy route cannot even be offered as a "fast level" without losing to 7zz on
both axes.

What landed instead (no default bytes move):

- `EncodeBackend` + `encode_7z_with_backend`: every backend the crate carries
  (wrapper, native greedy at defaults or at an explicit `nice:depth`, native
  priced) through one named entry point. Native backends fall back to the
  wrapper on error, as the production route already does.
- The `XZIPPY_ENC_BACKEND` run-time knob (`wrapper | greedy | greedy:<nice>:<depth>
  | priced`) for each fragment of `encode_7z` / `encode_7z_with_fragment_queue`.
  It composes with `XZIPPY_PAR_THREADS` and needs no rebuild of the umbrella.
  Unset means the build's default route, byte-identical to before.
- `src/encode/lzma2.rs`: the persistent-state chunk orchestration is now
  parameterised by `NativeParse { Greedy { nice_len, depth } | Priced }`. The
  chunk grammar (0xE0 → 0x80 continuity, 0x01/0x02 passthrough, 0xC0/0xA0 state
  reset after it, 2 MiB / 64 KiB − 26 region budgets) is shared, so both tiers
  decode through the same chunk walk by construction.
- Instruments: `src/bin/enc_wall.rs` (raw-codec walls and ratio per backend,
  round-tripped), `scripts/backend_census.sh` (umbrella walls vs 7zz, median of
  N, `7zz t` + `7zippy t` on every archive), and `scripts/backend_census_report.py`.
- Tests: `src/tests/backends.rs` covers every backend × {64 KiB, 1 MiB} dict ×
  {empty, 1 byte, mixed, 3 MiB zeros (unpacked-ceiling cut), mixed+random+zeros
  (passthrough flips), sequential}. Each case round-trips through our decoder
  and cross-decodes through `lzma_rust2::Lzma2Reader`. There is also a knob
  grammar test, and a pin that the default route equals `Wrapper` bytes.

## Routing: which inputs go where

| build / knob | per-fragment backend |
|---|---|
| default build, knob unset (**production**) | `lzma-rust2` wrapper (preset 6, dict = the 7z props' effective dict) |
| `--features native-lzma2-encode`, knob unset | native priced, wrapper on error |
| `XZIPPY_ENC_BACKEND=greedy[:n:d]` | native greedy, wrapper on error |
| `XZIPPY_ENC_BACKEND=priced` | native priced, wrapper on error |
| `XZIPPY_ENC_BACKEND=wrapper` | wrapper |

The native route has only one rejection: lazippy refuses a dict below 4096
(`StreamingLzmaEncoder::new`). The orchestration clamps the dict up to 4096 and
never trips it. Every 7z props byte resolves to an effective dict of at least
4 KiB, and the chunk props are pinned to lc=3/lp=0/pb=2 (byte 93). No census
input reached the wrapper fallback.

## Reproduction

Box: aarch64 Neoverse-V1 (CPU part 0xd4f), 4 cores, rustc 1.100.1.
7zz = 7-Zip 23.01 arm64 (Ubuntu `7zip` package, `/usr/lib/7zip/7z`). Note this
is not the 25.x the umbrella receipts name. Thread clone of xzippy on this branch,
plus fresh clones of lazippy @ `3074b00` and 7zippy @ `11e6d21`. In that 7zippy
clone, `../lazippier` is a symlink to this checkout.

```sh
# 7zippy clone (not the live checkout): 7zz + corpora
scripts/install_7zz.sh            # already present
make corpora                       # silesia OK; enwik8 fails its pinned sha (skipped, as the census does);
                                   # calgary URL now 404s; squishy staged via corpora/stage_squishy.py
cargo build --release --no-default-features --features "lzma lzma2"   # (cmake absent → no deflate)

# this repo
cargo build --release --bin enc_wall
Z7ZIPPY=<7zippy>/target/release/7zippy THREADS=1 REPS=3 DICT=1m OUT=t1.jsonl scripts/backend_census.sh
Z7ZIPPY=... THREADS=4 REPS=3 ENGINES="wrapper greedy" OUT=t4.jsonl scripts/backend_census.sh
Z7ZIPPY=... THREADS=1 REPS=1 DICT=64k OUT=64k.jsonl scripts/backend_census.sh
scripts/backend_census_report.py t1.jsonl
target/release/enc_wall <8MiB sample> <dict> 3 wrapper greedy greedy:32:8   # raw-codec rows
```

Members: silesia (12) + squishy core (18). Members ≥ 64 MiB are skipped
(`weights.safetensors`), the same cap as the census runner. 7zz's settings are
`a -t7z -m0=lzma2 -md=<dict> -mmt=<t> -mx=5`. Ours run
`7zippy a -mlzma2:<dict>`, with `XZIPPY_ENC_BACKEND=<engine>`, plus
`XZIPPY_PAR_THREADS=4` on the t=4 rows. Rows are committed under
`study/receipts/`.

## Walls: umbrella, t=1, 1 MiB dict (median of 3)

Each cell is `wall / bytes` as a multiple of 7zz on the same member. **TOTAL** sums walls and bytes.

| member | t | 7zz wall s | 7zz bytes | wrapper wall× / size× | greedy wall× / size× | greedy:32:8 wall× / size× | decode (7zz t / ours t) |
|---|---|---|---|---|---|---|---|
| silesia/dickens | 1 | 3.69 | 2973440 | 1.17 / 0.999 | 0.49 / 1.206 | 0.11 / 1.376 | all ok |
| silesia/mozilla | 1 | 10.39 | 13998323 | 1.37 / 0.997 | 1.10 / 1.149 | 0.18 / 1.188 | all ok |
| silesia/mr | 1 | 1.95 | 2776648 | 1.35 / 1.000 | 0.94 / 1.115 | 0.19 / 1.132 | all ok |
| silesia/nci | 1 | 3.71 | 2153190 | 2.39 / 0.883 | 0.47 / 1.152 | 0.13 / 1.305 | all ok |
| silesia/ooffice | 1 | 1.56 | 2463005 | 1.22 / 1.000 | 1.01 / 1.154 | 0.19 / 1.191 | all ok |
| silesia/osdb | 1 | 2.28 | 2940039 | 1.37 / 0.991 | 1.05 / 1.119 | 0.16 / 1.215 | all ok |
| silesia/reymont | 1 | 2.16 | 1392667 | 1.26 / 0.989 | 0.46 / 1.297 | 0.10 / 1.464 | all ok |
| silesia/samba | 1 | 3.41 | 4112069 | 1.52 / 0.984 | 0.89 / 1.151 | 0.17 / 1.254 | all ok |
| silesia/sao | 1 | 1.88 | 4438258 | 1.21 / 1.000 | 1.69 / 1.091 | 0.25 / 1.106 | all ok |
| silesia/webster | 1 | 10.64 | 9592266 | 1.44 / 0.976 | 0.61 / 1.180 | 0.13 / 1.337 | all ok |
| silesia/x-ray | 1 | 1.96 | 4493718 | 1.18 / 1.001 | 1.50 / 1.113 | 0.31 / 1.135 | all ok |
| silesia/xml | 1 | 0.59 | 484327 | 1.88 / 0.937 | 0.56 / 1.130 | 0.16 / 1.437 | all ok |
| squishy/access.log | 1 | 2.36 | 2035281 | 2.81 / 0.873 | 0.71 / 1.071 | 0.16 / 1.303 | all ok |
| squishy/aozora.txt | 1 | 4.16 | 2953550 | 1.15 / 0.998 | 0.50 / 1.233 | 0.11 / 1.421 | all ok |
| squishy/armexe.elf | 1 | 0.21 | 438246 | 1.31 / 0.998 | 1.31 / 1.152 | 0.27 / 1.198 | all ok |
| squishy/data.csv | 1 | 5.34 | 2510151 | 1.86 / 0.813 | 0.38 / 1.322 | 0.10 / 1.336 | all ok |
| squishy/data.json | 1 | 1.62 | 1192251 | 2.22 / 0.937 | 0.67 / 1.198 | 0.14 / 1.284 | all ok |
| squishy/data.parquet | 1 | 3.66 | 11450687 | 1.27 / 0.994 | 2.18 / 1.081 | 0.35 / 1.208 | all ok |
| squishy/data.sqlite | 1 | 9.31 | 6673226 | 1.39 / 1.017 | 1.10 / 1.773 | 0.17 / 1.713 | all ok |
| squishy/dickens | 1 | 4.43 | 3511333 | 1.14 / 0.997 | 0.49 / 1.208 | 0.11 / 1.376 | all ok |
| squishy/ecoli.fastq | 1 | 5.81 | 3775829 | 1.40 / 0.995 | 0.32 / 1.183 | 0.10 / 1.235 | all ok |
| squishy/engine.wasm | 1 | 0.18 | 341793 | 1.22 / 1.001 | 0.99 / 1.133 | 0.23 / 1.151 | all ok |
| squishy/markup.xml | 1 | 2.04 | 1763074 | 1.30 / 0.974 | 0.59 / 1.149 | 0.12 / 1.293 | all ok |
| squishy/minjs.min.js | 1 | 0.72 | 860753 | 1.42 / 0.994 | 0.73 / 1.186 | 0.17 / 1.271 | all ok |
| squishy/monorepo.tar | 1 | 9.03 | 7523402 | 1.57 / 0.978 | 0.54 / 1.174 | 0.13 / 1.349 | all ok |
| squishy/movie.mp4 | 1 | 2.88 | 12880338 | 1.14 / 1.000 | 2.89 / 1.002 | 0.38 / 1.002 | all ok |
| squishy/photo.jpg | 1 | 1.45 | 6472275 | 1.11 / 1.000 | 2.87 / 1.003 | 0.39 / 1.003 | all ok |
| squishy/symbols.dwarf | 1 | 0.23 | 285697 | 1.32 / 0.998 | 0.85 / 1.197 | 0.18 / 1.170 | all ok |
| squishy/tool.bin | 1 | 12.88 | 15739626 | 1.39 / 0.993 | 0.99 / 1.176 | 0.17 / 1.208 | all ok |
| squishy/winexe.exe | 1 | 0.79 | 1099154 | 1.30 / 1.037 | 1.06 / 1.233 | 0.19 / 1.255 | all ok |
| **TOTAL** (complete members) | | 111.4 | 133324616 | **1.46 / 0.987** | **0.90 / 1.166** | **0.16 / 1.237** | 0 fail |

## Walls: umbrella, t=4 (chunk fan-out `XZIPPY_PAR_THREADS=4` vs 7zz `-mmt=4`), 1 MiB dict

| member | t | 7zz wall s | 7zz bytes | wrapper wall× / size× | greedy wall× / size× | decode (7zz t / ours t) |
|---|---|---|---|---|---|---|
| silesia/dickens | 4 | 1.13 | 3003336 | 1.57 / 0.999 | 0.65 / 1.197 | all ok |
| silesia/mozilla | 4 | 2.25 | 14089775 | 1.63 / 0.997 | 1.40 / 1.144 | all ok |
| silesia/mr | 4 | 0.51 | 2786752 | 2.20 / 1.000 | 1.56 / 1.110 | all ok |
| silesia/nci | 4 | 1.52 | 2175764 | 1.57 / 0.884 | 0.31 / 1.152 | all ok |
| silesia/ooffice | 4 | 0.42 | 2474689 | 3.03 / 1.000 | 2.63 / 1.150 | all ok |
| silesia/osdb | 4 | 0.58 | 2965455 | 2.22 / 0.991 | 1.75 / 1.112 | all ok |
| silesia/reymont | 4 | 0.84 | 1406384 | 2.01 / 0.990 | 0.71 / 1.287 | all ok |
| silesia/samba | 4 | 0.94 | 4144718 | 1.97 / 0.984 | 1.25 / 1.146 | all ok |
| silesia/sao | 4 | 0.44 | 4455688 | 2.90 / 1.000 | 4.12 / 1.087 | all ok |
| silesia/webster | 4 | 2.96 | 9705755 | 1.56 / 0.977 | 0.65 / 1.170 | all ok |
| silesia/x-ray | 4 | 0.36 | 4498448 | 3.37 / 1.001 | 4.23 / 1.112 | all ok |
| silesia/xml | 4 | 0.33 | 486806 | 2.62 / 0.938 | 0.67 / 1.126 | all ok |
| squishy/access.log | 4 | 0.93 | 2059879 | 2.27 / 0.875 | 0.60 / 1.068 | all ok |
| squishy/aozora.txt | 4 | 1.45 | 2985765 | 1.22 / 0.998 | 0.52 / 1.224 | all ok |
| squishy/armexe.elf | 4 | 0.11 | 438246 | 2.58 / 0.998 | 2.46 / 1.152 | all ok |
| squishy/data.csv | 4 | 1.54 | 2508043 | 2.04 / 0.819 | 0.42 / 1.322 | all ok |
| squishy/data.json | 4 | 0.59 | 1199672 | 1.84 / 0.937 | 0.56 / 1.195 | all ok |
| squishy/data.parquet | 4 | 0.79 | 11520274 | 2.12 / 0.994 | 3.36 / 1.078 | all ok |
| squishy/data.sqlite | 4 | 2.35 | 6750142 | 1.48 / 1.016 | 1.16 / 1.750 | all ok |
| squishy/dickens | 4 | 1.54 | 3546698 | 1.15 / 0.998 | 0.48 / 1.198 | all ok |
| squishy/ecoli.fastq | 4 | 1.74 | 3814850 | 1.48 / 0.993 | 0.35 / 1.171 | all ok |
| squishy/engine.wasm | 4 | 0.10 | 341793 | 2.38 / 1.001 | 1.86 / 1.133 | all ok |
| squishy/markup.xml | 4 | 0.62 | 1774422 | 2.24 / 0.974 | 0.99 / 1.143 | all ok |
| squishy/minjs.min.js | 4 | 0.36 | 860753 | 2.75 / 0.994 | 1.48 / 1.186 | all ok |
| squishy/monorepo.tar | 4 | 2.55 | 7642437 | 1.42 / 0.979 | 0.51 / 1.162 | all ok |
| squishy/movie.mp4 | 4 | 0.43 | 12880599 | 2.63 / 1.000 | 6.37 / 1.002 | all ok |
| squishy/photo.jpg | 4 | 0.23 | 6474968 | 4.86 / 1.000 | 11.65 / 1.003 | all ok |
| squishy/symbols.dwarf | 4 | 0.13 | 285697 | 2.44 / 0.998 | 1.57 / 1.197 | all ok |
| squishy/tool.bin | 4 | 3.01 | 15828683 | 1.62 / 0.993 | 1.16 / 1.171 | all ok |
| squishy/winexe.exe | 4 | 0.32 | 1099154 | 3.36 / 1.037 | 2.67 / 1.233 | all ok |
| **TOTAL** (complete members) | | 31.1 | 134205645 | **1.79 / 0.987** | **1.17 / 1.161** | 0 fail |

Summary of the totals:

| engine | t=1 wall × 7zz | t=1 bytes × 7zz | t=4 wall × 7zz(mmt=4) | t=4 bytes × 7zz |
|---|---|---|---|---|
| wrapper (production) | **1.46** | **0.987** | 1.79 | 0.987 |
| native greedy 96/96 | 0.90 | 1.166 | 1.17 | 1.161 |
| native greedy 32/8 | 0.16 | 1.237 | – | – |
| 7zz (reference) | 1.00 (111.4 s) | 1.00 (133.3 MB) | 1.00 (31.1 s) | 1.00 |

The wrapper at 1.46× is a little above the umbrella's v19/v20 band
(1.3–1.4×). The rows were measured on 7-Zip 23.01, and the wrapper's preset-6
parse writes 1.3% *fewer* bytes than 7zz `-mx=5`. That is most visible on the
text and log members (nci 0.883, data.csv 0.813, access.log 0.873), and those
are also the members where its wall is worst (1.9–2.8×). With the
fan-out the wrapper at t=4 runs at 0.50× of 7zz's **t=1** wall, but 7zz's own
`-mmt=4` block split scales better (3.6× vs our 2.9×), so the matched-thread
row still reads 1.79×.

## Raw-codec walls (enc_wall, 8 MiB heads of silesia members, median of 3; priced N=1)

No container overheads. `7zz` here means the same 8 MiB file through `7zz a`.

| sample | dict | wrapper s / B | greedy 96/96 s / B | greedy 32/8 s / B | priced s / B | 7zz -mx5 s / B | 7zz -mx1 s / B |
|---|---|---|---|---|---|---|---|
| dickens | 1m | 3.60 / 2,440,849 | 1.51 / 2,945,174 | 0.33 / 3,357,360 | 76.0 / 2,486,246 | 3.10 / 2,442,702 | 0.66 / 2,797,916 |
| mozilla | 1m | 2.00 / 4,270,439 | 3.09 / 4,488,308 | 0.46 / 4,631,203 | 62.0 / 4,269,609 | 1.45 / 4,278,645 | 0.67 / 4,375,261 |
| samba | 1m | 1.91 / 2,384,603 | 1.66 / 2,612,923 | 0.29 / 2,881,202 | 50.5 / 2,386,364 | 1.29 / 2,397,437 | 0.37 / 2,520,791 |
| dickens | 8m | 5.26 / 2,339,999 | 1.47 / 2,942,171 | 0.33 / 3,357,362 | 128.8 / 2,459,666 | 4.62 / 2,341,642 | – |
| mozilla | 8m | 2.31 / 4,250,970 | 3.08 / 4,488,308 | 0.46 / 4,631,203 | 90.5 / 4,256,674 | 1.81 / 4,259,682 | – |
| samba | 8m | 2.36 / 2,233,819 | 1.66 / 2,612,746 | 0.29 / 2,881,202 | 78.3 / 2,319,523 | 1.61 / 2,248,640 | – |

Our decoder round-tripped every row (`enc_wall` asserts it). Greedy output
barely moves from 1m to 8m (2,945,174 → 2,942,171). Its match finder never
reaches the wider window, which points at the finder's tables.

## Where the native gap sits (a lazippy-side lever, measured, not landed)

`lazippy/src/enc/mf.rs` hashes 4-byte prefixes into **`HASH_BITS = 11`
(2,048 head slots)**. Over a 1 MiB window that puts about 500 unrelated
positions on each chain, so the depth budget is spent on collisions. This was a
diagnostic only: I raised it to 18 in a scratch build of the lazippy clone,
then reverted it. **Nothing was committed to lazippy.**

| sample (1m dict) | tier | HASH_BITS=11 (today) | HASH_BITS=18 |
|---|---|---|---|
| dickens 8 MiB | greedy 96/96 | 1.51 s / 2,945,174 | 1.64 s / 2,797,832 (−5.0% B) |
| dickens 8 MiB | greedy 32/8 | 0.33 s / 3,357,360 | 0.35 s / 3,044,596 (−9.3% B) |
| mozilla 8 MiB | greedy 96/96 | 3.06 s / 4,488,274 | 0.90 s / 4,444,115 (3.4× faster) |
| dickens 2 MiB | priced | 14.79 s / 626,225 | 6.47 s / 622,940 (2.3× faster) |
| mozilla 2 MiB | priced | 14.56 s / 1,589,988 | 0.85 s / 1,589,931 (17× faster) |

Even at 18 bits, greedy stays 10–15% behind 7zz `-mx=5` on text (a greedy
parse vs BT4 + optimal parse). Priced on text is still about 8× the wrapper
(6.47 s vs 0.76 s on 2 MiB of dickens). So the order of the next levers,
all in lazippy:

1. A bigger 4-byte hash (and probably a hash-prefix check before the compare).
   This is cheap, it helps both tiers, and the priced tier gains the most.
2. A lazy or 1-step-lookahead greedy, or a BT4 finder, to close the greedy
   ratio gap toward 7zz's fast and normal modes.
3. Once (1) is in, profile the priced tier's text path. `perf` is not usable on
   this box (`perf_event_paranoid=4`, kernel tools missing), so I named no hot
   spot.

When lazippy moves, re-run the same receipt. `XZIPPY_ENC_BACKEND` makes that a
run-time A/B, with no xzippy change and no umbrella rebuild beyond the lazippy
bump. Flip the default when a native row lands at or under 7zz on **both** wall
and bytes in the TOTAL row.

## Decode equivalence

- **7zz t:** every archive from every engine at 1m (t=1 and t=4) and 64k passed
  (90 + 60 + 90 of our archives, 0 FAIL).
- **7zippy t** (our decoder): every one of our archives passed. The only `FAIL`
  row in the JSONL is `7zippy t` on **7zz's** `winexe.exe` archive. 7zz
  auto-applies `BCJ` to PE files (`Method = BCJ LZMA2:20`), and the umbrella was
  built without the `bcj` feature (no cmake on this box, so only `lzma lzma2`
  were built). That is not an LZMA2 decode issue.
- **64 KiB dict pass** (t=1, N=1, round-trip check rather than a wall
  benchmark): totals vs 7zz were wrapper 1.63 / 0.991, greedy 0.59 / 1.107,
  greedy 32/8 0.25 / 1.147. 0 FAIL.
- The cross-decode through `lzma_rust2::Lzma2Reader` is in
  `src/tests/backends.rs`.
- The chunk-layer decode API and `src/decode/` are untouched by this change, so
  `fuzz_lzma2_chunks` (7zippy `fuzz/`) drives the same code as before. I did not
  re-run it here: `cargo fuzz` is not installed on this box.
