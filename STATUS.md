# xzippy STATUS

**Current focus:** Phase 2 decode landed: xzippy-owned native LZMA2 chunk decoding
over the sibling lazippy crate's `RangeDecoder`/`Dict`. Encode still wraps lzma-rust2.

| Piece | Status |
|---|---|
| props byte decode | ✅ |
| encoder (wrapper) | ✅ (lzma-rust2 backend) |
| decoder (native) | ✅ (chunk walk + LZMA engine on lazippy `RangeDecoder`/`Dict`) |
| decoder (wrapper) | ⬜ (retired from the decode path; lzma-rust2 remains encode-only) |
| round-trip tests | ✅ |
| oracle (round-trip vs 7zz) | ✅ (via 7zippy layer5_cross) |
| streaming | ⬜ |
| multi-chunk decode support | ✅ (state/dict resets + uncompressed-chunk passthrough) |
| decode bench | ✅ (2 MiB mixed: native 104.25 MiB/s vs wrapper 101.76 MiB/s) |
| encode bench | ✅ |
| fuzz | ⬜ |

**Encode backend:** `lzma-rust2 v0.16` (`Lzma2Writer`).
**Decode:** xzippy-owned LZMA2 chunk orchestration in `src/decode/` — control-byte walk
(big-endian unpacked/compressed size fields), uncompressed-chunk passthrough, and
dict/state reset semantics — driving lazippy's public `RangeDecoder` and `Dict` through
the chunk-local LZMA engine in `src/decode/engine.rs`.

Symbols: ⬜ not started, 🟡 in progress, ✅ done, ❌ blocked.
