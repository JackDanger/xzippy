//! LZMA decode engine driving xzippy's LZMA2 chunk decoder.
//!
//! Probability-update rules, state transitions, and distance math are ported
//! one-to-one from the proven reference decoder semantics (the `lzma-rust2`
//! /LZMA SDK rules 7zippy has oracle-tested since Phase 1), while the hot path
//! is driven by lazippy's public `RangeDecoder` bit machinery and `Dict`
//! window. Positions are window-relative: the walker tracks the bytes written
//! to the dictionary since the last LZMA2 dictionary reset and syncs the
//! engine with it per chunk, so uncompressed chunks advance the literal and
//! pos-state contexts exactly as the reference `LzDecoder` does.
//!
//! # Tree walks: lazippy's child fan-out (study/decode-fanout-adoption.md)
//!
//! Every multi-bit tree walk (normal + matched literal, length low/mid/high,
//! distance slot, distance footers, align) calls lazippy's public fan-out
//! walks on `RangeDecoder` (`decode_literal_fanout`,
//! `decode_matched_literal_fanout`, `decode_tree_fanout`,
//! `decode_reverse_fanout_at`): both children's probabilities load before the
//! current bit resolves and the bit selects the loaded *value* through
//! lazippy's asm `csel`/`cmovae`. No speculation, arithmetic bit-identical to
//! a `decode_bit` chain. Those walks need padded tables — literal rows are
//! `[u16; 0x400]`, `dist_special` is `[u16; 256]` — whose padding is only
//! ever loaded-and-discarded.
//!
//! The pre-adoption per-bit walks stay compiled as the `FAN = false`
//! instantiation: the differential tests' reference and the A/B arm of the
//! `dec_wall` instrument (`decode::decode_7z_single_bit_chain`).

use lazippy::decode::dict::Dict;
use lazippy::range_coder::decoder::RangeDecoder;
use lazippy::range_coder::decoder::PROB_INIT;

use crate::error::{XzippyError, XzippyResult};

const STATES: usize = 12;
const LIT_STATES: u8 = 7;
const POS_STATES_MAX: usize = 16;
const LOW_SYMBOLS: usize = 1 << 3;
const MID_SYMBOLS: usize = 1 << 3;
const HIGH_SYMBOLS: usize = 1 << 8;
const MATCH_LEN_MIN: usize = 2;
const DIST_STATES: usize = 4;
const DIST_SLOTS: usize = 64;
const DIST_MODEL_START: usize = 4;
const DIST_MODEL_END: usize = 14;
const ALIGN_BITS: usize = 4;
const REPS: usize = 4;

/// The all-distance-away code the model emits for the end-of-stream marker.
const END_MARKER_DIST: u32 = 0xFFFF_FFFF;

/// `DIST_SPECIAL_INDEX[i]` / `DIST_SPECIAL_END[i]` give the reverse-tree
/// probability range that models slot `DIST_MODEL_START + i`.
const DIST_SPECIAL_INDEX: [usize; 10] = [0, 2, 4, 8, 12, 20, 28, 44, 60, 92];
const DIST_SPECIAL_END: [usize; 10] = [2, 4, 8, 12, 20, 28, 44, 60, 92, 124];

/// Literal row: the `0x300`-slot literal tree plus the padding the fan-out
/// walk's last-level child loads read (and discard).
const LIT_ROW: usize = 0x400;

/// A valid 5-byte range-coder header: the placeholder parked in the caller's
/// `RangeDecoder` while the walk runs on its frame-local copy.
static PARKED_RC: [u8; 5] = [0; 5];

/// The decoder state: probability models, the LZMA state machine, and the
/// most-recent match distances.
pub(crate) struct Engine {
    lc_bits: u8,
    lp_mask: usize,
    pos_mask: usize,
    /// Window position since the last dictionary reset, for the literal and
    /// pos-state contexts. The reference decoder reads these contexts from
    /// the dictionary ring position; 7z LZMA2 dictionary sizes are multiples
    /// of 16 and every context mask is at most 15, so the two agree.
    pos: usize,

