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
    /// A short rep: one byte from `dist` back, with [`Self::repeat`]'s
    /// validation and errors.
    #[inline(always)]
    fn short_rep(&mut self, dist: usize) -> LazippyResult<()> {
        self.repeat(dist, 1)
    }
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
    /// Hand the staged-but-unflushed output to the sink when the walk
    /// errors. Only the sink-backed window has anything to deliver: the
    /// engine stops at a symbol boundary, so every staged byte is a
    /// complete symbol and the delivered prefix is the same partial
    /// decode the reference decoder's caller sees. The default is a no-op
    /// (the output-backed windows keep their whole output).
    fn flush_on_err(&mut self) {}
    /// The view one chunk decodes through. For the output-backed window
    /// it is [`FlatCursor`]: pointer, length and capacity in locals (so
    /// they live in registers; through `&mut Vec` every byte store forces
    /// them back to memory), written back when the cursor drops.
    type Cur<'b>: Window
    where
        Self: 'b;
    /// Open the view for a chunk that ends at output length `target`.
    fn cursor(&mut self, target: usize) -> Self::Cur<'_>;
}

impl<T: Window> Window for &mut T {
    #[inline(always)]
    fn get_byte(&self, dist: usize) -> u8 {
        (**self).get_byte(dist)
    }
    #[inline(always)]
    fn push_literal(&mut self, byte: u8) {
        (**self).push_literal(byte)
    }
    #[inline(always)]
    fn repeat(&mut self, dist: usize, len: usize) -> LazippyResult<()> {
        (**self).repeat(dist, len)
    }
    #[inline(always)]
    fn short_rep(&mut self, dist: usize) -> LazippyResult<()> {
        (**self).short_rep(dist)
    }
    #[inline(always)]
    fn out_len(&self) -> usize {
        (**self).out_len()
    }
    #[inline(always)]
    fn ensure_room(&mut self) {
        (**self).ensure_room()
    }
    fn reset_dict(&mut self) {
        (**self).reset_dict()
    }
    fn copy_slice(&mut self, bytes: &[u8]) {
        (**self).copy_slice(bytes)
    }
    fn flush_on_err(&mut self) {
        (**self).flush_on_err()
    }
    type Cur<'b>
        = &'b mut T
    where
        Self: 'b;
    fn cursor(&mut self, _target: usize) -> Self::Cur<'_> {
        &mut **self
    }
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
    type Cur<'b>
        = &'b mut Self
    where
        Self: 'b;
    fn cursor(&mut self, _target: usize) -> Self::Cur<'_> {
        self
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
        // Safety (both arms): every source byte read is below `n + i` (the
        // destination of the block being written) and at or above
        // `n - full` (`dist < full`), so it is initialized: either before
        // the match or written by an earlier block of this copy. Writes
        // land in the reserved room: at most `len` rounded up to 16 past
        // `n`, which `SYMBOL_ROOM` covers; bytes past `n + len` stay
        // outside the vector's length and later writes overwrite them.
        unsafe {
            let p = self.out.as_mut_ptr();
            let src = p.add(n - dist - 1);
            let dst = p.add(n);
            if dist >= 15 {
                // 16-byte blocks: block `i` reads `[src + i, src + i + 16)`,
                // which ends at `dst + i + 15 - dist <= dst + i`, so the
                // blocks are exact LZ77 semantics even when the match
                // overlaps itself (`len > dist + 1`).
                let mut i = 0;
                loop {
                    core::ptr::copy_nonoverlapping(src.add(i), dst.add(i), 16);
                    i += 16;
                    if i >= len {
                        break;
                    }
                }
            } else {
                // Short distance: the source is produced by the copy itself
                // (RLE-style); forward byte by byte.
                for i in 0..len {
                    *dst.add(i) = *src.add(i);
                }
            }
            self.out.set_len(n + len);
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
    type Cur<'b>
        = FlatCursor<'b>
    where
        Self: 'b;
    fn cursor(&mut self, target: usize) -> FlatCursor<'_> {
        // Reserve the whole chunk plus one symbol's room up front, so the
        // cursor never checks capacity: the walk only starts a symbol while
        // `len < target`, and one symbol writes at most `SYMBOL_ROOM`.
        let need = target.saturating_sub(self.out.len()) + SYMBOL_ROOM;
        self.out.reserve(need);
        let ptr = self.out.as_mut_ptr();
        // Safety: `len` and `base <= len` are within the allocation.
        let (dst, start) = unsafe { (ptr.add(self.out.len()), ptr.add(self.base)) };
        FlatCursor {
            #[cfg(debug_assertions)]
            cap_end: ptr.wrapping_add(self.out.capacity()),
            ptr,
            dst,
            start,
            size: self.size,
            out: self.out,
        }
    }
}

