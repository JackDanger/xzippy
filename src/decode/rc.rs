//! xzippy's own LZMA range decoder and tree walks (the production decode
//! path), plus the [`Walks`] seam the engine is generic over.
//!
//! The arithmetic is the LZMA SDK's, bit for bit: 11-bit probabilities,
//! 5-bit adaptation, normalize-before-bit with one byte per normalization,
//! zero padding past the end of the chunk. What differs from lazippy's
//! public walks is the *dependency shape* each tree walk compiles to,
//! measured against 7-Zip's `Asm/arm64/LzmaDecOpt.S` through the
//! `ffi-anchor` bench (study/ffi-anchor.md):
//!
//! - Per tree level, both children of the current node are loaded before
//!   the bit resolves (the fan-out lazippy introduced), and the decided bit
//!   then selects between two *precomputed* grandchild base indices. The
//!   next level's loads are one select away from the compare, instead of a
//!   `cset → insert → add` chain, so the per-bit critical path is the range
//!   chain (`select → shift → multiply → compare`) and not the load chain.
//! - Range, code and the read cursor live in locals for a whole walk.
//!
//! [`LazippyWalks`] runs the same engine through lazippy's public
//! `RangeDecoder` walks (fan-out or single-bit chain): the differential
//! reference and the A/B arm.

use lazippy::range_coder::decoder::RangeDecoder;

/// Normalization threshold.
pub(crate) const TOP: u32 = 1 << 24;
/// `p - ((p + OFF) >> 5)` (u32 wrapping, truncated to u16) is the SDK's
/// `p + ((2048 - p) >> 5)`; for a 1-bit the offset is dropped and the same
/// expression is `p - (p >> 5)`.
const OFF: u32 = (1u32 << 5).wrapping_sub(1).wrapping_sub(1 << 11);

/// Literal row length: the `0x300`-slot tree plus padding.
pub(crate) const LIT_ROW: usize = 0x400;

/// The tree walks the LZMA engine needs from a range decoder.
///
/// `Clone`: the engine's tail-zone dummy projection (the round-11 C1
/// shape) runs the probe on a `clone()` of the walk's coder — the
/// original walks untouched (their `LzmaDec_TryDummy` equivalent) —
/// and both walks pack into copies since the round-11 field plan.
pub(crate) trait Walks: Clone {
    /// Move the coder into a frame-local value (left behind: a placeholder).
    fn take(&mut self) -> Self;
    /// Write a frame-local value back.
    fn put(&mut self, local: Self);
    /// One adaptive bit.
    fn bit(&mut self, p: &mut u16) -> u32;
    /// Normal literal over a `0x400` row; returns `0..=255`.
    fn literal(&mut self, row: &mut [u16; LIT_ROW]) -> u32;
    /// Matched literal (biased by `match_byte`); returns `0..=255`.
    fn matched_literal(&mut self, row: &mut [u16; LIT_ROW], match_byte: u32) -> u32;
    /// Forward bit tree of `N` symbols (`N` a power of two).
    fn tree<const N: usize>(&mut self, probs: &mut [u16; N]) -> u32;
    /// The 4-bit reverse align tree.
    fn align(&mut self, probs: &mut [u16; 16]) -> u32;
    /// Reverse tree of `bits` levels rooted at `base` in the padded footer table.
    fn reverse_at(&mut self, probs: &mut [u16; 256], base: usize, bits: u32) -> u32;
    /// `count` probability-free bits.
    fn direct(&mut self, count: u32) -> u32;
    /// Bytes consumed, including the 5-byte header.
    fn consumed(&self) -> usize;
    /// The chunk's packed bytes left to the end (`end - cur`): the
    /// reference decoder's tail-zone measure (`inSize < 20` gates its
    /// per-symbol dummy projection). `usize::MAX` for the walks without
    /// cursor accounting (never in the zone).
    fn tail_left(&self) -> usize {
        usize::MAX
    }
    /// A normalization already read at or past the chunk's end: the
    /// reference decoder refuses the chunk at the next symbol boundary
    /// (the round-9 tail-parity guard). `false` for the bounds-checked
    /// walks' default.
    fn over_read(&self) -> bool {
        false
    }
    /// Clear the sticky over-read flag on a probe copy: the tail-zone
    /// dummy projection's reject test must run per-symbol fresh (the C
    /// reference's TryDummy re-initializes its local state every call),
    /// while the walk's own flag stays sticky for its r9 guard.
    fn clear_over_read(&mut self) {}
    /// Whether the walk's reads went past the chunk's packed end (the C
    /// reference's `NORMALIZE_CHECK` inside `LzmaDec_TryDummy`: any byte
    /// beyond `bufLimit` = `DUMMY_ERROR`). Positional on purpose: the
    /// padded walks serve zeros past the end and their per-arm flag
    /// semantics differ from the reference's boundary, so the probe
    /// reject tests positions against the chunk end, not a flag.
    fn reads_past_chunk_end(&self) -> bool {
        false
    }
    /// The raw 32-bit scale register (`range`): probe tracing only.
    fn range_now(&self) -> u32 {
        u32::MAX
    }
    /// The residual range-code register (the stream-end state check's
    /// input; the natural end verifies it like the reference decoder's
    /// finish rule).
    fn residual(&self) -> u32 {
        0
    }
    /// The stream-end state after one trailing normalization (the
    /// reference decoder's finish rule: a mid-normalize final reads ONE
    /// more chunk byte before the end-state check, so a flip in the
    /// chunk's last byte lands a nonzero trailing state exactly where the
    /// reference refuses, while the encoder's flush guarantee keeps the
    /// pristine tail folded to zero).
    fn folded_end(&mut self) -> u32 {
        0
    }
    /// Called at every symbol boundary (see [`Rc`]'s padded mode).
    #[inline(always)]
    fn guard(&mut self) {}
}