    state: u8,
    reps: [u32; REPS],
    end_marker: bool,

    is_match: [[u16; POS_STATES_MAX]; STATES],
    is_rep: [u16; STATES],
    is_rep0: [u16; STATES],
    is_rep1: [u16; STATES],
    is_rep2: [u16; STATES],
    is_rep0_long: [[u16; POS_STATES_MAX]; STATES],
    dist_slots: [[u16; DIST_SLOTS]; DIST_STATES],
    /// The ten footer reverse trees (124 live slots) padded to 256 for
    /// `decode_reverse_fanout_at`'s discarded last-level loads.
    dist_special: [u16; 256],
    dist_align: [u16; 1 << ALIGN_BITS],

    len: LengthCoder,
    rep_len: LengthCoder,
    literal_probs: Box<[[u16; LIT_ROW]]>,
}

impl Engine {
    /// Build the engine from a LZMA2 chunk props byte: `(pb*5 + lp)*9 + lc`.
    ///
    /// # Errors
    /// [`XzippyError::Backend`] when the props byte exceeds 224 or the
    /// `lc + lp` context budget is over 4 (reference `(LZMA2:3)/(LZMA2:4)`
    /// rejections).
    pub(crate) fn new(props_byte: u8) -> XzippyResult<Self> {
        let props_num = u32::from(props_byte);
        if props_num > (4 * 5 + 4) * 9 + 8 {
            return Err(XzippyError::backend(
                "corrupted input data (LZMA2:3) — LZMA2 chunk props exceed the maximum encoding",
            ));
        }
        let pb = props_num / (9 * 5);
        let rest = props_num - pb * 9 * 5;
        let lp = rest / 9;
        let lc = rest - lp * 9;
        if lc + lp > 4 {
            return Err(XzippyError::backend(format!(
                "corrupted input data (LZMA2:4) — LZMA2 chunk props lc+lp must be at most 4, got {lc}+{lp}"
            )));
        }
        Ok(Self {
            lc_bits: lc as u8,
            lp_mask: (1usize << lp).wrapping_sub(1),
            pos_mask: (1usize << pb).wrapping_sub(1),
            pos: 0,
            state: 0,
            reps: [0; REPS],
            end_marker: false,
            is_match: fresh2(),
            is_rep: fresh(),
            is_rep0: fresh(),
            is_rep1: fresh(),
            is_rep2: fresh(),
            is_rep0_long: fresh2(),
            dist_slots: fresh2(),
            dist_special: fresh(),
            dist_align: fresh(),
            len: LengthCoder::new(),
            rep_len: LengthCoder::new(),
            literal_probs: vec![[PROB_INIT; LIT_ROW]; 1usize << (lc + lp)].into_boxed_slice(),
        })
    }

    fn state_is_literal(&self) -> bool {
        self.state < LIT_STATES
    }

    /// Reset the probability model, state machine and reps — the LZMA2
    /// "reset state" chunk semantics (control `0xA0-0xBF`). The lc/lp/pb
    /// props carry over.
    pub(crate) fn reset(&mut self) {
        self.state = 0;
        self.reps = [0; REPS];
        self.end_marker = false;
        for probs in self.is_match.iter_mut().flat_map(|row| row.iter_mut()) {
            *probs = PROB_INIT;
        }
        for probs in self
            .is_rep
            .iter_mut()
            .chain(self.is_rep0.iter_mut())
            .chain(self.is_rep1.iter_mut())
            .chain(self.is_rep2.iter_mut())
        {
            *probs = PROB_INIT;
        }
        for row in self.is_rep0_long.iter_mut() {
            for p in row.iter_mut() {
                *p = PROB_INIT;
            }
        }
        for row in self.dist_slots.iter_mut() {
            for p in row.iter_mut() {
                *p = PROB_INIT;
            }
        }
        self.dist_special = fresh();
        self.dist_align = fresh();
        self.len.reset();
        self.rep_len.reset();
        for row in self.literal_probs.iter_mut() {
            *row = [PROB_INIT; LIT_ROW];
        }
    }

