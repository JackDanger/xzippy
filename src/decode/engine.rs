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

use super::rc::{Walks, LIT_ROW, TOP};
use super::window::Window;
use lazippy::error::LazippyResult;
#[cfg(test)]
use lazippy::range_coder::decoder::RangeDecoder;
use lazippy::range_coder::decoder::PROB_INIT;

use crate::error::{XzippyError, XzippyResult};

/// The trace gates hoist their env reads to a once-per-process check
/// (`std::env::var` takes the environ lock — a glibc CAS plus a String
/// allocation — per call; at the probe walk's symbol rate that read was
/// +120 instructions per byte on the aesr6 closing census's tool.bin row).
/// Unset = one atomic check per call; set = the same trace lines as before.
#[inline(always)]
fn trace_probe_value() -> u8 {
    static GATE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    let v = GATE.load(std::sync::atomic::Ordering::Relaxed);
    if v != 0 {
        return v;
    }
    let val = match std::env::var("XZIPPY_TRACE_PROBE").as_deref() {
        Ok("2") => 2u8,
        Ok("1") => 1u8,
        _ => 3u8,
    };
    GATE.store(val, std::sync::atomic::Ordering::Relaxed);
    val
}

fn trace_probe_enabled() -> bool {
    static GATE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    match GATE.load(std::sync::atomic::Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let on = std::env::var("XZIPPY_TRACE_PROBE").is_ok_and(|v| v == "1" || v == "2");
            GATE.store(if on { 2 } else { 1 }, std::sync::atomic::Ordering::Relaxed);
            on
        }
    }
}

#[inline(always)]
pub(crate) fn trace_chunkend_enabled() -> bool {
    static GATE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    match GATE.load(std::sync::atomic::Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let on = std::env::var("XZIPPY_TRACE_CHUNKEND").is_ok_and(|v| v == "1");
            GATE.store(if on { 2 } else { 1 }, std::sync::atomic::Ordering::Relaxed);
            on
        }
    }
}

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

/// The reference decoder's `LZMA_REQUIRED_INPUT_MAX`: with fewer chunk
/// bytes left than this, every symbol start runs the read-only dummy
/// projection first (`LzmaDec_TryDummy`), and a projection that would
/// read past the chunk's packed bytes ends the walk cleanly.
const TAIL_ZONE: usize = 20;

/// The dummy projection's window: reads and the produced length delegate
/// to the real window; the writes no-op (the projection must not move
/// the output — the C reference's TryDummy runs read-only).
struct ShadowWindow<'s, W: Window>(&'s mut W);

impl<W: Window> Window for ShadowWindow<'_, W> {
    fn get_byte(&self, dist: usize) -> u8 {
        self.0.get_byte(dist)
    }
    fn push_literal(&mut self, _byte: u8) {}
    fn repeat(&mut self, _dist: usize, _len: usize) -> LazippyResult<()> {
        Ok(())
    }
    fn out_len(&self) -> usize {
        self.0.out_len()
    }
    fn reset_dict(&mut self) {}
    fn copy_slice(&mut self, _bytes: &[u8]) {}
    type Cur<'a>
        = &'a mut W
    where
        Self: 'a;
    fn cursor(&mut self, _target: usize) -> Self::Cur<'_> {
        &mut *self.0
    }
}

/// `DIST_SPECIAL_INDEX[i]` / `DIST_SPECIAL_END[i]` give the reverse-tree
/// probability range that models slot `DIST_MODEL_START + i`.
const DIST_SPECIAL_INDEX: [usize; 10] = [0, 2, 4, 8, 12, 20, 28, 44, 60, 92];
const DIST_SPECIAL_END: [usize; 10] = [2, 4, 8, 12, 20, 28, 44, 60, 92, 124];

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
    /// A match copy clamped at the chunk's declared output boundary (the
    /// round-10 C1 stop rule): the reference decoder stops the LZMA2 chunk
    /// walk at the chunk's own unpacked size and carries the copy's
    /// remainder (`remainLen`) into the next chunk's start — the carry
    /// writes without any range-code reads there. Length 0 = no carry.
    match_remain_len: usize,
    match_remain_dist: usize,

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
    /// A `Vec` (not a `Box`), so the walk can hold a raw pointer to the
    /// rows across `&mut self` calls (a `Box` is retagged as unique).
    literal_probs: Vec<[u16; LIT_ROW]>,
}

