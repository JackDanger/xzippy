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
const TOP: u32 = 1 << 24;
/// `p - ((p + OFF) >> 5)` (u32 wrapping, truncated to u16) is the SDK's
/// `p + ((2048 - p) >> 5)`; for a 1-bit the offset is dropped and the same
/// expression is `p - (p >> 5)`.
const OFF: u32 = (1u32 << 5).wrapping_sub(1).wrapping_sub(1 << 11);

/// Literal row length: the `0x300`-slot tree plus padding.
pub(crate) const LIT_ROW: usize = 0x400;

/// The tree walks the LZMA engine needs from a range decoder.
pub(crate) trait Walks: Sized {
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
}

/// xzippy's range decoder over one LZMA2 chunk.
#[derive(Clone, Copy)]
pub(crate) struct Rc<'a> {
    bytes: &'a [u8],
    pos: usize,
    range: u32,
    code: u32,
}

static PARKED: [u8; 5] = [0; 5];

impl<'a> Rc<'a> {
    /// `(range, code, consumed)` for the differential tests.
    #[cfg(test)]
    pub(crate) fn regs(&self) -> (u32, u32, usize) {
        (self.range, self.code, self.pos)
    }

    /// Start a chunk: skip the zero byte, read the 4-byte big-endian code.
    /// `None` when the chunk is shorter than 5 bytes or its first byte is
    /// not zero (the caller maps these to lazippy's errors).
    pub(crate) fn new(bytes: &'a [u8]) -> Option<Self> {
        if bytes.len() < 5 || bytes[0] != 0 {
            return None;
        }
        Some(Self {
            bytes,
            pos: 5,
            range: u32::MAX,
            code: u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]),
        })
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
struct Regs<'a> {
    bytes: &'a [u8],
    pos: usize,
    range: u32,
    code: u32,
}

impl<'a> Regs<'a> {
    #[inline(always)]
    fn load(rc: &Rc<'a>) -> Self {
        Self {
            bytes: rc.bytes,
            pos: rc.pos,
            range: rc.range,
            code: rc.code,
        }
    }

    #[inline(always)]
    fn store(self, rc: &mut Rc<'a>) {
        rc.pos = self.pos;
        rc.range = self.range;
        rc.code = self.code;
    }

    #[inline(always)]
    fn norm(&mut self) {
        if self.range < TOP {
            let b = self.bytes.get(self.pos).copied().unwrap_or(0);
            self.pos += 1;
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

impl Walks for Rc<'_> {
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
        // The reference walk reads node `offs + (match_bit & offs) + sym`,
        // `offs` = 0x100 while every decoded bit has agreed with the match
        // byte and 0 from the first disagreement on. Branch-free here (the
        // disagreement point is data-random, so a phase branch mispredicts
        // once per matched literal): before each bit, the four grandchild
        // indices (this bit x the next bit) are computed from known state,
        // so after the compare one select per child picks the next level's
        // indices, whose probabilities load a whole level ahead.
        let mut r = Regs::load(self);
        let m = LIT_ROW - 1;
        // `mb`'s bit 8 is the current level's match bit.
        let mut mb = match_byte << 1;
        let mut s = 1usize;
        let mut offs = 0x100usize;
        let mut idx = offs + (mb as usize & 0x100 & offs) + s;
        let mut p = row[idx] as u32;
        // Index of child `b` of `(s, offs)` at the level whose match bit is
        // `mbv` (the parent's match bit `pmbv` decides agreement).
        #[inline(always)]
        fn child(s: usize, offs: usize, pmbv: usize, mbv: usize, b: usize) -> (usize, usize) {
            let o = if (b << 8) == pmbv { offs } else { 0 };
            (o + (mbv & o) + 2 * s + b, o)
        }
        let mbv0 = mb as usize & 0x100;
        let mbv1 = (mb << 1) as usize & 0x100;
        let (mut i0, mut o0) = child(s, offs, mbv0, mbv1, 0);
        let (mut i1, mut o1) = child(s, offs, mbv0, mbv1, 1);
        debug_assert!(i0 < LIT_ROW && i1 < LIT_ROW);
        let mut q0 = row[i0 & m] as u32;
        let mut q1 = row[i1 & m] as u32;
        let mut level = 0;
        while level < 8 {
            let mbv = (mb << 1) as usize & 0x100; // children's level
            let mbv2 = (mb << 2) as usize & 0x100; // grandchildren's level
                                                   // Grandchildren of child 0 and child 1.
            let (g00, _) = child(2 * s, o0, mbv, mbv2, 0);
            let (g01, _) = child(2 * s, o0, mbv, mbv2, 1);
            let (g10, _) = child(2 * s + 1, o1, mbv, mbv2, 0);
            let (g11, _) = child(2 * s + 1, o1, mbv, mbv2, 1);
            let (one, np) = r.step(p);
            row[idx & m] = np;
            s = 2 * s + one as usize;
            p = if one { q1 } else { q0 };
            idx = if one { i1 } else { i0 };
            offs = if one { o1 } else { o0 };
            let (c0, c1) = if one { (g10, g11) } else { (g00, g01) };
            mb <<= 1;
            level += 1;
            if level < 8 {
                // The grandchildren's `offs` (needed one level further on).
                let pm = mb as usize & 0x100;
                o0 = if pm == 0 { offs } else { 0 };
                o1 = if pm != 0 { offs } else { 0 };
                i0 = c0;
                i1 = c1;
                q0 = row[c0 & m] as u32;
                q1 = row[c1 & m] as u32;
            }
        }
        r.store(self);
        s as u32 - 0x100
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
        // lazippy's shipped direct-bits path parks the cursor at the end
        // once it reads into the padding; mirror it so `consumed` agrees.
        r.pos = r.pos.min(r.bytes.len());
        r.store(self);
        result
    }

    fn consumed(&self) -> usize {
        self.pos
    }
}

impl Rc<'_> {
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
pub(crate) struct LazippyWalks<'a, const FAN: bool>(pub(crate) RangeDecoder<'a>);