    /// Set the window position used for the literal and pos-state contexts.
    ///
    /// The walker drives this with the number of dictionary bytes written
    /// since the last LZMA2 dictionary reset (the reference decoder's
    /// `processedPos`, `Lzma2Dec.c`): LZMA chunks and uncompressed chunks
    /// both advance it, dict resets (`0x01`/`0xE0`) clear it. It is the
    /// position every ring-position context must read from — the engine's
    /// own per-op advances are relative to it.
    pub(crate) fn set_window_pos(&mut self, pos: usize) {
        self.pos = pos;
    }

    fn update_literal_state(&mut self) {
        self.state = if self.state <= 3 {
            0
        } else if self.state <= 9 {
            self.state - 3
        } else {
            self.state - 6
        };
    }

    fn update_match_state(&mut self) {
        self.state = if self.state < LIT_STATES { 7 } else { 10 };
    }

    fn update_long_rep_state(&mut self) {
        self.state = if self.state < LIT_STATES { 8 } else { 11 };
    }

    fn update_short_rep_state(&mut self) {
        self.state = if self.state < LIT_STATES { 9 } else { 11 };
    }

    /// Decode exactly `target_len` bytes into `out` for one LZMA2 chunk.
    ///
    /// `FAN` selects the tree walks: `true` is the production fan-out path,
    /// `false` the pre-adoption `decode_bit`-per-level reference. Both walk a
    /// frame-local copy of the coder, so `range`/`code`/`pos` stay in
    /// registers across symbols rather than round-tripping through the
    /// caller's struct at every walk boundary (lazippy measured +1.7% for this
    /// on its own); the coder is written back on every exit.
    ///
    /// # Errors
    /// [`XzippyError::Backend`] for distance corruption and for a chunk's
    /// end marker arriving before its declared size.
    pub(crate) fn decode_chunk<'a, const FAN: bool>(
        &mut self,
        rc: &mut RangeDecoder<'a>,
        dict: &mut Dict,
        out: &mut Vec<u8>,
        target_len: usize,
    ) -> XzippyResult<()> {
        let parked = RangeDecoder::new(&PARKED_RC).expect("5-byte zero header is a valid coder");
        let mut local = std::mem::replace(rc, parked);
        let result = self.decode_chunk_walk::<FAN>(&mut local, dict, out, target_len);
        *rc = local;
        result
    }

    #[inline(always)]
    fn decode_chunk_walk<const FAN: bool>(
        &mut self,
        rc: &mut RangeDecoder,
        dict: &mut Dict,
        out: &mut Vec<u8>,
        target_len: usize,
    ) -> XzippyResult<()> {
        while out.len() < target_len {
            if self.end_marker {
                return Err(XzippyError::backend(
                    "end-of-stream marker before the declared size",
                ));
            }
            let pos_state = self.pos & self.pos_mask;
            let bit = rc.decode_bit(&mut self.is_match[self.state as usize][pos_state]);
            if bit == 0 {
                self.decode_literal::<FAN>(rc, dict, out);
            } else {
                let rep_bit = rc.decode_bit(&mut self.is_rep[self.state as usize]);
                if rep_bit == 0 {
                    self.decode_match::<FAN>(rc, dict, out, pos_state)?;
                } else {
                    self.decode_rep_match::<FAN>(rc, dict, out, pos_state)?;
                }
            }
        }
        Ok(())
    }

    #[inline(always)]
    fn decode_literal<const FAN: bool>(
        &mut self,
        rc: &mut RangeDecoder,
        dict: &mut Dict,
        out: &mut Vec<u8>,
    ) {
        let sub = literal_sub_index(dict.get_byte(0), self.pos, self.lp_mask, self.lc_bits);
        let in_literal_state = self.state_is_literal();
        let reps0 = self.reps[0];
        let row = &mut self.literal_probs[sub];

        let byte = if in_literal_state {
            if FAN {
                rc.decode_literal_fanout(row) as u8
            } else {
                ref_walk::literal(rc, row)
            }
        } else {
            let match_byte = dict.get_byte(reps0 as usize) as u32;
            if FAN {
                rc.decode_matched_literal_fanout(row, match_byte) as u8
            } else {
                ref_walk::matched_literal(rc, row, match_byte)
            }
        };
        dict.push_literal(byte, out);
        self.pos += 1;
        self.update_literal_state();
    }

    #[inline(always)]
    fn decode_match<const FAN: bool>(
        &mut self,
        rc: &mut RangeDecoder,
        dict: &mut Dict,
        out: &mut Vec<u8>,
        pos_state: usize,
    ) -> XzippyResult<()> {
        self.update_match_state();
        self.reps[3] = self.reps[2];
        self.reps[2] = self.reps[1];
        self.reps[1] = self.reps[0];

        let len = self.len.decode::<FAN>(pos_state, rc);

        let dist_state = dist_state_for(len);
        let slot = if FAN {
            rc.decode_tree_fanout::<DIST_SLOTS, false>(&mut self.dist_slots[dist_state])
        } else {
            rc.decode_bit_tree(&mut self.dist_slots[dist_state])
        };

        let mut dist: u32;
        if (slot as usize) < DIST_MODEL_START {
            dist = slot;
        } else {
            let limit = (slot >> 1) - 1;
            dist = (2u32 | (slot & 1)) << limit;
            let column = slot as usize - DIST_MODEL_START;
            if (slot as usize) < DIST_MODEL_END {
                let lo = DIST_SPECIAL_INDEX[column];
                dist += if FAN {
                    // Footer tree of slot `4 + column` has `limit` levels:
                    // `DIST_SPECIAL_END - DIST_SPECIAL_INDEX == 1 << limit`.
                    rc.decode_reverse_fanout_at(&mut self.dist_special, lo, limit)
                } else {
                    rc.decode_reverse_bit_tree(&mut self.dist_special[lo..DIST_SPECIAL_END[column]])
                };
            } else {
                dist += rc.decode_direct_bits(limit - ALIGN_BITS as u32) << ALIGN_BITS;
                dist += if FAN {
                    rc.decode_tree_fanout::<{ 1 << ALIGN_BITS }, true>(&mut self.dist_align)
                } else {
                    rc.decode_reverse_bit_tree(&mut self.dist_align)
                };
            }
        }

        if dist == END_MARKER_DIST {
            self.end_marker = true;
            return Ok(());
        }
        self.reps[0] = dist;
        dict.repeat(dist as usize, len as usize, out)
            .map_err(XzippyError::backend)?;
        self.pos += len as usize;
        Ok(())
    }

    #[inline(always)]
    fn decode_rep_match<const FAN: bool>(
        &mut self,
        rc: &mut RangeDecoder,
        dict: &mut Dict,
        out: &mut Vec<u8>,
        pos_state: usize,
    ) -> XzippyResult<()> {
        if rc.decode_bit(&mut self.is_rep0[self.state as usize]) == 0 {
            if rc.decode_bit(&mut self.is_rep0_long[self.state as usize][pos_state]) == 0 {
                self.update_short_rep_state();
                // A short rep is a 1-byte match at `reps[0]`.
                dict.repeat(self.reps[0] as usize, 1, out)
                    .map_err(XzippyError::backend)?;
                self.pos += 1;
                return Ok(());
            }
        } else {
            let s = self.state as usize;
            let tmp: u32;
            if rc.decode_bit(&mut self.is_rep1[s]) == 0 {
                tmp = self.reps[1];
            } else {
                if rc.decode_bit(&mut self.is_rep2[s]) == 0 {
                    tmp = self.reps[2];
                } else {
                    tmp = self.reps[3];
                    self.reps[3] = self.reps[2];
                }
                self.reps[2] = self.reps[1];
            }
            self.reps[1] = self.reps[0];
            self.reps[0] = tmp;
        }

        self.update_long_rep_state();
        let len = self.rep_len.decode::<FAN>(pos_state, rc);
        let dist = self.reps[0];
        dict.repeat(dist as usize, len as usize, out)
            .map_err(XzippyError::backend)?;
        self.pos += len as usize;
        Ok(())
    }
}