/// Zero bytes a padded chunk carries past its end. Every bit normalizes at
/// most once and reads at most one byte, and the longest symbol (a match
/// with slot 63: 2 + 10 length + 6 slot + 26 direct + 4 align bits) is 48
/// bits, so from a symbol start at or before the end a symbol stays inside.
pub(crate) const CHUNK_PAD: usize = 64;

/// xzippy's range decoder over one LZMA2 chunk.
///
/// `PADDED`: the chunk is followed in memory by [`CHUNK_PAD`] zero bytes
/// ([`Rc::new_padded`]), so a normalization reads without a bounds check,
/// and [`Walks::guard`] clamps the cursor to the end at each symbol start
/// (past the end every byte reads as zero either way, so the clamp changes
/// no decoded bit). Without it, every read is bounds-checked.
#[derive(Clone, Copy)]
pub(crate) struct Rc<'a, const PADDED: bool = false> {
    /// The chunk as raw pointers: one register fewer than slice + index
    /// for the whole chunk walk (the engine's loop is register-bound).
    /// `cur` may run past `end` (zero padding), never dereferenced there.
    start: *const u8,
    cur: *const u8,
    end: *const u8,
    range: u32,
    code: u32,
    /// A normalization read at or past the chunk's end: the padded mode
    /// keeps a corrupt walk decoding zeros where the reference decoder
    /// refuses (the round-9 tail-parity rows), so the walk checks this
    /// flag at the next symbol boundary and aborts the chunk there.
    over_read: bool,
    _chunk: core::marker::PhantomData<&'a [u8]>,
}

static PARKED: [u8; 5] = [0; 5];

impl<'a, const PADDED: bool> Rc<'a, PADDED> {
    /// `(range, code, consumed)` for the differential tests.
    #[cfg(test)]
    pub(crate) fn regs(&self) -> (u32, u32, usize) {
        (self.range, self.code, self.consumed_bytes())
    }

    #[inline(always)]
    fn consumed_bytes(&self) -> usize {
        self.cur as usize - self.start as usize
    }

    /// Start a chunk: skip the zero byte, read the 4-byte big-endian code.
    /// `None` when the chunk is shorter than 5 bytes or its first byte is
    /// not zero (the caller maps these to lazippy's errors).
    fn start(bytes: &'a [u8]) -> Option<Self> {
        if bytes.len() < 5 || bytes[0] != 0 {
            return None;
        }
        let r = bytes.as_ptr_range();
        Some(Self {
            start: r.start,
            cur: r.start.wrapping_add(5),
            end: r.end,
            range: u32::MAX,
            code: u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]),
            over_read: false,
            _chunk: core::marker::PhantomData,
        })
    }
}

