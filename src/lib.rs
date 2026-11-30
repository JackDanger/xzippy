//! xzippy — Pure-Rust `.xz` format (LZMA2). Drop-in for xz/unxz/xzcat. Part of the 7zippy umbrella.
//!
//! LZMA2 extends LZMA with multi-chunk streaming and optional uncompressed chunk passthrough.
//! The 7z codec method ID is `[0x21]` with a 1-byte properties blob encoding the dictionary size.
//!
//! ## Properties byte
//!
//! 7z stores a single properties byte `b` for LZMA2:
//!
//! - `b == 40` → `dict_size = 0xFFFF_FFFF`
//! - `b < 40` → `dict_size = (2 | (b & 1)) << ((b >> 1) + 11)`
//!
//! ## Phase 1 vs Phase 2
//!
//! Decode and the 7z-facing encode both run xzippy's own native paths
//! (Phase 2): decode on the sibling `lazippy` crate's LZMA2 chunk decoder,
//! encode on `lazippy::enc`'s LZMA1 encoder composed into LZMA2 chunks. The
//! Phase-1 `lzma-rust2` wrapper remains wired behind the encode path only,
//! as the unsupported-input fallback.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod decode;
pub mod encode;
pub mod error;

#[cfg(test)]
mod tests;