// ── Length + distance models ─────────────────────────────────────────────────

struct LengthCoder {
    choice: [u16; 2],
    low: [[u16; LOW_SYMBOLS]; POS_STATES_MAX],
    mid: [[u16; MID_SYMBOLS]; POS_STATES_MAX],
    high: [u16; HIGH_SYMBOLS],
}

impl LengthCoder {
    fn new() -> Self {
        Self {
            choice: fresh(),
            low: fresh2(),
            mid: fresh2(),
            high: fresh(),
        }
    }

    fn reset(&mut self) {
        self.choice = fresh();
        self.low = fresh2();
        self.mid = fresh2();
        self.high = fresh();
    }

    /// Length decode, called once per match; inline so the coder stays in
    /// the frame-local registers (see [`Engine::decode_chunk`]).
    #[inline(always)]
    fn decode<const FAN: bool>(&mut self, pos_state: usize, rc: &mut RangeDecoder) -> u32 {
        if rc.decode_bit(&mut self.choice[0]) == 0 {
            let low = &mut self.low[pos_state];
            let v = if FAN {
                rc.decode_tree_fanout::<LOW_SYMBOLS, false>(low)
            } else {
                rc.decode_bit_tree(low)
            };
            return v + MATCH_LEN_MIN as u32;
        }
        if rc.decode_bit(&mut self.choice[1]) == 0 {
            let mid = &mut self.mid[pos_state];
            let v = if FAN {
                rc.decode_tree_fanout::<MID_SYMBOLS, false>(mid)
            } else {
                rc.decode_bit_tree(mid)
            };
            return v + MATCH_LEN_MIN as u32 + LOW_SYMBOLS as u32;
        }
        let v = if FAN {
            rc.decode_tree_fanout::<HIGH_SYMBOLS, false>(&mut self.high)
        } else {
            rc.decode_bit_tree(&mut self.high)
        };
        v + MATCH_LEN_MIN as u32 + LOW_SYMBOLS as u32 + MID_SYMBOLS as u32
    }
}