/// [`FlatWindow`] opened for one chunk, as pointers: `dst` is the write
/// position, `start` the window's first byte (the last dictionary reset),
/// so the hot loop carries three values (`dst`, `start`, `size`) instead of
/// a `&mut Vec` it must re-read after every byte store. The vector's
/// length is stale while the cursor lives and is written back when it
/// drops. Same semantics as [`FlatWindow`], byte for byte and error for
/// error.
pub(crate) struct FlatCursor<'b> {
    out: &'b mut Vec<u8>,
    ptr: *mut u8,
    dst: *mut u8,
    start: *const u8,
    size: usize,
    #[cfg(debug_assertions)]
    cap_end: *const u8,
}

impl Drop for FlatCursor<'_> {
    fn drop(&mut self) {
        // Safety: `dst` lies within the reservation and every byte below it
        // was written (literals, matches, or bytes already in the vector).
        unsafe { self.out.set_len(self.dst as usize - self.ptr as usize) }
    }
}

impl FlatCursor<'_> {
    /// Bytes since the last dictionary reset.
    #[inline(always)]
    fn filled(&self) -> usize {
        self.dst as usize - self.start as usize
    }
}

impl Window for FlatCursor<'_> {
    #[inline(always)]
    fn get_byte(&self, dist: usize) -> u8 {
        if dist < self.filled() {
            // Safety: `dst - 1 - dist` is in `[start, dst)`, initialized.
            unsafe { *self.dst.sub(1 + dist) }
        } else {
            0
        }
    }

    #[inline(always)]
    fn push_literal(&mut self, byte: u8) {
        #[cfg(debug_assertions)]
        debug_assert!((self.dst as *const u8) < self.cap_end);
        // Safety: `cursor` reserved the chunk plus one symbol's room.
        unsafe {
            *self.dst = byte;
            self.dst = self.dst.add(1);
        }
    }

    #[inline(always)]
    fn repeat(&mut self, dist: usize, len: usize) -> LazippyResult<()> {
        let full = self.filled().min(self.size);
        if dist >= full {
            return Err(FlatWindow::distance_error(dist, full));
        }
        #[cfg(debug_assertions)]
        debug_assert!(self.cap_end as usize - self.dst as usize >= SYMBOL_ROOM && len <= 273);
        // Safety: as `FlatWindow::repeat` (the same copy over the same
        // buffer; `cursor` reserved `SYMBOL_ROOM` past any symbol start).
        unsafe {
            let dst = self.dst;
            let src = dst.sub(dist + 1);
            if dist >= 15 {
                let mut i = 0;
                loop {
                    core::ptr::copy_nonoverlapping(src.add(i), dst.add(i), 16);
                    i += 16;
                    if i >= len {
                        break;
                    }
                }
            } else if dist >= 7 {
                // 8-byte blocks, exact for the same reason (each block's
                // source ends at `dst + i + 7 - dist <= dst + i`).
                let mut i = 0;
                loop {
                    core::ptr::copy_nonoverlapping(src.add(i), dst.add(i), 8);
                    i += 8;
                    if i >= len {
                        break;
                    }
                }
            } else {
                for i in 0..len {
                    *dst.add(i) = *src.add(i);
                }
            }
            self.dst = dst.add(len);
        }
        Ok(())
    }

    #[inline(always)]
    fn short_rep(&mut self, dist: usize) -> LazippyResult<()> {
        let full = self.filled().min(self.size);
        if dist >= full {
            return Err(FlatWindow::distance_error(dist, full));
        }
        // Safety: `dst - 1 - dist` is in `[start, dst)` (`dist < full`); the
        // write lands in the reserved room.
        unsafe {
            *self.dst = *self.dst.sub(dist + 1);
            self.dst = self.dst.add(1);
        }
        Ok(())
    }

    #[inline(always)]
    fn out_len(&self) -> usize {
        self.dst as usize - self.ptr as usize
    }

    fn reset_dict(&mut self) {
        self.start = self.dst;
    }

    fn copy_slice(&mut self, bytes: &[u8]) {
        // Not reached inside a chunk; kept exact anyway. Safety: as `drop`.
        unsafe { self.out.set_len(self.dst as usize - self.ptr as usize) };
        let base = self.start as usize - self.ptr as usize;
        self.out.extend_from_slice(bytes);
        self.ptr = self.out.as_mut_ptr();
        // Safety: `len` and `base` are within the (new) allocation.
        unsafe {
            self.dst = self.ptr.add(self.out.len());
            self.start = self.ptr.add(base);
        }
        #[cfg(debug_assertions)]
        {
            self.cap_end = self.ptr.wrapping_add(self.out.capacity());
        }
    }

    type Cur<'c>
        = &'c mut Self
    where
        Self: 'c;
    fn cursor(&mut self, _target: usize) -> Self::Cur<'_> {
        self
    }
}

