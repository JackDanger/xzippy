//! The chunk engine's LZ window: where decoded bytes go and where matches
//! read from. Two shapes, byte-identical by contract (gated by
//! `src/tests/window_shapes.rs`), mirroring lazippy's own pair
//! (lazippy#21, `src/decode/dict.rs`) — lazippy keeps its `Window` trait
//! crate-internal, so xzippy owns this copy over lazippy's public `Dict`:
//!
//! - [`RingWindow`] — lazippy's fixed ring [`Dict`] plus the output it
//!   flushes to: every byte is written twice (ring, then output), and the
//!   ring is a dictionary-sized allocation. Kept as the differential
//!   reference and the A/B arm (`decode_7z_ring_window`).
//! - [`FlatWindow`] — the output *is* the dictionary's backing store: a
//!   match reads `out[len - 1 - dist]` and copies inside `out`, every byte
//!   is written once. Valid whenever the whole output stays in memory,
//!   which is every decode entry point of this crate ([`super::decode_7z`]
//!   returns the full `Vec`), so it is the production shape.
//!
//! Byte-identity argument (the differential test checks it on every input
//! class): `base` is the output offset of the last LZMA2 dictionary reset
//! (`0x01` / `0xE0..`), `size` the dictionary size, and the readable window
//! is `min(len - base, size)` — exactly the ring's `full`. So distance
//! validation (`dist >= full` errors, same message), the zero reads before
//! the window's first byte, and every copied byte agree. Reads at
//! `dist >= size`, where the ring would alias, are unreachable: every
//! distance the engine reads through (`reps[0]` for matched literals) was
//! validated by a `repeat` first, and state resets zero the reps.

use lazippy::decode::dict::Dict;
use lazippy::error::{LazippyError, LazippyResult};

/// Spare output capacity the output-backed window keeps at every symbol
/// boundary: one LZMA symbol writes at most 273 bytes (`MATCH_LEN_MAX`),
/// plus a 16-byte block over-copy for short matches.
pub(crate) const SYMBOL_ROOM: usize = 273 + 16;

/// The engine's view of the window (see the module docs).
pub(crate) trait Window {
    /// The byte `dist` back (`0` = the last byte); `0` before the window's
    /// first byte, exactly as [`Dict::get_byte`].
    fn get_byte(&self, dist: usize) -> u8;
    /// Append one literal.
    fn push_literal(&mut self, byte: u8);
    /// Append a `len`-byte match from `dist` back; errors exactly when
    /// [`Dict::repeat`] does (`dist >= min(bytes since reset, size)`).
    fn repeat(&mut self, dist: usize, len: usize) -> LazippyResult<()>;
    /// Bytes of output produced so far.
    fn out_len(&self) -> usize;
    /// Called at every symbol boundary, before the symbol's writes. The
    /// output-backed window's unchecked writes rely on it: every caller of
    /// `push_literal` / `repeat` must open the symbol with this.
    #[inline(always)]
    fn ensure_room(&mut self) {}
    /// LZMA2 dictionary reset: the window restarts empty here.
    fn reset_dict(&mut self);
    /// Append raw bytes (an LZMA2 uncompressed chunk).
    fn copy_slice(&mut self, bytes: &[u8]);
}

/// lazippy's ring [`Dict`] and its output, as a [`Window`].
pub(crate) struct RingWindow<'a> {
    dict: Dict,
    dict_len: usize,
    out: &'a mut Vec<u8>,
}

impl<'a> RingWindow<'a> {
    pub(crate) fn new(out: &'a mut Vec<u8>, dict_len: usize) -> Self {
        Self {
            dict: Dict::new(dict_len),
            dict_len,
            out,
        }
    }
}

impl Window for RingWindow<'_> {
    #[inline(always)]
    fn get_byte(&self, dist: usize) -> u8 {
        self.dict.get_byte(dist)
    }
    #[inline(always)]
    fn push_literal(&mut self, byte: u8) {
        self.dict.push_literal(byte, self.out);
    }
    #[inline(always)]
    fn repeat(&mut self, dist: usize, len: usize) -> LazippyResult<()> {
        self.dict.repeat(dist, len, self.out)
    }
    #[inline(always)]
    fn out_len(&self) -> usize {
        self.out.len()
    }
    fn reset_dict(&mut self) {
        self.dict = Dict::new(self.dict_len);
    }
    fn copy_slice(&mut self, bytes: &[u8]) {
        self.dict.copy_slice(bytes, self.out);
    }
}