/// `len < DIST_STATES + MATCH_LEN_MIN` indexes by `len - MATCH_LEN_MIN`,
/// otherwise `DIST_STATES - 1`.
fn dist_state_for(len: u32) -> usize {
    if (len as usize) < DIST_STATES + MATCH_LEN_MIN {
        len as usize - MATCH_LEN_MIN
    } else {
        DIST_STATES - 1
    }
}

/// Literal sub-coder index: `(prev_byte >> (8 - lc)) | ((pos & lp_mask) << lc)`.
#[inline(always)]
fn literal_sub_index(prev: u8, pos: usize, lp_mask: usize, lc_bits: u8) -> usize {
    if lc_bits == 0 {
        // lc = 0 is a *header-controlled* value (legal per the LZMA2 spec);
        // the context low term is then 0 and `prev >> 8` would be an
        // overflow shift — real reachable UB the fuzz harness found (see
        // fuzz/crashes in 7zippy's fuzz/container-parser).
        return pos & lp_mask;
    }
    let low = (prev >> (8usize - lc_bits as usize)) as usize;
    low + ((pos & lp_mask) << lc_bits)
}

/// The pre-adoption literal walks, verbatim (one `decode_bit` per level over
/// the row's `0x300`-slot tree): the `FAN = false` reference.
mod ref_walk {
    use super::{RangeDecoder, LIT_ROW};

    #[inline(always)]
    pub(super) fn literal(rc: &mut RangeDecoder, row: &mut [u16; LIT_ROW]) -> u8 {
        let probs = &mut row[..0x300];
        let mut symbol = 1usize;
        while symbol < 0x100 {
            symbol = (symbol << 1) | rc.decode_bit(&mut probs[symbol]) as usize;
        }
        symbol as u8
    }

