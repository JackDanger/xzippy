# xzippy STATUS

**Current focus:** Phase 2 decode landed: xzippy-owned native LZMA2 chunk decoding
over the sibling lazippy crate's `RangeDecoder`/`Dict`. Encode ships two paths: the
lzma-rust2 wrapper (production default) and a native priced-parse encoder behind the
`native-lzma2-encode` feature (experimental: census-shape ratio 0.9799x vs 7zz, ~9x
encode wall — retained until the priced-tier wall cost comes down).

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
| decode bench | ✅ (2 MiB mixed: native 104.25 MiB/s vs wrapper 101.76 MiB/s) |
| encode bench | ✅ |
| chunk-parallel encode (prototype, `perf/par-encode`) | ✅ prototype (`XZIPPY_PAR_THREADS`/`XZIPPY_PAR_CHUNK` knobs; census bundle 4-CPU wall +24% vs our own route at +0.21% bundle ratio, `NOTES.md`) |
| fuzz | ⬜ |

**Encode backend (default):** `lzma-rust2 v0.16` (`Lzma2Writer`).
**Encode (experimental):** `native-lzma2-encode` feature wires `encode_7z` to the native
priced-parse route (lazippy `StreamingLzmaEncoder::with_optimal_parse`), one chunk per
folder.
**Encode (parallel prototype):** `XZIPPY_PAR_THREADS` engages the chunk-parallel framing
in `src/encode/par.rs` — fragments split at `XZIPPY_PAR_CHUNK` (default `max(4 MiB,
2 x dict)`), encoded concurrently through the per-chunk path `encode_7z` owns, spliced
into one LZMA2 stream (fragment = fresh writer = `0xE0`/`0x01` dict-reset head, the
trailing `0x00` stripped, one final `0x00`). Knob off = byte-identical to the legacy
route (pinned). Receipts: `NOTES.md` (census bundle t=4 gain +24% at 3 MiB chunks,
ratio +0.21% bundle); the census flip decision rides a 7zippy-side runner change.
**Decode:** xzippy-owned LZMA2 chunk orchestration in `src/decode/` — control-byte walk
(big-endian unpacked/compressed size fields), uncompressed-chunk passthrough, and
dict/state reset semantics — driving lazippy's public `RangeDecoder` and `Dict` through
the chunk-local LZMA engine in `src/decode/engine.rs`.

Symbols: ⬜ not started, 🟡 in progress, ✅ done, ❌ blocked.