impl<'a> Rc<'a, false> {
    /// A bounds-checked coder over `bytes` (the walk tests' arm).
    #[cfg(test)]
    pub(crate) fn new(bytes: &'a [u8]) -> Option<Self> {
        Self::start(bytes)
    }
}

impl<'a> Rc<'a, true> {
    /// A coder over `padded[..len]`; `padded[len..]` must be at least
    /// [`CHUNK_PAD`] zero bytes (asserted).
    pub(crate) fn new_padded(padded: &'a [u8], len: usize) -> Option<Self> {
        assert!(padded.len() >= len + CHUNK_PAD);
        debug_assert!(padded[len..].iter().all(|&b| b == 0));
        Self::start(&padded[..len])
    }
}

/// One probability-free bit: `range >>= 1`, then `code -= range` and a 1
/// shifted into `result` when `code >= range` (unsigned, as lazippy's
/// shipped asm decides it). A direct bit is a coin flip, so it must stay
/// branch-free; on aarch64 LLVM jump-threads the Rust spellings of it
/// (mask, `select_unpredictable`) into the normalize branch, measured 2.5x
/// slower on the walk grid, so the decision is four instructions of asm.
#[inline(always)]
fn direct_step(range: &mut u32, code: &mut u32, result: &mut u32) {
    #[cfg(target_arch = "aarch64")]
    {
        // Safety: register-only arithmetic; flags clobbered.
        unsafe {
            core::arch::asm!(
                "lsr {r:w}, {r:w}, #1",
                "subs {t:w}, {c:w}, {r:w}",
                "csel {c:w}, {t:w}, {c:w}, hs",
                "adc {o:w}, {o:w}, {o:w}",
                r = inout(reg) *range,
                c = inout(reg) *code,
                o = inout(reg) *result,
                t = out(reg) _,
                options(pure, nomem, nostack),
            );
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        *range >>= 1;
        let one = *code >= *range;
        if one {
            *code -= *range;
        }
        *result = (*result << 1) | one as u32;
    }
}

/// The walk-local coder registers.
struct Regs<const PADDED: bool> {
    cur: *const u8,
    end: *const u8,
    range: u32,
    code: u32,
    over_read: bool,
}

impl<const PADDED: bool> Regs<PADDED> {
    #[inline(always)]
    fn load(rc: &Rc<'_, PADDED>) -> Self {
        Self {
            cur: rc.cur,
            end: rc.end,
            range: rc.range,
            code: rc.code,
            over_read: rc.over_read,
        }
    }

    #[inline(always)]
    fn store(self, rc: &mut Rc<'_, PADDED>) {
        rc.cur = self.cur;
        rc.range = self.range;
        rc.code = self.code;
        rc.over_read = self.over_read;
    }

    #[inline(always)]
    fn norm(&mut self) {
        if self.range < TOP {
            // Safety: padded, `cur < end + CHUNK_PAD` (see `CHUNK_PAD`:
            // `guard` holds `cur <= end` at every symbol start); otherwise
            // dereferenced only below `end`, inside the chunk.
            let b = if PADDED || self.cur < self.end {
                unsafe { *self.cur }
            } else {
                0
            };
            // A read at or past the end: the padded mode still lands the
            // zero byte (the bit stream stays bit-exact for legit walks);
            // the flag tells the engine's loop where a reference decode
            // refuses (the round-9 guard) without touching the hot path's
            // read itself.
            if self.cur >= self.end {
                self.over_read = true;
            }
            self.cur = self.cur.wrapping_add(1);
            self.code = (self.code << 8) | b as u32;
            self.range <<= 8;
        }
    }

    /// Decode one bit against `p`; returns `(bit, updated p)`.
    #[inline(always)]
    fn step(&mut self, p: u32) -> (bool, u16) {
        self.norm();
        let bound = (self.range >> 11) * p;
        let one = self.code >= bound;
        let t = if one {
            self.range -= bound;
            self.code -= bound;
            p
        } else {
            self.range = bound;
            p.wrapping_add(OFF)
        };
        (one, p.wrapping_sub(t >> 5) as u16)
    }
}

impl<const PADDED: bool> Walks for Rc<'_, PADDED> {
    #[inline(always)]
    fn take(&mut self) -> Self {
        *self
    }

    #[inline(always)]
    fn put(&mut self, local: Self) {
        *self = local;
    }

    #[inline(always)]
    fn bit(&mut self, p: &mut u16) -> u32 {
        let mut r = Regs::load(self);
        let (one, np) = r.step(*p as u32);
        *p = np;
        r.store(self);
        one as u32
    }

    #[inline(always)]
    fn literal(&mut self, row: &mut [u16; LIT_ROW]) -> u32 {
        let mut r = Regs::load(self);
        // `c` is the element index of node `sym`'s first child (`2 * sym`);
        // `p0`/`p1` are that node's two children, loaded before its bit.
        let mut sym = 1usize;
        let mut p = row[1] as u32;
        let mut c = 2usize;
        let mut p0 = row[2] as u32;
        let mut p1 = row[3] as u32;
        let mut level = 0;
        while level < 8 {
            let (one, np) = r.step(p);
            row[sym] = np;
            // Both grandchild bases are known before the bit.
            let (g0, g1) = (2 * c, 2 * c + 2);
            sym = c + one as usize;
            p = if one { p1 } else { p0 };
            if level < 7 {
                c = if one { g1 } else { g0 };
                // `c <= 2 * 255 + 2`, inside the 0x400 row.
                p0 = row[c & (LIT_ROW - 1)] as u32;
                p1 = row[(c + 1) & (LIT_ROW - 1)] as u32;
            }
            level += 1;
        }
        r.store(self);
        sym as u32 - 0x100
    }

    #[inline(always)]
    fn matched_literal(&mut self, row: &mut [u16; LIT_ROW], match_byte: u32) -> u32 {
        // The reference walk reads node `offset + match_bit + sym`, `offset`
        // 0x100 while every decoded bit agreed with the match byte and 0
        // from the first disagreement on (the rest is the plain tree).
        // Phase one loads both successors (agree / split) ahead of each bit
        // and continues on the agreeing one without a select; the
        // disagreement exits to the plain precomputed-index tail. (A
        // branch-free four-grandchild walk measured slower inside the
        // engine: study/ffi-anchor.md step 2.)
        let mut r = Regs::load(self);
        let mut mb = match_byte << 1;
        let mut sym = 1usize;
        let mut idx = 0x100 + (mb & 0x100) as usize + 1;
        let mut p = row[idx] as u32;
        let mut level = 0u32;
        while level < 8 {
            let mbit = ((mb >> 8) & 1) as usize;
            let mbn = ((mb << 1) & 0x100) as usize;
            let s2 = sym << 1;
            let i_agree = (0x100 + mbn + s2 + mbit) & (LIT_ROW - 1);
            let i_split = (s2 + (mbit ^ 1)) & (LIT_ROW - 1);
            let p_agree = row[i_agree] as u32;
            let p_split = row[i_split] as u32;
            let (one, np) = r.step(p);
            row[idx & (LIT_ROW - 1)] = np;
            sym = s2 | one as usize;
            mb <<= 1;
            level += 1;
            if one as usize != mbit {
                let mut p = p_split;
                let mut c = (2 * sym) & (LIT_ROW - 1);
                let mut p0 = row[c] as u32;
                let mut p1 = row[(c + 1) & (LIT_ROW - 1)] as u32;
                while level < 8 {
                    let (one, np) = r.step(p);
                    row[sym & (LIT_ROW - 1)] = np;
                    let (g0, g1) = (2 * c, 2 * c + 2);
                    sym = c + one as usize;
                    p = if one { p1 } else { p0 };
                    c = (if one { g1 } else { g0 }) & (LIT_ROW - 1);
                    p0 = row[c] as u32;
                    p1 = row[(c + 1) & (LIT_ROW - 1)] as u32;
                    level += 1;
                }
                r.store(self);
                return sym as u32 - 0x100;
            }
            p = p_agree;
            idx = i_agree;
        }
        r.store(self);
        sym as u32 - 0x100
    }

    #[inline(always)]
    fn tree<const N: usize>(&mut self, probs: &mut [u16; N]) -> u32 {
        let mut r = Regs::load(self);
        let mut sym = 1usize;
        let mut p = probs[1 & (N - 1)] as u32;
        let mut c = 2usize;
        let mut p0 = probs[2 & (N - 1)] as u32;
        let mut p1 = probs[3 & (N - 1)] as u32;
        // A level counter (not `sym < N`) so the walk fully unrolls.
        let mut level = 0;
        while (1usize << level) < N {
            let (one, np) = r.step(p);
            probs[sym & (N - 1)] = np;
            let (g0, g1) = (2 * c, 2 * c + 2);
            sym = c + one as usize;
            p = if one { p1 } else { p0 };
            c = if one { g1 } else { g0 };
            p0 = probs[c & (N - 1)] as u32;
            p1 = probs[(c + 1) & (N - 1)] as u32;
            level += 1;
        }
        r.store(self);
        (sym - N) as u32
    }

    #[inline(always)]
    fn align(&mut self, probs: &mut [u16; 16]) -> u32 {
        self.reverse_tree::<16>(probs, 0, 4)
    }

    #[inline(always)]
    fn reverse_at(&mut self, probs: &mut [u16; 256], base: usize, bits: u32) -> u32 {
        self.reverse_tree::<256>(probs, base, bits)
    }

    #[inline(always)]
    fn direct(&mut self, count: u32) -> u32 {
        let mut r = Regs::load(self);
        let mut result = 0u32;
        for _ in 0..count {
            r.norm();
            direct_step(&mut r.range, &mut r.code, &mut result);
        }
        // The pad-pulled cursor stays unclamped (matching lazippy's
        // round-13 write-back): a read past the chunk's end leaves `cur >
        // end` visible for the tail-zone probe's `reads_past_chunk_end`
        // boundary, and the arithmetic agrees with the lazippy arm so the
        // walk-level differential holds across padded test streams.
        r.store(self);
        result
    }

    fn consumed(&self) -> usize {
        self.consumed_bytes()
    }

    #[inline(always)]
    fn guard(&mut self) {
        if PADDED && self.cur > self.end {
            self.cur = self.end;
        }
    }

    #[inline(always)]
    fn over_read(&self) -> bool {
        self.over_read
    }

    #[inline(always)]
    fn tail_left(&self) -> usize {
        (self.end as usize).saturating_sub(self.cur as usize)
    }

    #[inline(always)]
    fn clear_over_read(&mut self) {
        self.over_read = false;
    }

    #[inline(always)]
    fn reads_past_chunk_end(&self) -> bool {
        self.cur > self.end
    }

    #[inline(always)]
    fn range_now(&self) -> u32 {
        self.range
    }

    #[inline(always)]
    fn residual(&self) -> u32 {
        self.code
    }

    #[inline]
    fn folded_end(&mut self) -> u32 {
        // One trailing normalize, the reference decoder's finish shape: the
        // walk's `residual` reads `code` cold, and a final mid-normalize
        // (range under TOP) reads one more chunk byte first. Past the
        // chunk's end every byte reads as zero (the LZMA2 stream's own
        // terminator is 0x00 there, and the padded tail carries zeros).
        if self.range < TOP {
            let b = if self.cur < self.end {
                unsafe { *self.cur }
            } else {
                0
            };
            self.code = (self.code << 8) | b as u32;
            self.cur = self.cur.wrapping_add(1);
            self.range <<= 8;
        }
        self.code
    }
}