    #[inline(always)]
    pub(super) fn matched_literal(
        rc: &mut RangeDecoder,
        row: &mut [u16; LIT_ROW],
        match_byte: u32,
    ) -> u8 {
        let probs = &mut row[..0x300];
        let mut match_byte = match_byte;
        let mut symbol = 1usize;
        let mut offset: u32 = 0x100;
        while symbol < 0x100 {
            match_byte <<= 1;
            let match_bit = match_byte & offset;
            let bit = rc.decode_bit(&mut probs[(offset + match_bit + symbol as u32) as usize]);
            symbol = (symbol << 1) | bit as usize;
            offset &= (0u32.wrapping_sub(bit)) ^ !match_bit;
        }
        symbol as u8
    }
}

fn fresh<const N: usize>() -> [u16; N] {
    [PROB_INIT; N]
}

fn fresh2<const N: usize, const M: usize>() -> [[u16; N]; M] {
    [[PROB_INIT; N]; M]
}
#[cfg(test)]
mod lit_sub_tests {
    use super::literal_sub_index;

    /// The regression the fuzz harness found: lc = 0 must not shift by 8.
    #[test]
    fn lc_zero_has_no_context_low_term() {
        // lc = 0: index = pos & lp_mask only (no prev term).
        assert_eq!(literal_sub_index(0xFF, 0b1010, 0b11, 0), 0b10);
        assert_eq!(literal_sub_index(0x42, 0x1234, 0, 0), 0);
    }

    #[test]
    fn lc_matches_index_formula() {
        // lc = 4: (prev >> 4) + ((pos & mask) << 4); the low term occupies
        // the low lc bits, so with prev=0xAB/pos=0b0110: 0xA + 2<<4 = 42.
        assert_eq!(literal_sub_index(0xAB, 0b0110, 0b11, 4), 0xA + (0b10 << 4));
        // lc = 8 (border): full prev byte as context.
        assert_eq!(literal_sub_index(0xAB, 0x5, 0, 8), 0xAB);
        // lp_mask = 0 (lp = 0): high term contributes nothing at any lc.
        assert_eq!(literal_sub_index(0xAB, 7, 0, 4), 0xA);
    }
}