impl<'a, const FAN: bool> Walks for LazippyWalks<'a, FAN> {
    fn take(&mut self) -> Self {
        let parked = RangeDecoder::new(&PARKED).expect("5-byte zero header is a valid coder");
        Self(std::mem::replace(&mut self.0, parked))
    }

    fn put(&mut self, local: Self) {
        *self = local;
    }

    #[inline(always)]
    fn bit(&mut self, p: &mut u16) -> u32 {
        self.0.decode_bit(p)
    }

    #[inline(always)]
    fn literal(&mut self, row: &mut [u16; LIT_ROW]) -> u32 {
        if FAN {
            self.0.decode_literal_fanout(row)
        } else {
            let probs = &mut row[..0x300];
            let mut symbol = 1usize;
            while symbol < 0x100 {
                symbol = (symbol << 1) | self.0.decode_bit(&mut probs[symbol]) as usize;
            }
            symbol as u32 - 0x100
        }
    }

    #[inline(always)]
    fn matched_literal(&mut self, row: &mut [u16; LIT_ROW], match_byte: u32) -> u32 {
        if FAN {
            self.0.decode_matched_literal_fanout(row, match_byte)
        } else {
            let probs = &mut row[..0x300];
            let mut match_byte = match_byte;
            let mut symbol = 1usize;
            let mut offset: u32 = 0x100;
            while symbol < 0x100 {
                match_byte <<= 1;
                let match_bit = match_byte & offset;
                let bit = self
                    .0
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
            self.0.decode_tree_fanout::<N, false>(probs)
        } else {
            self.0.decode_bit_tree(probs)
        }
    }

    #[inline(always)]
    fn align(&mut self, probs: &mut [u16; 16]) -> u32 {
        if FAN {
            self.0.decode_tree_fanout::<16, true>(probs)
        } else {
            self.0.decode_reverse_bit_tree(probs)
        }
    }

    #[inline(always)]
    fn reverse_at(&mut self, probs: &mut [u16; 256], base: usize, bits: u32) -> u32 {
        if FAN {
            self.0.decode_reverse_fanout_at(probs, base, bits)
        } else {
            self.0
                .decode_reverse_bit_tree(&mut probs[base..base + (1usize << bits)])
        }
    }

    #[inline(always)]
    fn direct(&mut self, count: u32) -> u32 {
        self.0.decode_direct_bits(count)
    }

    fn consumed(&self) -> usize {
        self.0.consumed()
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
                let mut $rc = LazippyWalks::<true>(RangeDecoder::new($bytes).unwrap());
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