/// Caller-sink window: decoded bytes land in one staging buffer whose tail
/// is the chunk being written and whose front is the still-reachable
/// dictionary; the consumed prefix is handed to the caller's [`Write`] at
/// every chunk boundary ([`Window::cursor`], once per LZMA2 chunk) and at
/// every dictionary reset. Memory is the reachable dictionary tail plus the
/// chunk in flight — never the whole output (the flat shape above holds
/// it; [`super::decode_7z`] keeps materialising the member).
///
/// Same semantics as [`FlatWindow`] byte for byte: `base` is the absolute
/// output offset of the last dictionary reset and the readable window is
/// `min(bytes since reset, dict_len)` — entirely inside the staging buffer
/// (the trims leave exactly that tail; consumed prefixes only ever leave),
/// so distance validation, zero reads before the window's first byte and
/// every copied byte agree with the flat route (pinned by the streaming
/// identity tests).
pub(crate) struct StreamingWindow<'s> {
    sink: &'s mut dyn std::io::Write,
    /// Staging: the reachable window tail plus the chunk in flight.
    buf: Vec<u8>,
    dict_len: usize,
    /// Absolute output bytes already handed to `sink`.
    flushed: usize,
    /// Absolute offset of the last dictionary reset.
    base: usize,
    /// The first sink failure, surfaced by [`Self::finish`]; while set, the
    /// flushed prefix is dropped in place (counted, so `out_len` stays the
    /// walk's truth) and the errors keep the run's outcome straight.
    io_err: Option<std::io::Error>,
}

impl<'s> StreamingWindow<'s> {
    pub(crate) fn new(sink: &'s mut dyn std::io::Write, dict_len: usize) -> Self {
        Self {
            sink,
            buf: Vec::new(),
            dict_len,
            flushed: 0,
            base: 0,
            io_err: None,
        }
    }

    /// Bytes of output produced since the last dictionary reset.
    #[inline(always)]
    fn filled(&self) -> usize {
        self.flushed + self.buf.len() - self.base
    }

    /// Hand the prefix beyond `keep` staged bytes to the sink. A write
    /// failure captures the first error; subsequent flushes drop the prefix
    /// in place (counted as flushed, so `out_len` keeps growing truthfully)
    /// and [`Self::finish`] surfaces the captured error first.
    fn flush_prefix(&mut self, keep: usize) {
        let n = self.buf.len().saturating_sub(keep);
        if n == 0 {
            return;
        }
        if self.io_err.is_none() {
            match self.sink.write_all(&self.buf[..n]) {
                Ok(()) => {
                    self.flushed += n;
                    self.buf.drain(..n);
                    return;
                }
                Err(e) => self.io_err.get_or_insert(e),
            };
        }
        self.flushed += n;
        self.buf.drain(..n);
    }

    /// Hand the remaining bytes to the sink; surfaces the first write error.
    pub(crate) fn finish(&mut self) -> std::io::Result<()> {
        if let Some(e) = self.io_err.take() {
            return Err(e);
        }
        let r = self
            .sink
            .write_all(&self.buf)
            .and_then(|()| self.sink.flush());
        let _ = core::mem::take(&mut self.buf);
        r
    }

    fn distance_error(dist: usize, full: usize) -> LazippyError {
        FlatWindow::distance_error(dist, full)
    }
}