impl Clone for Engine {
    /// The tail-zone projection's freeze: every mutable field copied (the
    /// adaptive tables, the LZ state machine, the reps, the pending-carry
    /// state) — the projection runs against `self` and the freeze over-
    /// writes it afterwards (the C reference's `LzmaDec_TryDummy` runs a
    /// const-copy of the state instead).
    fn clone(&self) -> Self {
        Self {
            lc_bits: self.lc_bits,
            lp_mask: self.lp_mask,
            pos_mask: self.pos_mask,
            pos: self.pos,
            state: self.state,
            reps: self.reps,
            end_marker: self.end_marker,
            match_remain_len: self.match_remain_len,
            match_remain_dist: self.match_remain_dist,
            is_match: self.is_match,
            is_rep: self.is_rep,
            is_rep0: self.is_rep0,
            is_rep1: self.is_rep1,
            is_rep2: self.is_rep2,
            is_rep0_long: self.is_rep0_long,
            dist_slots: self.dist_slots,
            dist_special: self.dist_special,
            dist_align: self.dist_align,
            len: self.len.clone(),
            rep_len: self.rep_len.clone(),
            literal_probs: self.literal_probs.clone(),
        }
    }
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
        let (lc, lp, pos_mask) = Self::split_props(props_byte);
        if lc + lp > 4 {
            return Err(XzippyError::backend(format!(
                "corrupted input data (LZMA2:4) — LZMA2 chunk props lc+lp must be at most 4, got {lc}+{lp}"
            )));
        }
        Ok(Self::assemble(lc, lp, pos_mask))
    }

    /// Build the engine from an LZMA1 coder props byte: `(pb*5 + lp)*9 + lc`.
    ///
    /// LZMA1 streams carry no `lc + lp <= 4` budget: the 7z spec's LZMA
    /// coder props byte splits the full lc/lp/pb space (every split valid
    /// up to the byte's own maximum of 224), and the reference decoder's
    /// `LzmaProps_Decode` takes them straight from the props (round-14 G1:
    /// 7zz's LZMA1 rows at `lc=4:lp=4`, `lc=8:lp=0`, … decode). The
    /// coherent gate lives only in [`Engine::new`], the LZMA2 path.
    ///
    /// # Errors
    /// [`XzippyError::Backend1`] when the props byte exceeds 224 (the
    /// reference's `SZ_ERROR_UNSUPPORTED` class, LZMA-family wording).
    pub(crate) fn new_lzma1(props_byte: u8) -> XzippyResult<Self> {
        let props_num = u32::from(props_byte);
        if props_num > (4 * 5 + 4) * 9 + 8 {
            return Err(XzippyError::backend1(
                "corrupted LZMA stream — coder props exceed the maximum encoding",
            ));
        }
        let (lc, lp, pos_mask) = Self::split_props(props_byte);
        Ok(Self::assemble(lc, lp, pos_mask))
    }

    /// `(lc, lp, pb_mask)` from the 7z LZMA props byte layout
    /// `props = (pb*5 + lp)*9 + lc`.
    fn split_props(props_byte: u8) -> (u32, u32, usize) {
        let props_num = u32::from(props_byte);
        let pb = props_num / (9 * 5);
        let rest = props_num - pb * 9 * 5;
        let lp = rest / 9;
        let lc = rest - lp * 9;
        (lc, lp, (1usize << pb).wrapping_sub(1))
    }

    /// The shared constructor body: the probability tables sized by the
    /// props' literal context (`lc + lp` rows over the `LIT_ROW` trees).
    fn assemble(lc: u32, lp: u32, pos_mask: usize) -> Self {
        Self {
            lc_bits: lc as u8,
            lp_mask: (1usize << lp).wrapping_sub(1),
            pos_mask,
            pos: 0,
            state: 0,
            reps: [0; REPS],
            end_marker: false,
            match_remain_len: 0,
            match_remain_dist: 0,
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
            literal_probs: vec![[PROB_INIT; LIT_ROW]; 1usize << (lc + lp)],
        }
    }

    /// Reset the probability model, state machine and reps — the LZMA2
    /// "reset state" chunk semantics (control `0xA0-0xBF`). The lc/lp/pb
    /// props carry over, and a clamped match copy's remainder carries with
    /// them: the reference decoder's `remainLen` is LZ-stream state, not
    /// chunk state..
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
    pub(crate) fn decode_chunk<C: Walks, W: Window>(
        &mut self,
        rc: &mut C,
        w: &mut W,
        target_len: usize,
    ) -> XzippyResult<()> {
        let mut local = rc.take();
        let mut cur = w.cursor(target_len);
        let result = self.decode_chunk_walk(&mut local, &mut cur, target_len);
        drop(cur);
        rc.put(local);
        result
    }

    #[inline(always)]
    fn decode_chunk_walk<C: Walks, W: Window>(
        &mut self,
        rc: &mut C,
        w: &mut W,
        target_len: usize,
    ) -> XzippyResult<()> {
        // The clamped match copy's remainder writes FIRST at this chunk's
        // start (the reference decoder's `remainLen` resume): a pure window
        // copy, no range-code reads. The write hands the following literal
        // its context (the `Hot` init reads the window's last byte), and
        // when the copy outlives this chunk's budget the carry persists for
        // the next chunk — the LZMA2 stop rule sizes the delivered prefix
        // the way 7zz's run does.
        if self.match_remain_len > 0 {
            let free = target_len.saturating_sub(w.out_len());
            let take = self.match_remain_len.min(free);
            if take > 0 {
                w.ensure_room();
                w.repeat(self.match_remain_dist, take)
                    .map_err(XzippyError::backend)?;
                self.pos += take;
            }
            self.match_remain_len -= take;
        }
        // The per-symbol state lives in locals for the whole chunk (the
        // probability stores through `self`'s tables would otherwise pin
        // it to memory), and the previous byte rides in a register: the
        // literal context of the next symbol needs it, and reading it back
        // from the window is a store-to-load forward on the critical path.
        let mut h = Hot {
            state: self.state as usize,
            pos: self.pos,
            prev: w.get_byte(0),
        };
        let r = self.walk_symbols(rc, w, target_len, &mut h);
        self.state = h.state as u8;
        self.pos = h.pos;
        r
    }

    #[inline(always)]
    fn walk_symbols<C: Walks, W: Window>(
        &mut self,
        rc: &mut C,
        w: &mut W,
        target_len: usize,
        h: &mut Hot,
    ) -> XzippyResult<()> {
        if self.end_marker && w.out_len() < target_len {
            return Err(XzippyError::backend(
                "end-of-stream marker before the declared size",
            ));
        }
        // After the carry copy, `Hot` reads its tail as the literal context.
        // The loop runs on the walk's own bound alone: the reference
        // decoder's `buf < bufLimit` condition does NOT end the walk at the
        // tail — there a flush-slack symbol can pull zero bytes and finish
        // the output from the register alone (their tail-zone loop runs on
        // `dicPos < limit` alone), so the exit decision rides the probe's
        // crossing test below, not a cursor check.
        while w.out_len() < target_len {
            w.ensure_room();
            rc.guard();
            // The tail-zone dummy projection (the C reference's
            // `LzmaDec_TryDummy`): with fewer than `LZMA_REQUIRED_INPUT_MAX`
            // (= 20) chunk bytes left, every symbol is projected READ-ONLY
            // first — the engine state is frozen and overwritten with the
            // freeze either way (their TryDummy runs a const copy of the
            // state), the rc rides a taken copy. A projection that crosses
            // the chunk's packed end never decodes: the walk ends cleanly
            // and the caller's chunk-level NEEDS_MORE rule refuses.
            if rc.tail_left() < TAIL_ZONE {
                // The probe runs on a CLONE of the walk's coder (the
                // native `Rc` and the lazippy wraps copy now: every
                // field packs); the walk's own rc stays untouched. The
                // engine freeze overwrites the state afterwards — the
                // projection's probability/reps mutations get discarded —
                // the C reference's `LzmaDec_TryDummy` runs a const state
                // copy exactly the same way.
                let frozen = self.clone();
                let mut probe_rc = rc.clone();
                probe_rc.clear_over_read();
                let probe_before = probe_rc.consumed();
                let rejected = {
                    let mut hp = Hot {
                        state: h.state,
                        pos: h.pos,
                        prev: h.prev,
                    };
                    let mut shadow = ShadowWindow(w);
                    let run = self.project_one(&mut probe_rc, &mut shadow, target_len, &mut hp);
                    run.is_err() || probe_rc.over_read()
                };
                // The reference's TryDummy tail: after the symbol's own walk
                // one more unconditional `NORMALIZE_CHECK` — a projection
                // whose trailing register is below TOP with no chunk bytes
                // left stops the walk there (their `return DUMMY_INPUT_EOF`
                // past `bufLimit`), even when no symbol bit reached the end.
                let rejected = rejected
                    || probe_rc.reads_past_chunk_end()
                    || probe_rc.range_now() < TOP && probe_rc.tail_left() == 0;
                *self = frozen;
                if trace_probe_enabled() {
                    eprintln!(
                        "[xzippy-probe] out={} tail_left={} rejected={} probe_bytes={} ofmax={} code_before={:08x} range_before={} hstate={} pos={} reps={:?} ism={} isr={}",
                        w.out_len(),
                        rc.tail_left(),
                        rejected,
                        probe_rc.consumed() - probe_before,
                        probe_rc.reads_past_chunk_end(),
                        rc.residual(),
                        rc.range_now(),
                        h.state,
                        h.pos,
                        self.reps,
                        self.is_match[h.state][h.pos & self.pos_mask],
                        self.is_rep[h.state]
                    );
                }
                probe_tables(self, h.state, h.pos & self.pos_mask);
                if rejected {
                    break;
                }
            }
            let pos_state = h.pos & self.pos_mask;
            let bit = rc.bit(&mut self.is_match[h.state][pos_state]);
            if bit == 0 {
                self.decode_literal::<C, W>(rc, w, h)?;
            } else {
                let rep_bit = rc.bit(&mut self.is_rep[h.state]);
                if rep_bit == 0 {
                    if self.decode_match::<C, W>(rc, w, pos_state, h, target_len)? {
                        self.end_marker = true;
                        if w.out_len() < target_len {
                            return Err(XzippyError::backend(
                                "end-of-stream marker before the declared size",
                            ));
                        }
                        break;
                    }
                } else {
                    self.decode_rep_match::<C, W>(rc, w, pos_state, h, target_len)?;
                }
                // `prev` is only read while `state < 7`, and a match or rep
                // leaves `state >= 7`: overwrite it so its old value is dead
                // on this path and the allocator need not keep it (it spilled).
                h.prev = 0;
            }
        }
        Ok(())
    }

    /// The one-symbol eos tail (the LZMA1 coder's mark-then-flush end).
    ///
    /// The reference decoder's `SzDecodeLzma` calls `LzmaDec_DecodeToDic`
    /// with `LZMA_FINISH_END` until the packed stream drains: on an
    /// `lzma:eos=on` archive the end-marker symbol and the range-coder
    /// flush live past the declared output, and their decode runs that one
    /// symbol with nothing left to write (`limit == dicPos`; the match
    /// arm's `rem == 0` pause). Only the end marker (`distance ==
    /// 0xFFFFFFFF` → their `remainLen = kMatchSpecLenStart`) reaches the
    /// finish check; a literal or rep match past the declared output is
    /// their `RETURN_NOT_FINISHED_FOR_FINISH` refusal class.
    ///
    /// The symbol runs against a shadow window (the writes no-op exactly
    /// like their `dicPos == limit` decode), with the same tail-zone probe
    /// gate the walk itself runs. Returns `Ok(true)` when the end marker
    /// was decoded — the strict residual rule then reads the flushed code
    /// register — and `Ok(false)` for any other symbol or a rejected
    /// probe (the caller's refusal class either way).
    pub(crate) fn decode_tail_symbol<C: Walks, W: Window>(
        &mut self,
        rc: &mut C,
        w: &mut W,
    ) -> XzippyResult<bool> {
        let mut h = Hot {
            state: self.state as usize,
            pos: self.pos,
            prev: w.get_byte(0),
        };
        if rc.tail_left() < TAIL_ZONE {
            let frozen = self.clone();
            let mut probe_rc = rc.clone();
            probe_rc.clear_over_read();
            let rejected = {
                let mut hp = Hot {
                    state: h.state,
                    pos: h.pos,
                    prev: h.prev,
                };
                let mut shadow = ShadowWindow(w);
                let run = self.project_one(&mut probe_rc, &mut shadow, h.pos, &mut hp);
                run.is_err() || probe_rc.over_read()
            };
            let rejected = rejected
                || probe_rc.reads_past_chunk_end()
                || probe_rc.range_now() < TOP && probe_rc.tail_left() == 0;
            *self = frozen;
            if rejected {
                return Ok(false);
            }
        }
        // The real symbol on the walk's own rc; the shadow window swallows
        // whatever it would write (their `dicPos == limit` decode).
        let mut local = rc.take();
        let marker = {
            let mut shadow = ShadowWindow(w);
            let pos_state = h.pos & self.pos_mask;
            let write_bound = h.pos;
            let bit = local.bit(&mut self.is_match[h.state][pos_state]);
            if bit == 0 {
                // A literal past the declared output: no decode (their
                // rem == 0 pause + the empty-input refusal).
                false
            } else {
                let rep_bit = local.bit(&mut self.is_rep[h.state]);
                if rep_bit == 0 {
                    self.decode_match(&mut local, &mut shadow, pos_state, &mut h, write_bound)?
                } else {
                    // A rep match past the declared output: no decode (a
                    // rep cannot follow the output-complete symbol).
                    false
                }
            }
        };
        self.state = h.state as u8;
        self.pos = h.pos;
        rc.put(local);
        Ok(marker)
    }

    /// The one-symbol read-only projection (the C reference's
    /// `LzmaDec_TryDummy` shape): runs the next symbol's full decode path
    /// against a shadow window (the writes no-op) on the caller's taken rc
    /// copy, within the caller-frozen engine state — the probabilities and
    /// the reps mutate during the run and the freeze overwrites them. The
    /// mid-symbol over-read guards count as the projection's reject (a
    /// symbol whose reads cross the chunk's packed end projects to their
    /// `DUMMY_INPUT_EOF`).
    fn project_one<C: Walks, W: Window>(
        &mut self,
        rc: &mut C,
        w: &mut W,
        target_len: usize,
        h: &mut Hot,
    ) -> XzippyResult<()> {
        let pos_state = h.pos & self.pos_mask;
        let bit = rc.bit(&mut self.is_match[h.state][pos_state]);
        if bit == 0 {
            self.decode_literal::<C, W>(rc, w, h)
        } else {
            let rep_bit = rc.bit(&mut self.is_rep[h.state]);
            if rep_bit == 0 {
                // The projection never lands the end-marker's delivered
                // state: their dummy reports the marker class to the walk
                // boundary, and the freeze discards it here anyway.
                self.decode_match::<C, W>(rc, w, pos_state, h, target_len)?;
            } else {
                self.decode_rep_match::<C, W>(rc, w, pos_state, h, target_len)?;
            }
            Ok(())
        }
    }

    #[inline(always)]
    fn decode_literal<C: Walks, W: Window>(
        &mut self,
        rc: &mut C,
        w: &mut W,
        h: &mut Hot,
    ) -> XzippyResult<()> {
        // `state < 7` exactly when the previous symbol was a literal, whose
        // byte is `h.prev`; after a match / rep the walk reads the window
        // (it needs the match byte from there anyway).
        // The state update is split by branch: each knows its state class.
        let byte = if h.state < LIT_STATES as usize {
            let sub = literal_sub_index(h.prev, h.pos, self.lp_mask, self.lc_bits);
            // 0..=3 -> 0, 4..=6 -> state - 3.
            h.state = h.state.saturating_sub(3);
            rc.literal(&mut self.literal_probs[sub]) as u8
        } else {
            let sub = literal_sub_index(w.get_byte(0), h.pos, self.lp_mask, self.lc_bits);
            let match_byte = w.get_byte(self.reps[0] as usize) as u32;
            // 7..=9 -> state - 3, 10..=11 -> state - 6.
            h.state -= if h.state < 10 { 3 } else { 6 };
            rc.matched_literal(&mut self.literal_probs[sub], match_byte) as u8
        };
        // The r9 pre-write guard is retired (the round-11 C1 pass-3): the
        // reference's real loop lands an in-symbol crossing's write (their
        // batch mechanics feed the fixed ≥ 20-byte reach); the zone's
        // dummy projection is the walk's only pre-write gate, and the walk
        // boundary (the probe’s crossing test + the NEEDS_MORE rule) ends the run.
        w.push_literal(byte);
        h.prev = byte;
        h.pos += 1;
        Ok(())
    }

    #[inline(always)]
    fn decode_match<C: Walks, W: Window>(
        &mut self,
        rc: &mut C,
        w: &mut W,
        pos_state: usize,
        h: &mut Hot,
        target_len: usize,
    ) -> XzippyResult<bool> {
        h.state = if h.state < LIT_STATES as usize { 7 } else { 10 };
        self.reps[3] = self.reps[2];
        self.reps[2] = self.reps[1];
        self.reps[1] = self.reps[0];

        let len = self.len.decode(pos_state, rc);

        let dist_state = dist_state_for(len);
        let slot = rc.tree::<DIST_SLOTS>(&mut self.dist_slots[dist_state]);
        probe_stage(rc, "match/slot");

        let mut dist: u32;
        if (slot as usize) < DIST_MODEL_START {
            dist = slot;
        } else {
            let limit = (slot >> 1) - 1;
            dist = (2u32 | (slot & 1)) << limit;
            let column = slot as usize - DIST_MODEL_START;
            if (slot as usize) < DIST_MODEL_END {
                let lo = DIST_SPECIAL_INDEX[column];
                // Footer tree of slot `4 + column` has `limit` levels:
                // `DIST_SPECIAL_END - DIST_SPECIAL_INDEX == 1 << limit`.
                debug_assert_eq!(DIST_SPECIAL_END[column] - lo, 1 << limit);
                dist += rc.reverse_at(&mut self.dist_special, lo, limit);
                probe_stage(rc, "match/footer");
            } else {
                probe_stage(rc, "match/pre-direct");
                dist += rc.direct(limit - ALIGN_BITS as u32) << ALIGN_BITS;
                probe_stage(rc, "match/direct");
                dist += rc.align(&mut self.dist_align);
                probe_stage(rc, "match/align");
            }
        }

        if dist == END_MARKER_DIST {
            return Ok(true);
        }
        // The r9 pre-write guard retired (as decode_literal's).
        self.reps[0] = dist;
        // The chunk-boundary clamp (the round-10 C1 stop rule): the
        // reference decoder stops the LZMA2 chunk walk at the chunk's own
        // unpacked size — a match copy that would cross writes only the
        // prefix and carries the rest in `remainLen`; the carry resumes at
        // the next chunk's entry (no range-code reads there). The loop
        // predicate leaves at least one byte free, so a crossing match
        // always lands a prefix.
        let end = w.out_len() + len as usize;
        if end > target_len {
            let take = target_len - w.out_len();
            w.repeat(dist as usize, take)
                .map_err(XzippyError::backend)?;
            h.pos += take;
            self.match_remain_len = end - target_len;
            self.match_remain_dist = dist as usize;
            return Ok(false);
        }
        w.repeat(dist as usize, len as usize)
            .map_err(XzippyError::backend)?;
        h.pos += len as usize;
        Ok(false)
    }

    #[inline(always)]
    fn decode_rep_match<C: Walks, W: Window>(
        &mut self,
        rc: &mut C,
        w: &mut W,
        pos_state: usize,
        h: &mut Hot,
        target_len: usize,
    ) -> XzippyResult<()> {
        let s = h.state;
        let lit = s < LIT_STATES as usize;
        if rc.bit(&mut self.is_rep0[s]) == 0 {
            if rc.bit(&mut self.is_rep0_long[s][pos_state]) == 0 {
                h.state = if lit { 9 } else { 11 };
                // A short rep is a 1-byte match at `reps[0]`.
                w.short_rep(self.reps[0] as usize)
                    .map_err(XzippyError::backend)?;
                h.pos += 1;
                return Ok(());
            }
        } else {
            let tmp: u32;
            if rc.bit(&mut self.is_rep1[s]) == 0 {
                tmp = self.reps[1];
            } else {
                if rc.bit(&mut self.is_rep2[s]) == 0 {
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

        h.state = if lit { 8 } else { 11 };
        let len = self.rep_len.decode(pos_state, rc);
        // The r9 pre-write guard retired (as decode_literal's).
        // The chunk-boundary clamp (as decode_match's): the crossing rep
        // writes the prefix into this chunk and carries the rest.
        let end = w.out_len() + len as usize;
        if end > target_len {
            let take = target_len - w.out_len();
            w.repeat(self.reps[0] as usize, take)
                .map_err(XzippyError::backend)?;
            h.pos += take;
            self.match_remain_len = end - target_len;
            self.match_remain_dist = self.reps[0] as usize;
            return Ok(());
        }
        w.repeat(self.reps[0] as usize, len as usize)
            .map_err(XzippyError::backend)?;
        h.pos += len as usize;
        Ok(())
    }
}

/// The stage trace of the tail-zone projection's sub-branches (the round-13
/// fork hunt's read-tally): env `XZIPPY_TRACE_PROBE=2` prints the
/// consumed/tail registers at each tree boundary of the projected symbol,
/// mirroring the C instrument's `[rd]` per-read transcript.
#[inline(always)]
fn probe_stage<C: Walks>(rc: &C, tag: &str) {
    if trace_probe_value() == 2 {
        eprintln!(
            "[pr] {} consumed={} tl={} ofmax={} rng={} code={:08x}",
            tag,
            rc.consumed(),
            rc.tail_left(),
            rc.reads_past_chunk_end(),
            rc.range_now(),
            rc.residual()
        );
    }
}

/// The fork-symbol's adaptive tables in the C's `GET_PROBS` order (the
/// round-13 python replay's inputs): printed before each tail-zone
/// projection when `XZIPPY_TRACE_PROBE=2`.
fn probe_tables(engine: &Engine, state: usize, pos_state: usize) {
    if trace_probe_value() != 2 {
        return;
    }
    let mut s = String::with_capacity(4096);
    s.push_str("[tables]");
    for p in engine.is_match[state] {
        s.push_str(&format!(" {}", p));
    }
    for &p in &engine.is_rep {
        s.push_str(&format!(" {}", p));
    }
    for &p in &engine.is_rep0 {
        s.push_str(&format!(" {}", p));
    }
    for row in &engine.is_rep0_long {
        for &p in row {
            s.push_str(&format!(" {}", p));
        }
    }
    for &p in &engine.is_rep1 {
        s.push_str(&format!(" {}", p));
    }
    for &p in &engine.is_rep2 {
        s.push_str(&format!(" {}", p));
    }
    for row in &engine.dist_slots {
        for &p in row {
            s.push_str(&format!(" {}", p));
        }
    }
    for &p in &engine.dist_special[..124] {
        s.push_str(&format!(" {}", p));
    }
    for &p in &engine.dist_align {
        s.push_str(&format!(" {}", p));
    }
    s.push_str(&format!(
        " | choice {} {} |",
        engine.len.choice[0], engine.len.choice[1]
    ));
    for row in &engine.len.low {
        for &p in row {
            s.push_str(&format!(" {}", p));
        }
    }
    for row in &engine.len.mid {
        for &p in row {
            s.push_str(&format!(" {}", p));
        }
    }
    for &p in &engine.len.high {
        s.push_str(&format!(" {}", p));
    }
    s.push_str(&format!(
        " ==match={} rep={} state={} ps={}",
        engine.is_match[state][pos_state], engine.is_rep[state], state, pos_state
    ));
    eprintln!("{}", s);
}

/// The per-symbol decoder state, held in locals for a whole chunk.
struct Hot {
    state: usize,
    pos: usize,
    /// The last byte written to the window (0 before the first); only
    /// read while `state < 7` (the previous symbol was a literal).
    prev: u8,
}

// ── Length + distance models ─────────────────────────────────────────────────

#[derive(Clone)]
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
    fn decode<C: Walks>(&mut self, pos_state: usize, rc: &mut C) -> u32 {
        if rc.bit(&mut self.choice[0]) == 0 {
            let low = &mut self.low[pos_state];
            let v = rc.tree::<LOW_SYMBOLS>(low);
            probe_stage(rc, "len/low");
            return v + MATCH_LEN_MIN as u32;
        }
        if rc.bit(&mut self.choice[1]) == 0 {
            let mid = &mut self.mid[pos_state];
            let v = rc.tree::<MID_SYMBOLS>(mid);
            probe_stage(rc, "len/mid");
            return v + MATCH_LEN_MIN as u32 + LOW_SYMBOLS as u32;
        }
        let v = rc.tree::<HIGH_SYMBOLS>(&mut self.high);
        probe_stage(rc, "len/high");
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
    // The walk's formula. lc = 0 is a *header-controlled* value (legal per
    // the LZMA2 spec): the shift is done on `usize`, where `>> 8` of a byte
    // is a plain 0 (on `u8` it would be an overflow shift, the UB the fuzz
    // harness once found in 7zippy's fuzz/container-parser).
    (prev as usize >> (8 - lc_bits as usize)) + ((pos & lp_mask) << lc_bits)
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

/// Walk-level differential gate: every walk this engine calls, through
/// xzippy's own [`super::rc::Rc`] and lazippy's fan-out walks, against
/// lazippy's single-bit chain (one `decode_bit` per level) from the same
/// random coder state over the same random table, including streams that
/// run past their end into the zero padding. Symbol, `range`, `code`,
/// `consumed` and every table slot (padding included) must match.
#[cfg(test)]
mod walk_tests {
    use super::super::rc::{LazippyWalks, Rc};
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

    /// Three coders in the identical random state: native, fan-out, chain.
    type Trio<'a> = (Rc<'a>, LazippyWalks<'a, true>, LazippyWalks<'a, false>);

    fn trio<'a>(rng: &mut Rng, bytes: &'a [u8]) -> Trio<'a> {
        let mut n = Rc::new(bytes).unwrap();
        let mut f = LazippyWalks::<true>::fanout(RangeDecoder::new(bytes).unwrap(), bytes.len());
        let mut c = LazippyWalks::<false>::fanout(RangeDecoder::new(bytes).unwrap(), bytes.len());
        for _ in 0..rng.below(48) {
            let p = rng.prob();
            let (mut a, mut b, mut d) = (p, p, p);
            let x = n.bit(&mut a);
            assert_eq!(x, f.bit(&mut b));
            assert_eq!(x, c.bit(&mut d));
        }
        (n, f, c)
    }

    fn same(t: &Trio, what: &str, case: usize) {
        let c = (t.2.rc.range(), t.2.rc.code(), t.2.rc.consumed());
        assert_eq!(t.0.regs(), c, "{what} case {case}: native coder");
        let f = (t.1.rc.range(), t.1.rc.code(), t.1.rc.consumed());
        assert_eq!(f, c, "{what} case {case}: fan-out coder");
    }

    macro_rules! check {
        ($rng:expr, $n:expr, $what:expr, $case:expr, |$w:ident, $t:ident| $call:expr) => {{
            let bytes = stream($rng);
            let mut t = trio($rng, &bytes);
            let t0 = table::<$n>($rng);
            let (mut ta, mut tb, mut tc) = (t0, t0, t0);
            let sa = {
                let ($w, $t) = (&mut t.0, &mut ta);
                $call
            };
            let sb = {
                let ($w, $t) = (&mut t.1, &mut tb);
                $call
            };
            let sc = {
                let ($w, $t) = (&mut t.2, &mut tc);
                $call
            };
            assert_eq!(sa, sc, "{} case {}: native symbol", $what, $case);
            assert_eq!(sb, sc, "{} case {}: fan-out symbol", $what, $case);
            same(&t, $what, $case);
            assert!(ta == tc, "{} case {}: native probabilities", $what, $case);
            assert!(tb == tc, "{} case {}: fan-out probabilities", $what, $case);
        }};
    }

    const CASES: usize = 20_000;

    #[test]
    fn walks_match_single_bit_chain() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for k in 0..CASES {
            check!(&mut rng, LIT_ROW, "literal", k, |w, t| w.literal(t));
            let mb = rng.below(256) as u32;
            check!(&mut rng, LIT_ROW, "matched", k, |w, t| w
                .matched_literal(t, mb));
            check!(&mut rng, LOW_SYMBOLS, "tree8", k, |w, t| w
                .tree::<LOW_SYMBOLS>(t));
            check!(&mut rng, HIGH_SYMBOLS, "tree256", k, |w, t| w
                .tree::<HIGH_SYMBOLS>(t));
            check!(&mut rng, DIST_SLOTS, "slot", k, |w, t| w
                .tree::<DIST_SLOTS>(t));
            check!(&mut rng, 16, "align", k, |w, t| w.align(t));
            let column = k % 10;
            let limit = ((DIST_MODEL_START + column) as u32 >> 1) - 1;
            let lo = DIST_SPECIAL_INDEX[column];
            assert_eq!(DIST_SPECIAL_END[column] - lo, 1 << limit);
            check!(&mut rng, 256, "footer", k, |w, t| w
                .reverse_at(t, lo, limit));
            let n = 1 + rng.below(26) as u32;
            check!(&mut rng, 1, "direct", k, |w, t| {
                let _ = t;
                w.direct(n)
            });
        }
    }

    /// The frame-local coder hands the caller's coder back exactly where the
    /// walk left it, on success and on the error exits.
    #[test]
    fn frame_local_coder_is_written_back() {
        let bytes = [0u8, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
        let mut engine = Engine::new(93).unwrap();
        let mut out = Vec::new();
        let mut w = super::super::window::RingWindow::new(&mut out, 1 << 16);
        // Garbage input: either it decodes 64 bytes or errors on a bad
        // distance; both exits must leave the advanced coder behind.
        let mut rc = Rc::new(&bytes).unwrap();
        let _ = engine.decode_chunk(&mut rc, &mut w, 64);
        assert!(rc.regs().2 > 5, "native coder not written back");
        let mut engine = Engine::new(93).unwrap();
        let mut out = Vec::new();
        let mut w = super::super::window::RingWindow::new(&mut out, 1 << 16);
        let mut rc = LazippyWalks::<true>::fanout(RangeDecoder::new(&bytes).unwrap(), bytes.len());
        let _ = engine.decode_chunk(&mut rc, &mut w, 64);
        assert!(rc.rc.consumed() > 5, "fan-out coder not written back");
    }
}