/// Output-backed window: the decoded output is the dictionary.
pub(crate) struct FlatWindow<'a> {
    out: &'a mut Vec<u8>,
    base: usize,
    size: usize,
}

impl<'a> FlatWindow<'a> {
    /// A fresh window of dictionary size `size` starting at `out`'s end.
    pub(crate) fn new(out: &'a mut Vec<u8>, size: usize) -> Self {
        let base = out.len();
        Self { out, base, size }
    }

    #[inline(always)]
    fn full(&self) -> usize {
        (self.out.len() - self.base).min(self.size)
    }

    /// The overlapping (`dist + 1 < len`) match: source bytes are produced
    /// by the copy itself (LZ77 RLE semantics), so it runs forward byte by
    /// byte — into reserved capacity (`ensure_room`).
    #[inline(always)]
    fn repeat_overlap(&mut self, dist: usize, len: usize) {
        let n = self.out.len();
        debug_assert!(self.out.capacity() - n >= len);
        // Safety: `ensure_room` reserved `SYMBOL_ROOM >= len` bytes past
        // `n`; every read at `i - dist - 1` is below
        // `i`, i.e. initialized — by the validated `dist < n - base`, or by
        // this loop's earlier iterations.
        unsafe {
            let p = self.out.as_mut_ptr();
            for i in n..n + len {
                *p.add(i) = *p.add(i - dist - 1);
            }
            self.out.set_len(n + len);
        }
    }

    #[cold]
    #[inline(never)]
    fn grow(&mut self) {
        self.out.reserve(SYMBOL_ROOM.max(self.out.len() / 2));
    }

    #[cold]
    #[inline(never)]
    fn distance_error(dist: usize, full: usize) -> LazippyError {
        // The same message lazippy's `Dict::repeat` produces, so both
        // window shapes surface byte-identical errors.
        LazippyError::range_coder(format!("distance {dist} exceeds available window ({full})"))
    }
}

impl Window for FlatWindow<'_> {
    #[inline(always)]
    fn get_byte(&self, dist: usize) -> u8 {
        let len = self.out.len();
        if dist < len - self.base {
            self.out[len - 1 - dist]
        } else {
            0
        }
    }

    #[inline(always)]
    fn push_literal(&mut self, byte: u8) {
        let n = self.out.len();
        debug_assert!(n < self.out.capacity());
        // Safety: the engine opens every symbol with `ensure_room`
        // (`SYMBOL_ROOM` spare bytes) and a literal writes one byte.
        unsafe {
            *self.out.as_mut_ptr().add(n) = byte;
            self.out.set_len(n + 1);
        }
    }

    #[inline(always)]
    fn repeat(&mut self, dist: usize, len: usize) -> LazippyResult<()> {
        let full = self.full();
        if dist >= full {
            return Err(Self::distance_error(dist, full));
        }
        let n = self.out.len();
        // The engine opens every symbol with `ensure_room`: `SYMBOL_ROOM`
        // (273 + 16) spare bytes cover one match (len <= 273) plus the
        // 16-byte block over-copy.
        debug_assert!(self.out.capacity() - n >= SYMBOL_ROOM && len <= 273);
        if len <= dist + 1 {
            // Safety: source `[n - dist - 1, n - dist - 1 + len)` is
            // initialized and ends at or before `n` (len <= dist + 1); the
            // destination is reserved capacity (`ensure_room`).
            // The 16-byte block form reads `[s, s + 16)` only when
            // `dist >= 15` (so the read stays below `n`) and writes at most
            // 16 bytes past `n`; bytes past `n + len` stay outside the
            // vector's length and are overwritten by later writes.
            unsafe {
                let p = self.out.as_mut_ptr();
                let src = p.add(n - dist - 1);
                let dst = p.add(n);
                if len <= 16 && dist >= 15 {
                    core::ptr::copy_nonoverlapping(src, dst, 16);
                } else {
                    core::ptr::copy_nonoverlapping(src, dst, len);
                }
                self.out.set_len(n + len);
            }
        } else {
            self.repeat_overlap(dist, len);
        }
        Ok(())
    }

    #[inline(always)]
    fn ensure_room(&mut self) {
        if self.out.capacity() - self.out.len() < SYMBOL_ROOM {
            self.grow();
        }
    }

    #[inline(always)]
    fn out_len(&self) -> usize {
        self.out.len()
    }

    fn reset_dict(&mut self) {
        self.base = self.out.len();
    }

    fn copy_slice(&mut self, bytes: &[u8]) {
        self.out.extend_from_slice(bytes);
    }
}