impl Window for StreamingWindow<'_> {
    #[inline(always)]
    fn get_byte(&self, dist: usize) -> u8 {
        if dist >= self.buf.len() {
            // Not staged (already flushed, or before the window's first
            // byte): the flat shape reads 0 before the window's first
            // byte, and no reachable read reaches past the staged tail —
            // the cursor trims exactly to the reachable window.
            return 0;
        }
        let abs = self.flushed + self.buf.len() - 1 - dist;
        if abs >= self.base {
            self.buf[self.buf.len() - 1 - dist]
        } else {
            0
        }
    }

    #[inline(always)]
    fn push_literal(&mut self, byte: u8) {
        let n = self.buf.len();
        debug_assert!(n < self.buf.capacity());
        // Safety: the cursor reserves the chunk plus one symbol's room and
        // the engine opens every symbol with `ensure_room` (a literal
        // writes one byte).
        unsafe {
            *self.buf.as_mut_ptr().add(n) = byte;
            self.buf.set_len(n + 1);
        }
    }

    #[inline(always)]
    fn repeat(&mut self, dist: usize, len: usize) -> LazippyResult<()> {
        let full = self.filled().min(self.dict_len);
        if dist >= full {
            return Err(Self::distance_error(dist, full));
        }
        let n = self.buf.len();
        debug_assert!(self.buf.capacity() - n >= SYMBOL_ROOM && len <= 273);
        // Safety: as `FlatWindow::repeat` — every source read sits below
        // `n + i` (written by this copy) and was staged or written before
        // (`dist < full <= staged tail`); the writes land in the reserved
        // room (`SYMBOL_ROOM` covers one match plus the block over-copy).
        unsafe {
            let p = self.buf.as_mut_ptr();
            let src = p.add(n - dist - 1);
            let dst = p.add(n);
            if dist >= 15 {
                let mut i = 0;
                loop {
                    core::ptr::copy_nonoverlapping(src.add(i), dst.add(i), 16);
                    i += 16;
                    if i >= len {
                        break;
                    }
                }
            } else {
                for i in 0..len {
                    *dst.add(i) = *src.add(i);
                }
            }
            self.buf.set_len(n + len);
        }
        Ok(())
    }

    #[inline(always)]
    fn out_len(&self) -> usize {
        self.flushed + self.buf.len()
    }

    #[inline(always)]
    fn ensure_room(&mut self) {
        if self.buf.capacity() - self.buf.len() < SYMBOL_ROOM {
            self.buf.reserve(SYMBOL_ROOM.max(self.buf.len() / 2) + 1);
        }
    }

    fn reset_dict(&mut self) {
        // A dictionary reset makes every staged byte unreachable: hand the
        // whole tail to the sink now, then restart the epoch at the point
        // the flush ended.
        self.flush_prefix(0);
        self.base = self.flushed + self.buf.len();
    }

    /// Deliver the staged output when the walk errors. The engine stops at
    /// a symbol boundary, so every staged byte is a whole symbol — the
    /// partial decode is the same prefix a reference decoder's failing
    /// caller holds (7zz's failing extract writes the delivered prefix
    /// too). A sink failure stays captured in `io_err`; the walk's own
    /// error still surfaces and the landed bytes are what landed.
    fn flush_on_err(&mut self) {
        self.flush_prefix(0);
    }

    fn copy_slice(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    type Cur<'b>
        = StreamingCursor<'b>
    where
        Self: 'b;
    fn cursor(&mut self, target: usize) -> StreamingCursor<'_> {
        // Flush the consumed prefix: everything but the reachable window
        // (bytes since the last reset, capped at the dictionary size).
        let keep = self.filled().min(self.dict_len).min(self.buf.len());
        self.flush_prefix(keep);
        let total = self.flushed + self.buf.len();
        // Reserve this chunk's remaining writes plus one symbol's room so
        // the cursor never checks capacity mid-chunk (the walk only opens
        // a symbol while `out_len < target`, and one symbol writes at most
        // `SYMBOL_ROOM`).
        self.buf.reserve(target.saturating_sub(total) + SYMBOL_ROOM);
        let ptr = self.buf.as_mut_ptr();
        // The epoch's first *staged* byte: local index `max(base, flushed)
        // - flushed` — the bytes between the reset and the trims are
        // already handed over.
        let head = self.base.max(self.flushed) - self.flushed;
        debug_assert!(head <= self.buf.len());
        // Safety: `head <= buf.len() <= capacity`.
        let start = unsafe { ptr.add(head) };
        StreamingCursor {
            #[cfg(debug_assertions)]
            cap_end: ptr.wrapping_add(self.buf.capacity()),
            ptr,
            dst: unsafe { ptr.add(self.buf.len()) },
            start,
            size: self.dict_len,
            flushed_at_open: self.flushed,
            buf: &mut self.buf,
        }
    }
}