impl<const PADDED: bool> Rc<'_, PADDED> {
    /// Reverse tree of `bits` levels with node `sym` at `base + sym`: the
    /// forward walk's node layout offset by `base`, so it takes the same
    /// precomputed grandchild index (bits come out least-significant first).
    #[inline(always)]
    fn reverse_tree<const N: usize>(
        &mut self,
        probs: &mut [u16; N],
        base: usize,
        bits: u32,
    ) -> u32 {
        let mut r = Regs::load(self);
        let mut sym = 1usize;
        let mut p = probs[(base + 1) & (N - 1)] as u32;
        let mut c = 2usize;
        let mut p0 = probs[(base + 2) & (N - 1)] as u32;
        let mut p1 = probs[(base + 3) & (N - 1)] as u32;
        let mut result = 0u32;
        let mut i = 0;
        while i < bits {
            let (one, np) = r.step(p);
            probs[(base + sym) & (N - 1)] = np;
            let (g0, g1) = (2 * c, 2 * c + 2);
            sym = c + one as usize;
            p = if one { p1 } else { p0 };
            c = if one { g1 } else { g0 };
            p0 = probs[(base + c) & (N - 1)] as u32;
            p1 = probs[(base + c + 1) & (N - 1)] as u32;
            result |= (one as u32) << i;
            i += 1;
        }
        r.store(self);
        result
    }
}