/// Walk-level differential gate (the lazippy `fanout_walks_match_single_bit_chain`
/// shape): every fan-out walk this engine calls runs against the
/// pre-adoption per-bit walk from the same random coder state over the same
/// random table, including streams that run past their end into the zero
/// padding. Symbol, `range`, `code`, `consumed` and every table slot
/// (padding included) must match.
#[cfg(test)]
mod fanout_tests {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
        /// A probability in the legal model range (bound < range).
        fn prob(&mut self) -> u16 {
            1 + self.below(2047) as u16
        }
    }

    /// Two coders in the identical random state over the same random stream.
    fn coder_pair<'a>(rng: &mut Rng, bytes: &'a [u8]) -> (RangeDecoder<'a>, RangeDecoder<'a>) {
        let mut a = RangeDecoder::new(bytes).unwrap();
        let mut b = RangeDecoder::new(bytes).unwrap();
        for _ in 0..rng.below(48) {
            let p = rng.prob();
            let (mut pa, mut pb) = (p, p);
            assert_eq!(a.decode_bit(&mut pa), b.decode_bit(&mut pb));
        }
        (a, b)
    }

    fn stream(rng: &mut Rng) -> Vec<u8> {
        // Short streams (5..=40 bytes) run the walks past the end into the
        // coder's zero padding; long ones never do.
        let len = if rng.below(4) == 0 {
            5 + rng.below(36)
        } else {
            256
        };
        let mut v: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        v[0] = 0;
        v
    }

    fn table<const N: usize>(rng: &mut Rng) -> [u16; N] {
        let mut t = [0u16; N];
        for p in t.iter_mut() {
            *p = rng.prob();
        }
        t
    }

    fn same_coder(a: &RangeDecoder, b: &RangeDecoder, what: &str, case: usize) {
        assert_eq!(a.range(), b.range(), "{what} case {case}: range");
        assert_eq!(a.code(), b.code(), "{what} case {case}: code");
        assert_eq!(a.consumed(), b.consumed(), "{what} case {case}: consumed");
    }

    fn tree_case<const N: usize, const REVERSE: bool>(rng: &mut Rng, case: usize) {
        let bytes = stream(rng);
        let (mut a, mut b) = coder_pair(rng, &bytes);
        let mut ta = table::<N>(rng);
        let mut tb = ta;
        let sa = a.decode_tree_fanout::<N, REVERSE>(&mut ta);
        let sb = if REVERSE {
            b.decode_reverse_bit_tree(&mut tb)
        } else {
            b.decode_bit_tree(&mut tb)
        };
        let what = format!("tree<{N},{REVERSE}>");
        assert_eq!(sa, sb, "{what} case {case}: symbol");
        same_coder(&a, &b, &what, case);
        assert_eq!(ta, tb, "{what} case {case}: probabilities");
    }

    const CASES: usize = 20_000;

    #[test]
    fn fanout_walks_match_pre_adoption_walks() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for case in 0..CASES {
            // Normal literal.
            {
                let bytes = stream(&mut rng);
                let (mut a, mut b) = coder_pair(&mut rng, &bytes);
                let mut ra = table::<LIT_ROW>(&mut rng);
                let mut rb = ra;
                let sa = a.decode_literal_fanout(&mut ra) as u8;
                let sb = ref_walk::literal(&mut b, &mut rb);
                assert_eq!(sa, sb, "literal case {case}: symbol");
                same_coder(&a, &b, "literal", case);
                assert!(ra == rb, "literal case {case}: probabilities");
            }
            // Matched literal against a random match byte.
            {
                let bytes = stream(&mut rng);
                let (mut a, mut b) = coder_pair(&mut rng, &bytes);
                let mut ra = table::<LIT_ROW>(&mut rng);
                let mut rb = ra;
                let mb = rng.below(256) as u32;
                let sa = a.decode_matched_literal_fanout(&mut ra, mb) as u8;
                let sb = ref_walk::matched_literal(&mut b, &mut rb, mb);
                assert_eq!(sa, sb, "matched case {case}: symbol (match byte {mb:#04x})");
                same_coder(&a, &b, "matched", case);
                assert!(ra == rb, "matched case {case}: probabilities");
            }
            // Length low/mid (8), length high (256), dist slot (64), align
            // (16, reverse) — the exact instantiations the engine calls.
            tree_case::<LOW_SYMBOLS, false>(&mut rng, case);
            tree_case::<HIGH_SYMBOLS, false>(&mut rng, case);
            tree_case::<DIST_SLOTS, false>(&mut rng, case);
            tree_case::<{ 1 << ALIGN_BITS }, true>(&mut rng, case);
            // Distance footers: all ten slots on one padded table.
            {
                let column = case % 10;
                let slot = (DIST_MODEL_START + column) as u32;
                let limit = (slot >> 1) - 1;
                let (lo, hi) = (DIST_SPECIAL_INDEX[column], DIST_SPECIAL_END[column]);
                assert_eq!(hi - lo, 1 << limit);
                let bytes = stream(&mut rng);
                let (mut a, mut b) = coder_pair(&mut rng, &bytes);
                let mut ta = table::<256>(&mut rng);
                let mut tb = ta;
                let sa = a.decode_reverse_fanout_at(&mut ta, lo, limit);
                let sb = b.decode_reverse_bit_tree(&mut tb[lo..hi]);
                assert_eq!(sa, sb, "footer slot {slot} case {case}: symbol");
                same_coder(&a, &b, "footer", case);
                assert!(ta == tb, "footer slot {slot} case {case}: probabilities");
            }
        }
    }

    /// The frame-local coder hands the caller's coder back exactly where the
    /// walk left it, on success and on the error exits.
    #[test]
    fn frame_local_coder_is_written_back() {
        let bytes = [0u8, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
        let mut rc = RangeDecoder::new(&bytes).unwrap();
        let mut engine = Engine::new(93).unwrap();
        let mut dict = Dict::new(1 << 16);
        let mut out = Vec::new();
        // Garbage input: either it decodes 64 bytes or errors on a bad
        // distance; both exits must leave the advanced coder behind.
        let _ = engine.decode_chunk::<true>(&mut rc, &mut dict, &mut out, 64);
        assert!(
            rc.consumed() > 5,
            "coder not written back: {}",
            rc.consumed()
        );
    }
}