/// [`StreamingWindow`] opened for one chunk, as pointers: the hot loop
/// carries `dst`/`start`/pointer math exactly like [`FlatCursor`]'s (flushes
/// run only at chunk boundaries, outside a cursor). The buffer's length is
/// stale while the cursor lives and is written back when it drops. Same
/// symbol semantics and errors as the window itself.
pub(crate) struct StreamingCursor<'c> {
    /// The staging buffer's allocation base.
    ptr: *mut u8,
    /// The current write position.
    dst: *mut u8,
    /// The current dictionary epoch's first staged byte.
    start: *const u8,
    size: usize,
    /// Absolute bytes the window had already handed to the sink when the
    /// cursor opened (`out_len` = `dst - ptr + flushed_at_open`).
    flushed_at_open: usize,
    /// The staging buffer, for the write-back on drop.
    buf: &'c mut Vec<u8>,
    #[cfg(debug_assertions)]
    cap_end: *const u8,
}

impl Drop for StreamingCursor<'_> {
    fn drop(&mut self) {
        // Safety: `dst` lies within the reservation and every byte below it
        // was written (literals, matches, uncompressed copies, or bytes
        // already in the vector).
        unsafe { self.buf.set_len(self.dst as usize - self.ptr as usize) }
    }
}

impl StreamingCursor<'_> {
    /// Bytes since the last dictionary reset.
    #[inline(always)]
    fn filled(&self) -> usize {
        self.dst as usize - self.start as usize
    }
}

impl Window for StreamingCursor<'_> {
    #[inline(always)]
    fn get_byte(&self, dist: usize) -> u8 {
        if dist < self.filled() {
            // Safety: `dst - 1 - dist` is in `[start, dst)`, initialized.
            unsafe { *self.dst.sub(1 + dist) }
        } else {
            0
        }
    }

    #[inline(always)]
    fn push_literal(&mut self, byte: u8) {
        #[cfg(debug_assertions)]
        debug_assert!((self.dst as *const u8) < self.cap_end);
        // Safety: the cursor reserved the chunk plus one symbol's room.
        unsafe {
            *self.dst = byte;
            self.dst = self.dst.add(1);
        }
    }

    #[inline(always)]
    fn repeat(&mut self, dist: usize, len: usize) -> LazippyResult<()> {
        let full = self.filled().min(self.size);
        if dist >= full {
            return Err(StreamingWindow::distance_error(dist, full));
        }
        #[cfg(debug_assertions)]
        debug_assert!(self.cap_end as usize - self.dst as usize >= SYMBOL_ROOM && len <= 273);
        // Safety: as the window's `repeat` — the same copy over the staging
        // buffer, whose cursor reserved `SYMBOL_ROOM` past any symbol start.
        unsafe {
            let dst = self.dst;
            let src = dst.sub(dist + 1);
            if dist >= 15 {
                let mut i = 0;
                loop {
                    core::ptr::copy_nonoverlapping(src.add(i), dst.add(i), 16);
                    i += 16;
                    if i >= len {
                        break;
                    }
                }
            } else {
                for i in 0..len {
                    *dst.add(i) = *src.add(i);
                }
            }
            self.dst = dst.add(len);
        }
        Ok(())
    }

    #[inline(always)]
    fn out_len(&self) -> usize {
        self.flushed_at_open + (self.dst as usize - self.ptr as usize)
    }

    fn reset_dict(&mut self) {
        self.start = self.dst;
    }

    fn copy_slice(&mut self, bytes: &[u8]) {
        // Not reached inside a chunk; kept exact anyway. Safety: as `drop`.
        unsafe { self.buf.set_len(self.dst as usize - self.ptr as usize) };
        let head = self.start as usize - self.ptr as usize;
        self.buf.extend_from_slice(bytes);
        self.ptr = self.buf.as_mut_ptr();
        // Safety: `head <= len` and the pointer is the (new) allocation base.
        unsafe {
            self.dst = self.ptr.add(self.buf.len());
            self.start = self.ptr.add(head);
        }
        #[cfg(debug_assertions)]
        {
            self.cap_end = self.ptr.wrapping_add(self.buf.capacity());
        }
    }

    type Cur<'d>
        = &'d mut Self
    where
        Self: 'd;
    fn cursor(&mut self, _target: usize) -> Self::Cur<'_> {
        self
    }
}