/// The engine over lazippy's public `RangeDecoder` walks: `FAN` selects the
/// child fan-out walks (`true`) or one `decode_bit` per level (`false`).
/// `end` = the chunk's packed length, for [`Walks::tail_left`] (the native
/// [`Rc`]'s own `end` exists only there).
#[derive(Clone, Copy)]
pub(crate) struct LazippyWalks<'a, const FAN: bool> {
    pub(crate) rc: RangeDecoder<'a>,
    end: usize,
}

impl<'a, const FAN: bool> Walks for LazippyWalks<'a, FAN> {
    fn take(&mut self) -> Self {
        let parked = RangeDecoder::new(&PARKED).expect("5-byte zero header is a valid coder");
        let this = std::mem::replace(&mut self.rc, parked);
        let end = std::mem::replace(&mut self.end, PARKED.len());
        Self { rc: this, end }
    }

    fn put(&mut self, local: Self) {
        *self = local;
    }

    #[inline(always)]
    fn tail_left(&self) -> usize {
        self.end.saturating_sub(self.rc.consumed())
    }

    #[inline(always)]
    fn clear_over_read(&mut self) {
        self.rc.reset_over_read();
    }

    #[inline(always)]
    fn reads_past_chunk_end(&self) -> bool {
        self.rc.consumed() > self.end
    }

