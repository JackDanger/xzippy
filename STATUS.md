# xzippy STATUS

**Current focus:** Phase 2 decode landed: xzippy-owned native LZMA2 chunk decoding
over the sibling lazippy crate's `RangeDecoder`/`Dict`. Encode ships two paths: the
lzma-rust2 wrapper (production default; 0.987x sizes at 1.39-1.74x wall across the
1m/8m × t1/t4 census cells) and a native priced lane (`XZIPPY_ENC_BACKEND=priced:0`
/ the `native-lzma2-encode` feature): lazippy#23's fused parser puts it at 0.983x
sizes at 1.41x census wall (0.980x / 1.37x at the 8m dict) — ratio parity reached
wall-parity with the wrapper, still not the at-or-under-7zz both-axes flip.

| Piece | Status |
|---|---|
| props byte decode | ✅ |
| encoder (wrapper, production default) | ✅ (lzma-rust2 backend) |
| encoder (native, feature `native-lzma2-encode`) | ✅ experimental (lazippy priced-parse route; census-shape ratio 0.9799x vs 7zz, ~9x encode wall) |
| decoder (native) | ✅ (chunk walk + LZMA engine on lazippy `RangeDecoder`/`Dict`) |
| decoder (wrapper) | ⬜ (retired from the decode path; lzma-rust2 remains encode-only) |
| round-trip tests | ✅ |
| oracle (round-trip vs 7zz) | ✅ (via 7zippy layer5_cross) |
| streaming | ⬜ |
| multi-chunk decode support | ✅ (state/dict resets + uncompressed-chunk passthrough) |
| decode bench | ✅ (2 MiB mixed: native 147.63 MiB/s vs lzma-rust2 125.35 MiB/s, this box, post fan-out) |
| decode fan-out walks (lazippy public API) | ✅ (raw LZMA2 1.120× geomean vs pre-adoption, `7zippy t` lzma2 1.127×: 1.42× → 1.26× of 7zz; `study/decode-fanout-adoption.md`) |
| encode bench | ✅ |
| chunk-parallel encode (prototype, `perf/par-encode`) | ✅ prototype (`XZIPPY_PAR_THREADS`/`XZIPPY_PAR_CHUNK` knobs; census bundle 4-CPU wall +24% vs our own route at +0.21% bundle ratio, `NOTES.md`) |
| fragmented work queue (`perf/frag-queue`) | ✅ (`encode_7z_with_fragment_queue`: one queue over the whole call's file set, knob threads = queue workers; census-bundle A/B vs the #58-era coordinator: 4-CPU wall +57–59%, 2-CPU +33%, knob=1 within ±5%, archives byte-identical; `NOTES.md`) |
| encode backend selector (`EncodeBackend`, `XZIPPY_ENC_BACKEND`) | ✅ (wrapper / native greedy[:nice:depth] / native priced, run-time A/B; default bytes unchanged) |
| native encode as production | ❌ not flipped — re-census vs lazippy `824729a` (lazippy#23, the fused priced parser; 30 members, medians of 3): 1m t1 priced:0 1.41× 7zz wall / 0.983× bytes, wrapper 1.39× / 0.987×, greedy 0.58× / 1.082×; 1m t4 1.77 / 0.983; 8m t1 priced 1.37× / 0.980×, wrapper 1.34× / 0.985×; 8m t4 priced 1.56 / 0.985. No native row at-or-under 7zz on both axes in a TOTAL row (`study/native-priced-rewrite-census.md`) |
| decode output-backed window | ✅ (`src/decode/window.rs`: decode straight into the output; raw LZMA2 1.073× geomean, `7zippy t` 1.102× → 1.15× of 7zz; ring kept as `decode_7z_ring_window` A/B; `study/decode-output-window.md`) |
| confidence audit vs the vendor floor | ✅ (`study/confidence-audit-xzippy.md`; xz 5.6.x vendored as `external/xz` + the 7-Zip encoder behind `ffi-anchor`: decode ours-under 7-Zip C 0.772× / xz 0.766×, tie-within-noise with the arm64 asm 1.007×; encode wall WE-ARE-SLOWER at matched settings with bytes ours-under 0.99×, mechanisms dispositioned) |
| decode-fanout empty row (overseer crank 2) | ✅ NO-GO receipted (`study/decode-fanout.md`: the census recipe streams carry exactly ONE dict-reset group each — 15×`0xE0-FF` + 1×`0x01` heads, 726/731 LZMA chunks are `0x80-9F` state-cont, sequential in the format — so the reset-group fan-out width is 1 and the scheduling ceiling is 1.00x; walls on the same 16 streams: ours one worker geomean 0.807/0.801 of `7zz -mmt=1` (two windows), `7zz -mmt=2/4` does not scale a single-block `.xz` (t4/t1 0.969–1.034), while writer-split multi-block archives DO scale (2.8–2.9× at t4: the container-chunk lever is a write-shape lever); prototype not built, production path untouched) |
| fuzz | ⬜ |

**Encode backend (default):** `lzma-rust2 v0.16` (`Lzma2Writer`).
**Encode (experimental):** `native-lzma2-encode` feature wires `encode_7z` to the native
priced-parse route (lazippy `StreamingLzmaEncoder::with_optimal_parse`), one chunk per
folder.
**Encode (backend split, `study/native-greedy-encode.md`):** `XZIPPY_ENC_BACKEND=wrapper|greedy|greedy:<nice>:<depth>|priced|priced:<depth>`
routes every fragment through the named backend (composes with `XZIPPY_PAR_THREADS`);
`encode_7z_with_backend` is the explicit API. 30-member census receipt (aarch64, 7zz 23.01, 1m, t=1):
wrapper 1.46× wall / 0.987× bytes, native greedy 0.90× / 1.166×, greedy 32/8 0.16× / 1.237×;
no native tier wins both axes, so the wrapper stays the production default. Named lever:
lazippy `mf.rs` `HASH_BITS = 11` (2,048 head slots), since fixed by lazippy#20. Re-census 2026-12-07: lazy greedy 0.50× / 1.082×, priced:0 1.61× / 0.983× → still not flipped; the tail-flip chunk-label bug it surfaced is fixed (see the study). Re-census 2026-12-08 on the landed lazippy#23 parser rewrite (fused per-position pass + flat length-price rows, byte-identical): priced:0 1.41× / 0.983× — the census wall of the 12-07's 1.61× now ties the wrapper's (1.39×), at 0.4% fewer bytes; `study/native-priced-rewrite-census.md` carries the 1m/8m × t1/t4 cells and the not-flipped verdict.
**Encode (parallel prototype):** `XZIPPY_PAR_THREADS` engages the chunk-parallel framing
in `src/encode/par.rs` — fragments split at `XZIPPY_PAR_CHUNK` (default `max(4 MiB,
2 x dict)`), encoded concurrently through the per-chunk path `encode_7z` owns, spliced
into one LZMA2 stream (fragment = fresh writer = `0xE0`/`0x01` dict-reset head, the
trailing `0x00` stripped, one final `0x00`). Knob off = byte-identical to the legacy
route (pinned). Receipts: `NOTES.md` (census bundle t=4 gain +24% at 3 MiB chunks,
ratio +0.21% bundle); the census flip decision rides a 7zippy-side runner change.
**Encode (fragment queue):** `encode_7z_with_fragment_queue` batches a whole file
set through ONE index-addressed queue (`par::encode_batch_parallel`); the 7zippy
CLI's LZMA2 coder rides it when `XZIPPY_PAR_THREADS` is engaged (> 1), replacing
the #58-era `ceil(cpus/par)` file-job fan-out with the knob's worker count. The
single-file route delegates to the queue core (`min(threads, fragments)` workers),
so its bytes stay pinned; census-bundle A/B: 4-CPU wall +57–59%, 2-CPU +33%,
knob=1 within ±5%, archives byte-identical per run.
**Decode:** output-backed window (`src/decode/window.rs`, lazippy#21's shape): the decode destination is the dictionary's backing store, every byte written once; lazippy's ring `Dict` stays only as the `decode_7z_ring_window` reference/A-B arm. xzippy-owned LZMA2 chunk orchestration in `src/decode/` — control-byte walk
(big-endian unpacked/compressed size fields), uncompressed-chunk passthrough, and
dict/state reset semantics — driving lazippy's public `RangeDecoder` and `Dict` through
the chunk-local LZMA engine in `src/decode/engine.rs`. Its tree walks are lazippy's
public child fan-out walks (`decode_literal_fanout` & co.) over padded tables, on a
frame-local coder; the pre-adoption per-bit walks stay as the doc-hidden
`decode_7z_single_bit_chain` (differential reference + A/B only).

Symbols: ⬜ not started, 🟡 in progress, ✅ done, ❌ blocked.