    #[inline(always)]
    fn bit(&mut self, p: &mut u16) -> u32 {
        self.rc.decode_bit(p)
    }

    #[inline(always)]
    fn literal(&mut self, row: &mut [u16; LIT_ROW]) -> u32 {
        if FAN {
            self.rc.decode_literal_fanout(row)
        } else {
            let probs = &mut row[..0x300];
            let mut symbol = 1usize;
            while symbol < 0x100 {
                symbol = (symbol << 1) | self.rc.decode_bit(&mut probs[symbol]) as usize;
            }
            symbol as u32 - 0x100
        }
    }

    #[inline(always)]
    fn matched_literal(&mut self, row: &mut [u16; LIT_ROW], match_byte: u32) -> u32 {
        if FAN {
            self.rc.decode_matched_literal_fanout(row, match_byte)
        } else {
            let probs = &mut row[..0x300];
            let mut match_byte = match_byte;
            let mut symbol = 1usize;
            let mut offset: u32 = 0x100;
            while symbol < 0x100 {
                match_byte <<= 1;
                let match_bit = match_byte & offset;
                let bit = self
                    .rc
                    .decode_bit(&mut probs[(offset + match_bit + symbol as u32) as usize]);
                symbol = (symbol << 1) | bit as usize;
                offset &= (0u32.wrapping_sub(bit)) ^ !match_bit;
            }
            symbol as u32 - 0x100
        }
    }

    #[inline(always)]
    fn tree<const N: usize>(&mut self, probs: &mut [u16; N]) -> u32 {
        if FAN {
            self.rc.decode_tree_fanout::<N, false>(probs)
        } else {
            self.rc.decode_bit_tree(probs)
        }
    }

    #[inline(always)]
    fn align(&mut self, probs: &mut [u16; 16]) -> u32 {
        if FAN {
            self.rc.decode_tree_fanout::<16, true>(probs)
        } else {
            self.rc.decode_reverse_bit_tree(probs)
        }
    }

    #[inline(always)]
    fn reverse_at(&mut self, probs: &mut [u16; 256], base: usize, bits: u32) -> u32 {
        if FAN {
            self.rc.decode_reverse_fanout_at(probs, base, bits)
        } else {
            self.rc
                .decode_reverse_bit_tree(&mut probs[base..base + (1usize << bits)])
        }
    }

    #[inline(always)]
    fn direct(&mut self, count: u32) -> u32 {
        self.rc.decode_direct_bits(count)
    }

    fn consumed(&self) -> usize {
        self.rc.consumed()
    }

    #[inline(always)]
    fn over_read(&self) -> bool {
        self.rc.over_read()
    }

    #[inline(always)]
    fn residual(&self) -> u32 {
        self.rc.code()
    }

    #[inline(always)]
    fn range_now(&self) -> u32 {
        self.rc.range()
    }
}

impl<'a, const FAN: bool> LazippyWalks<'a, FAN> {
    /// A wrapper over lazippy's `RangeDecoder` carrying the chunk's packed
    /// length for [`Walks::tail_left`] (the native [`Rc`] keeps its own
    /// `end` cursor).
    pub(crate) fn fanout(rc: RangeDecoder<'a>, end: usize) -> Self {
        Self { rc, end }
    }
}

/// Walk-level section grid: each walk alone over the same random coder
/// stream and tables, native [`Rc`] vs lazippy's fan-out walks. Timing only
/// (`cargo test --release walk_grid -- --ignored --nocapture`); identity is
/// `tests::walks_match_lazippy`.
#[cfg(test)]
mod grid {
    use super::*;
    use std::hint::black_box;
    use std::time::Instant;

    const CALLS: usize = 200_000;

    fn stream() -> Vec<u8> {
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut v: Vec<u8> = (0..(CALLS * 40))
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect();
        v[0] = 0;
        v
    }

    fn time<F: FnMut()>(mut f: F) -> f64 {
        let mut best = f64::MAX;
        for _ in 0..7 {
            let t = Instant::now();
            f();
            best = best.min(t.elapsed().as_secs_f64());
        }
        best * 1e9 / CALLS as f64
    }

    macro_rules! row {
        ($name:expr, $bytes:expr, |$rc:ident| $body:expr) => {{
            let n = time(|| {
                let mut $rc = Rc::new($bytes).unwrap();
                for _ in 0..CALLS {
                    black_box($body);
                }
            });
            let f = time(|| {
                let mut $rc =
                    LazippyWalks::<true>::fanout(RangeDecoder::new($bytes).unwrap(), $bytes.len());
                for _ in 0..CALLS {
                    black_box($body);
                }
            });
            println!("| {} | {:.2} | {:.2} | {:.3} |", $name, n, f, n / f);
        }};
    }

    #[test]
    #[ignore]
    fn walk_grid() {
        let bytes = stream();
        let b = &bytes[..];
        println!("| walk | native ns | fan ns | native/fan |");
        println!("|---|---:|---:|---:|");
        let mut row = [1024u16; LIT_ROW];
        row!("literal", b, |rc| rc.literal(&mut row));
        let mut row = [1024u16; LIT_ROW];
        let mut m = 0u32;
        row!("matched_literal", b, |rc| {
            m = m.wrapping_mul(29).wrapping_add(7) & 0xFF;
            rc.matched_literal(&mut row, m)
        });
        let mut t8 = [1024u16; 8];
        row!("tree8", b, |rc| rc.tree::<8>(&mut t8));
        let mut t64 = [1024u16; 64];
        row!("tree64", b, |rc| rc.tree::<64>(&mut t64));
        let mut t256 = [1024u16; 256];
        row!("tree256", b, |rc| rc.tree::<256>(&mut t256));
        let mut a = [1024u16; 16];
        row!("align", b, |rc| rc.align(&mut a));
        let mut sp = [1024u16; 256];
        row!("reverse5", b, |rc| rc.reverse_at(&mut sp, 60, 5));
        row!("direct8", b, |rc| rc.direct(8));
        let mut p = 1024u16;
        row!("bit", b, |rc| rc.bit(&mut p));
    }
}
