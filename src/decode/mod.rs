//! LZMA2 decoder — xzippy's own native chunk-orchestration (Phase 2).
//!
//! The 7z LZMA2 codec stores a 1-byte properties blob that encodes the
//! dictionary size. This module decodes that props byte and walks the
//! LZMA2 control-chunk stream directly, using lazippy's public primitives
//! for the heavy lifting: the `RangeDecoder` bit machinery and the `Dict`
//! sliding window. The LZMA state machine lives in `engine.rs`; the
//! uncompressed-chunk passthrough and reset semantics live here.
//!
//! Why not `lazippy::decode::lzma2::decode_lzma2`? Its delivered chunk walker
//! misreads the uncompressed-chunk size (little-endian instead of the format's
//! big-endian) and never rewinds the literal-context position on dict resets —
//! both format-level bugs in a crate this one does not own. The chunk loop
//! below matches the reference decoder (`LZMA2Dec.c`) semantics exactly.

use lazippy::error::LazippyError;
use lazippy::range_coder::decoder::RangeDecoder;

use crate::error::{XzippyError, XzippyResult};

mod engine;
use engine::trace_chunkend_enabled;
mod rc;
pub(crate) mod window;

use crate::decode::rc::Walks;

use engine::Engine;
use window::Window;

/// Map a [`LazippyError`] onto xzippy's own error type.
///
/// Truncation and invalid props keep their dedicated xzippy variants;
/// everything else lands in [`XzippyError::Backend`], where the Phase-1
/// wrapper's stream errors also surfaced.
fn map_lazippy_error(err: LazippyError) -> XzippyError {
    match err {
        LazippyError::Truncated => XzippyError::Truncated,
        LazippyError::InvalidProperties(b) => XzippyError::InvalidProperties(b),
        LazippyError::Io(io) => XzippyError::Io(io),
        other => XzippyError::Backend(other.to_string()),
    }
}

/// Decode the 7z LZMA2 properties byte into a dictionary size in bytes.
///
/// # Encoding (from 7z SDK `LZMA2Dec.c`):
/// - `b == 40` → `dict_size = 0xFFFF_FFFF`
/// - `b < 40`  → `dict_size = (2 | (b & 1)) << ((b >> 1) + 11)`
///
/// # Errors
/// Returns [`XzippyError::InvalidProperties`] if `b > 40`.
pub fn props_byte_to_dict_size(b: u8) -> XzippyResult<u32> {
    if b == 40 {
        return Ok(u32::MAX);
    }
    if b > 40 {
        return Err(XzippyError::InvalidProperties(b));
    }
    Ok((2u32 | (b as u32 & 1)) << ((b as u32 >> 1) + 11))
}

/// Decompress raw LZMA2 data using a 7z-style 1-byte props blob.
///
/// `props_bytes` must be exactly 1 byte: the LZMA2 properties byte
/// that encodes the dictionary size (see [`props_byte_to_dict_size`]).
/// `uncompressed_size` is the expected output length (read from the 7z
/// folder metadata).
///
/// # Errors
/// Returns an error if `props_bytes` is wrong length, props byte is invalid,
/// or the stream is corrupt.
pub fn decode_7z(
    input: &[u8],
    props_bytes: &[u8],
    uncompressed_size: u64,
) -> XzippyResult<Vec<u8>> {
    if props_bytes.len() != 1 {
        return Err(XzippyError::Backend(format!(
            "LZMA2 expects exactly 1 props byte, got {}",
            props_bytes.len()
        )));
    }
    // Validate the props byte first so out-of-range codes keep their
    // dedicated [`XzippyError::InvalidProperties`] shape.
    props_byte_to_dict_size(props_bytes[0])?;
    decode_with::<NATIVE, true>(input, props_bytes[0], uncompressed_size)
}

/// [`decode_7z`] through lazippy's ring [`lazippy::decode::dict::Dict`]
/// (every byte written to the ring, then flushed to the output) instead of
/// the output-backed window. Output and errors are identical by contract
/// (`src/tests/window_shapes.rs`); this exists as the differential tests'
/// reference and the A/B arm of the `dec_wall` instrument
/// (study/decode-output-window.md). Not a production path.
///
/// # Errors
/// Exactly those of [`decode_7z`].
#[doc(hidden)]
pub fn decode_7z_ring_window(
    input: &[u8],
    props_bytes: &[u8],
    uncompressed_size: u64,
) -> XzippyResult<Vec<u8>> {
    if props_bytes.len() != 1 {
        return Err(XzippyError::Backend(format!(
            "LZMA2 expects exactly 1 props byte, got {}",
            props_bytes.len()
        )));
    }
    props_byte_to_dict_size(props_bytes[0])?;
    decode_with::<NATIVE, false>(input, props_bytes[0], uncompressed_size)
}

/// [`decode_7z`] through the pre-adoption tree walks (one
/// `RangeDecoder::decode_bit` per tree level) instead of lazippy's fan-out
/// walks. Output and errors are identical by construction; this exists only
/// as the differential tests' reference and the A/B arm of the `dec_wall`
/// instrument (study/decode-fanout-adoption.md). Not a production path.
///
/// # Errors
/// Exactly those of [`decode_7z`].
#[doc(hidden)]
pub fn decode_7z_single_bit_chain(
    input: &[u8],
    props_bytes: &[u8],
    uncompressed_size: u64,
) -> XzippyResult<Vec<u8>> {
    if props_bytes.len() != 1 {
        return Err(XzippyError::Backend(format!(
            "LZMA2 expects exactly 1 props byte, got {}",
            props_bytes.len()
        )));
    }
    props_byte_to_dict_size(props_bytes[0])?;
    decode_with::<CHAIN, true>(input, props_bytes[0], uncompressed_size)
}

/// [`decode_7z`] through lazippy's public child fan-out walks
/// (`RangeDecoder::decode_literal_fanout` & co.) instead of xzippy's own
/// range decoder (`rc.rs`). Output and errors are identical by contract;
/// this is the A/B arm of the `ffi_anchor` bench and a differential
/// reference (study/ffi-anchor.md). Not a production path.
///
/// # Errors
/// Exactly those of [`decode_7z`].
#[doc(hidden)]
pub fn decode_7z_lazippy_fanout(
    input: &[u8],
    props_bytes: &[u8],
    uncompressed_size: u64,
) -> XzippyResult<Vec<u8>> {
    if props_bytes.len() != 1 {
        return Err(XzippyError::Backend(format!(
            "LZMA2 expects exactly 1 props byte, got {}",
            props_bytes.len()
        )));
    }
    props_byte_to_dict_size(props_bytes[0])?;
    decode_with::<FANOUT, true>(input, props_bytes[0], uncompressed_size)
}

/// Streamed [`decode_7z`]: the decode walks the production chunk stream
/// through the same engine and window semantics, but the decoded bytes go
/// to `out` incrementally (one `write_all` per LZMA2 chunk boundary /
/// dictionary reset), so the engine never holds the whole output — its
/// memory stays at window scale (the readable dictionary tail plus one
/// chunk's writes), where [`decode_7z`] materialises the member.
///
/// The bytes written are exactly [`decode_7z`]'s output, in order, on every
/// input (identity pinned with the whole-Vec route on the encode fixtures,
/// truncation shapes and error classes); a corrupt or truncated stream
/// fails the way [`decode_7z`] reports it, and a write failure surfaces the
/// underlying [`std::io::Error`].
///
/// # Errors
/// Returns [`XzippyError::InvalidProperties`] / [`XzippyError::Backend`] on
/// the same shapes [`decode_7z`] does, and [`XzippyError::Io`] when `out`
/// fails.
///
/// ```
/// let payload = b"hello lzma2 streaming";
/// let (props, stream) = xzippy::encode::encode_7z(payload, 1 << 16).unwrap();
/// let mut out = Vec::new();
/// xzippy::decode::decode_7z_streaming(&stream, &props, payload.len() as u64, &mut out).unwrap();
/// assert_eq!(out, payload);
/// ```
pub fn decode_7z_streaming<W: std::io::Write>(
    input: &[u8],
    props_bytes: &[u8],
    uncompressed_size: u64,
    out: &mut W,
) -> XzippyResult<()> {
    decode_7z_streaming_declared(
        input,
        props_bytes,
        uncompressed_size,
        uncompressed_size,
        out,
    )
}

/// [`decode_7z_streaming`] with an explicit folder-declared output meter.
///
/// `out_len` stays the walk's own stop bound (the caller's cut for the
/// bounded per-member extracted route); `folder_declared` is the folder's
/// real declared output the chunk headers may not exceed (the round-22 B4
/// meter: a flipped LZMA2 control inflating a chunk past the folder's
/// declaration refuses instead of riding the bound-cut clamp). A natural
/// walk passes the same value for both (`decode_7z_streaming` wraps this).
pub fn decode_7z_streaming_declared<W: std::io::Write>(
    input: &[u8],
    props_bytes: &[u8],
    uncompressed_size: u64,
    folder_declared: u64,
    out: &mut W,
) -> XzippyResult<()> {
    if props_bytes.len() != 1 {
        return Err(XzippyError::Backend(format!(
            "LZMA2 expects exactly 1 props byte, got {}",
            props_bytes.len()
        )));
    }
    let dict_len = props_byte_to_dict_size(props_bytes[0])? as usize;
    let out_len = usize::try_from(uncompressed_size)
        .map_err(|_| XzippyError::backend("LZMA2 uncompressed size does not fit this platform"))?;
    let folder_out = usize::try_from(folder_declared)
        .map_err(|_| XzippyError::backend("LZMA2 uncompressed size does not fit this platform"))?;
    let mut w = window::StreamingWindow::new(out, dict_len);
    decode_chunk_stream::<NATIVE, _>(input, out_len, folder_out, &mut w)?;
    w.finish().map_err(XzippyError::Io)
}

/// Short-staffed note: [`decode_7z_streaming`] derives the dictionary size
/// from the LZMA2 props byte. LZMA1's 7z coder properties are different: a
/// lc/lp/pb byte (the same (pb*5+lp)*9+lc formula LZMA2's props byte uses)
/// followed by a 4-byte little-endian dict size, and the dict size is
/// usually NOT a valid LZMA2 dict code. [`decode_lzma1_streaming`] is the
/// LZMA1-shaped entry: the raw LZMA1 rc stream driven through the same
/// engine the LZMA2 chunk walk runs, over one continuous range decoder
/// (LZMA1 has no chunk framing, and the LZMA2 grammar's 64 KiB packed cap
/// can't hold a solid LZMA1 body), the dictionary length explicit.
///
/// A mid-stream decoder failure leaves the delivered prefix in `out`
/// (the round-10 delivered-prefix salvage owes this entry its LZMA1 rows;
/// the sink sees every decoded fragment exactly as
/// [`decode_7z_streaming`]'s would).
///
/// # Errors
/// The walk's own errors; the caller's delivered prefix stays whatever
/// the walk wrote before refusing.
/// The LZMA1 window size normalization: 7zz's measured semantics
/// (round-15 H1, the reference's own sub-4 KiB clamp).
///
/// The 5-byte coder props' dictionary field is taken as-is above the
/// floor and clamped UP to `4096` when it is smaller — a zero field
/// clamps too (the forged-props class: on a window that covers the
/// stream's matches both 7zz builds accept `dict = 0`; on a stream with
/// matches past the 4 KiB floor both reject, so the clamp reproduces
/// both dispositions row-for-row). LZMA2 streams keep
/// [`props_byte_to_dict_size`] (the chunk-prop byte).
pub fn lzma1_window_size(raw: u32) -> XzippyResult<usize> {
    let clamped = raw.max(LZMA_DICT_SIZE_MIN);
    Ok(usize::try_from(clamped).unwrap_or(usize::MAX))
}

/// The reference's window floor: `LzmaDec` never sizes below 4096.
pub const LZMA_DICT_SIZE_MIN: u32 = 4096;

pub fn decode_lzma1_streaming<W: std::io::Write>(
    input: &[u8],
    props_byte: u8,
    raw_dict_len: usize,
    uncompressed_size: u64,
    out: &mut W,
) -> XzippyResult<()> {
    let dict_len = lzma1_window_size(raw_dict_len as u32)?;
    let out_len = usize::try_from(uncompressed_size)
        .map_err(|_| XzippyError::backend1("LZMA uncompressed size does not fit this platform"))?;
    // The engine on the LZMA1 props space: the LZMA2-only `lc+lp <= 4`
    // budget does not apply here (round-14 G1 — 7zz's LZMA1 rows decode
    // across the full lc/lp/pb split), and the constructor raises the
    // LZMA-family wording itself (`new_lzma1`'s Backend1 errors), so the
    // family map below only re-tags the walk's own LZMA2-worded carries.
    let mut engine = crate::decode::engine::Engine::new_lzma1(props_byte)?;
    engine.set_window_pos(0);
    // The LZMA1 rc stream starts with its own 5-byte rc-init block
    // (0x00 + 4 code bytes), which RangeDecoder::new validates and skips.
    let mut rc = rc::LazippyWalks::<true>::fanout(
        lazippy::range_coder::decoder::RangeDecoder::new(input)
            .map_err(|e| map_lzma1_family(XzippyError::backend(e)))?,
        input.len(),
    );
    let mut w = window::StreamingWindow::new(out, dict_len);
    let result = engine.decode_chunk(&mut rc, &mut w, out_len);
    if result.is_err() {
        // The round-8 flush shape: on any walk error the staged tail
        // reaches the caller's sink, so the streamed salvage's delivered
        // prefix is exactly the reference run's (the round-10 C3 rows).
        w.flush_on_err();
    }
    // The LZMA1 route's error family: the backend carry re-labels onto the
    // LZMA family at this entry (round-12 E1b: 7zz's LZMA1 row prints the
    // data-error class without the LZMA2 tag).
    match result.map_err(map_lzma1_family) {
        Ok(()) => {}
        Err(e) => return Err(e), // the walk's own refusal; the prefix already landed
    }
    // The LZMA stream's own end rule (LzmaDec.c's finish check: after the
    // decoder reaches dicLimit with no pending symbol, the range coder's
    // residual code must be zero — a flattened-tail corruption that decoded
    // byte-identical output still has nonzero carried bits, 7zz refuses
    // with Data Error). The residual is plain data on a clean encode: the
    // encoder's flush state.
    if rc.residual() != 0 {
        // The output-complete walk can leave the stream's own end marker
        // plus flush unconsumed: on an `lzma:eos=on` archive the marker
        // symbol lives past the declared output (the reference decoder's
        // `SzDecodeLzma` keeps calling with `LZMA_FINISH_END` until the
        // packed stream drains and requires the marker's
        // FINISHED_WITH_MARK status). One suppressed-write tail symbol
        // consumes it; any other symbol past the limit is that same
        // refusal class. The delivered prefix rides the sink either way
        // (the round-10 C2 rows' flush shape).
        match engine.decode_tail_symbol(&mut rc, &mut w) {
            Ok(true) if rc.residual() == 0 => {
                // The `lzma:eos=on` solid final-pack-byte class (round-25):
                // the marker landed clean, but the reference decoder's
                // FINISHED_WITH_MARK law reads the flush's own tail byte
                // before the code == 0 acceptance — the flip in the flush's
                // last byte decodes byte-perfect output yet lands a nonzero
                // folded register exactly where 7zz refuses Data Error
                // (both builds row-for-row). The drain-fold below rides the
                // same strict tail the non-eos arm's round-24 fold runs.
                let consumed = Walks::consumed(&rc);
                if range_walk_trailing_fold(&mut rc, consumed, input) != 0 {
                    w.flush_on_err();
                    return Err(XzippyError::Backend1(
                        "corrupted LZMA stream: range coder stream-end state is not zero"
                            .to_string(),
                    ));
                }
                w.finish().map_err(XzippyError::Io)?;
                return Ok(());
            }
            Ok(true) => {
                // The marker landed but the code register is dirty: their
                // post-marker `code != 0` finish check refuses.
                w.flush_on_err();
            }
            Ok(false) => w.flush_on_err(),
            Err(e) => {
                w.flush_on_err();
                return Err(map_lzma1_family(e));
            }
        }
        return Err(XzippyError::Backend1(
            "corrupted LZMA stream: range coder stream-end state is not zero".to_string(),
        ));
    }
    // The trailing-fold rule (the LZMA2 walk's own round-10 C2 law, the
    // round-24 r24-c rows): the reference decoder's finish folds ONE more
    // trailing normalize at the stream end — the pristine pack's dead
    // flush byte folds the code register to zero, while a flip in a
    // byte the walk never consumed lands a nonzero folded state exactly
    // where the reference refuses (the BCJ2 branch-stage class: the
    // mixer's sub-stream decodes carry no eos marker, so the fold only
    // rides the clean residual==0 end). The byte reads zero-padded past
    // the pack (a fully-consumed stream folds its own register).
    let consumed = Walks::consumed(&rc);
    if range_walk_trailing_fold(&mut rc, consumed, input) != 0 {
        w.finish().map_err(XzippyError::Io)?;
        return Err(XzippyError::Backend1(
            "corrupted LZMA stream: range coder trailing end state is not zero".to_string(),
        ));
    }
    // Flush the staging buffer BEFORE the end rule: the delivered prefix
    // rides the sink even when the end check refuses the run (the round-10
    // C2 rows deliver 7zz's FULL failing-run file set at the strict stop).
    w.finish().map_err(XzippyError::Io)?;
    Ok(())
}

/// One trailing range-normalization over the walk's unconsumed tail (the
/// reference decoder's finish fold): when the code register sits
/// mid-normalize (`range < TOP`), the fold reads the next packed byte
/// (zero-padded — consumable streams fold their own register) into the
/// code and shifts the range up. The returned code is the folded end
/// state; a nonzero value is the flip class the reference refuses.
fn range_walk_trailing_fold(
    rc: &mut rc::LazippyWalks<'_, true>,
    consumed: usize,
    input: &[u8],
) -> u32 {
    if Walks::range_now(rc) < rc::TOP {
        let b = if consumed < input.len() {
            input[consumed]
        } else {
            0
        };
        Walks::residual(rc) << 8 | b as u32
    } else {
        Walks::residual(rc)
    }
}

/// The LZMA1 route's error family: the backend carry re-labels onto the
/// LZMA family at the LZMA1 entry (the shim above).
fn map_lzma1_family(e: XzippyError) -> XzippyError {
    match e {
        XzippyError::Backend(msg) => XzippyError::Backend1(msg),
        other => other,
    }
}

/// Walk selectors for [`decode_with`]: xzippy's own range decoder (the
/// production path), lazippy's fan-out walks, lazippy's `decode_bit` chain.
const NATIVE: u8 = 2;
const FANOUT: u8 = 1;
const CHAIN: u8 = 0;

/// Allocate the output and pick the window shape: `FLAT` decodes straight
/// into the output (the dictionary's backing store is the decode
/// destination — every entry point here returns the whole output, so no
/// caller needs the window past the decode); `!FLAT` keeps lazippy's ring.
fn decode_with<const WALK: u8, const FLAT: bool>(
    input: &[u8],
    props_byte: u8,
    uncompressed_size: u64,
) -> XzippyResult<Vec<u8>> {
    let out_len = usize::try_from(uncompressed_size)
        .map_err(|_| XzippyError::backend("LZMA2 uncompressed size does not fit this platform"))?;
    let dict_len = props_byte_to_dict_size(props_byte).unwrap_or(0) as usize;
    // The flat window reserves the symbol room past the declared size up
    // front, so the last symbols never reallocate the whole output.
    let room = if FLAT { window::SYMBOL_ROOM } else { 0 };
    let mut out = Vec::with_capacity(out_len.min(1 << 28) + room);
    if FLAT {
        let mut w = window::FlatWindow::new(&mut out, dict_len);
        decode_chunk_stream::<WALK, _>(input, out_len, out_len, &mut w)?;
    } else {
        let mut w = window::RingWindow::new(&mut out, dict_len);
        decode_chunk_stream::<WALK, _>(input, out_len, out_len, &mut w)?;
    }
    Ok(out)
}

/// Walk the LZMA2 control-chunk stream and accumulate exactly
/// `uncompressed_size` bytes of output.
///
/// Control-byte semantics (from the reference `LZMA2Dec.c`):
///
/// | Control       | Chunk          | Action                                 |
/// |---------------|----------------|----------------------------------------|
/// | `0x00`        | End of stream  | terminates the stream                  |
/// | `0x01`        | Uncompressed   | resets the dictionary                  |
/// | `0x02`        | Uncompressed   | dictionary preserved                   |
/// | `0x80-0x9F`   | LZMA           | no reset                               |
/// | `0xA0-0xBF`   | LZMA           | reset state                            |
/// | `0xC0-0xDF`   | LZMA           | reset state + props                    |
/// | `0xE0-0xFF`   | LZMA           | reset everything (dict + state + props)|
fn decode_chunk_stream<const WALK: u8, W: Window>(
    input: &[u8],
    out_len: usize,
    folder_out: usize,
    w: &mut W,
) -> XzippyResult<()> {
    let result = decode_chunk_stream_walk::<WALK, W>(input, out_len, folder_out, w);
    if result.is_err() {
        // The walk stops at a symbol boundary, so the window's staged tail
        // is complete output: hand it to the sink before the error leaves
        // the walk. The reference decoder's caller holds the same partial
        // decode (7zz's failing extract writes the delivered prefix), and
        // the streamed targets fold/write fragments from it — 7zippy's
        // failing-run extract row (round 8). Sink failures stay captured;
        // the walk's own error surfaces unchanged.
        w.flush_on_err();
    }
    result
}

fn decode_chunk_stream_walk<const WALK: u8, W: Window>(
    input: &[u8],
    out_len: usize,
    folder_out: usize,
    w: &mut W,
) -> XzippyResult<()> {
    let mut engine: Option<Engine> = None;
    let mut pos = 0usize;
    // The walk's bound IS its declared output. Two walk shapes exit here:
    //  * a NATURAL end (the last chunk produced the declared bytes) — the
    //    stream must terminate with the 0x00 marker,
    //  * a BOUND CUT (the caller's declared size sits mid-stream — the
    //    per-member extract's bound): the walk stops at the cut and does
    //    NOT require the trailing marker.
    // An end marker arriving BEFORE the declared bytes stays an error in
    // exactly the shape it always was.
    let mut hit_marker = false;
    let mut bound_cut = false;
    let mut need_props = true;
    let mut need_dict_reset = true;
    // Window bytes written since the last dictionary reset: LZMA chunks and
    // uncompressed chunks both advance it, dict resets (0x01/0xE0) clear it.
    // This is the `processedPos` of the reference decoder — the position the
    // pos-state and literal contexts read from — mirrored into the engine
    // before each chunk decodes.
    let mut window_pos = 0usize;
    // The native coder decodes from a copy of each chunk followed by
    // `CHUNK_PAD` zero bytes, so its reads need no bounds checks (packed
    // chunks are at most 64 KiB; the copy is noise next to the decode).
    let mut padded: Vec<u8> = Vec::new();

    while w.out_len() < out_len {
        if pos >= input.len() {
            return Err(XzippyError::backend(
                "corrupted input data (LZMA2:0) — packed stream ends before the declared output",
            ));
        }
        let control = input[pos];
        pos += 1;

        if control == 0x00 {
            // The marker hit before the caller's declared bytes were
            // produced: the stream is short (corrupt) — same class as
            // before; a healthy stream's marker sits at the walk's end.
            hit_marker = true;
            break;
        }
        if control >= 0xE0 || control == 0x01 {
            // Dictionary reset: the window (and with it the literal-context
            // and pos-state positions, which count window bytes) rewinds.
            need_props = true;
            need_dict_reset = false;
            w.reset_dict();
            window_pos = 0;
        } else if need_dict_reset {
            return Err(XzippyError::backend(
                "corrupted input data (LZMA2:0) — stream must start with a dictionary reset",
            ));
        }
        if control >= 0x80 {
            if pos + 4 > input.len() {
                return Err(XzippyError::backend(
                    "corrupted input data (LZMA2:1) — chunk header exhausted by the packed stream end",
                ));
            }
            let unpacked: usize = (((control & 0x1F) as usize) << 16)
                + (u16::from_be_bytes([input[pos], input[pos + 1]]) as usize + 1);
            let packed: usize = u16::from_be_bytes([input[pos + 2], input[pos + 3]]) as usize + 1;
            pos += 4;

            if control >= 0xC0 {
                need_props = false;
                if pos >= input.len() {
                    return Err(XzippyError::backend(
                        "corrupted input data (LZMA2:1) — chunk props exhausted by the packed stream end",
                    ));
                }
                let props = input[pos];
                pos += 1;
                engine = Some(Engine::new(props)?);
            } else if need_props {
                return Err(XzippyError::backend(
                    "corrupted input data (LZMA2:1) — chunk expects props after a dictionary reset",
                ));
            } else if control >= 0xA0 {
                engine
                    .as_mut()
                    .expect("need_props cleared guarantees an engine exists")
                    .reset();
            }

            let engine = engine.as_mut().ok_or_else(|| {
                XzippyError::backend("corrupted LZMA2 chunk decoded without a props state")
            })?;
            if pos + packed > input.len() {
                return Err(XzippyError::backend(
                    "corrupted input data (LZMA2:1) — chunk payload exhausted by the packed stream end",
                ));
            }
            let chunk = &input[pos..pos + packed];
            pos += packed;
            // Clamp the chunk's target at the walk's declared output: a
            // caller bound inside the chunk stops the decode there instead
            // of walking the tail into range-coder damage (the per-member
            // extract's F1(b) bound; 7zz stops at the member's end).
            let full_target = w.out_len() + unpacked;
            let target = full_target.min(out_len).min(folder_out);
            let over_folder = full_target > folder_out;
            let cut_short = target < full_target;
            if cut_short {
                bound_cut = true;
            }
            engine.set_window_pos(window_pos);
            let out_before = w.out_len();
            let (consumed, residual, chunk_len, folded) = match WALK {
                NATIVE => {
                    padded.clear();
                    padded.extend_from_slice(chunk);
                    padded.resize(chunk.len() + rc::CHUNK_PAD, 0);
                    let mut rc = match rc::Rc::new_padded(&padded, chunk.len()) {
                        Some(rc) => rc,
                        // Same errors as lazippy's constructor.
                        None => {
                            return Err(map_lazippy_error(
                                RangeDecoder::new(chunk).err().expect("rejected header"),
                            ))
                        }
                    };
                    engine.decode_chunk(&mut rc, w, target)?;
                    (
                        rc::Walks::consumed(&rc),
                        rc::Walks::residual(&rc),
                        chunk.len(),
                        rc::Walks::folded_end(&mut rc),
                    )
                }
                FANOUT => {
                    let rc = RangeDecoder::new(chunk).map_err(map_lazippy_error)?;
                    let mut rc = rc::LazippyWalks::<true>::fanout(rc, chunk.len());
                    engine.decode_chunk(&mut rc, w, target)?;
                    (
                        rc::Walks::consumed(&rc),
                        rc::Walks::residual(&rc),
                        chunk.len(),
                        0,
                    )
                }
                _ => {
                    let rc = RangeDecoder::new(chunk).map_err(map_lazippy_error)?;
                    let mut rc = rc::LazippyWalks::<false>::fanout(rc, chunk.len());
                    engine.decode_chunk(&mut rc, w, target)?;
                    (
                        rc::Walks::consumed(&rc),
                        rc::Walks::residual(&rc),
                        chunk.len(),
                        0,
                    )
                }
            };
            // The folder-output refusal (round-22 B4, measured on the b1c
            // flip band + the ctrl grid, both reference builds in lockstep):
            // a chunk whose declared unpacked passes the folder's own
            // declared stream total refuses AFTER the chunk's decoded bytes
            // land (7zz decodes the chunk against the dest limit and raises
            // Data Error when the pack run ends short of the inflated
            // target; the clamp alone silently accepted). The r10
            // caller-bound cut keeps its silent face (folder_out sits at or
            // above the full target there).
            if over_folder {
                return Err(XzippyError::backend(
                    // 7zz's class face for this shape (round-22 B4, the E1
                    // grid) is Data Error; the phrase rides the wording for
                    // the class hooks.
                    "Data Error: corrupted LZMA2 chunk — chunk output exceeds the folder's declared output",
                ));
            }
            window_pos += unpacked;
            // Faithful to the reference read loop's `is_finished` check: after
            // the chunk the range coder must have consumed the chunk's packed
            // bytes. `lazippy::RangeDecoder` offers no final `normalize()`, and
            // the reference decoder's trailing normalize consumes at most one
            // more tail byte (`normalize` reads only while `range < TOP`), so
            // consumption one byte short is treated as synced.
            if !cut_short && consumed + 1 < chunk_len {
                return Err(XzippyError::backend(
                    "corrupted LZMA2 chunk: range coder did not consume the whole chunk",
                ));
            }
            // The reference decoder's stream-end rule: a chunk that completed
            // its declared output ends its range stream with a zero residual
            // code (the encoder's flush guarantee). A corrupted tail flips
            // the carried bits — the end state refuses exactly where the
            // reference decoder's strict finish refuses (the round-9 B3
            // rows: the tail flips whose decoded output stays pristine, so
            // nothing downstream can catch them). A bound cut leaves the
            // stream mid-decode by design and skips the check.
            if !cut_short && !hit_marker && residual != 0 {
                return Err(XzippyError::backend(
                    "corrupted LZMA2 chunk: range coder stream-end state is not zero",
                ));
            }
            // The caller-level NEEDS_MORE rule (the C reference's own
            // Lzma2Dec_DecodeToDic: `NEEDS_MORE_INPUT` with `packSize == 0`
            // breaks the chunk loop into its error state): the walk ended
            // cleanly with the chunk's packed bytes drained but the chunk's
            // declared output short — the input-exhaustion refusal fires
            // regardless of the range state, so a digest-less member's
            // benign-looking in-tail corruption still refuses (the round-11
            // C1 stop-point shape; delivered bytes stay landed).
            if !cut_short && !hit_marker && w.out_len() - out_before < unpacked {
                return Err(XzippyError::backend(
                    "corrupted input data (LZMA2:1) — chunk's packed bytes exhausted before \
                     its declared output",
                ));
            }
            // The last chunk's trailing-fold rule (the round-10 C2 row):
            // the second-to-last pack byte lies INSIDE the last chunk, and
            // the walk can leave it unconsumed (the encoder's flush makes
            // it don't-care). The reference decoder's finish rule folds ONE
            // trailing normalize at the stream end — a flip in that byte
            // folds a nonzero trailing state (refused) where the pristine
            // tail folds to zero. Only the terminator-adjacent chunk runs
            // it: the byte after the stream's final chunk is 0x00 by
            // definition, so the zero-pad read matches the real stream.
            if !cut_short
                && !hit_marker
                && residual == 0
                && folded != 0
                && pos < input.len()
                && input[pos] == 0
            {
                return Err(XzippyError::backend(
                    "corrupted LZMA2 chunk: range coder trailing end state is not zero",
                ));
            }
            if trace_chunkend_enabled() {
                eprintln!(
                    "[xzippy-chunkend] consumed={consumed} chunk_len={chunk_len} residual={residual} folded={folded} cut_short={cut_short} hit_marker={hit_marker} next0={}",
                    pos < input.len() && input[pos] == 0
                );
            }
        } else if control > 0x02 {
            return Err(XzippyError::backend(format!(
                "corrupted input data (LZMA2:2) — invalid LZMA2 control byte {control:#04x}"
            )));
        } else {
            // Uncompressed chunk: 16-bit big-endian size, raw bytes. 7zz
            // delivers the bytes that are present and refuses Data Error
            // when the pack ends short of the declared size (round-22
            // N1/re-break: the truncated `01 0c 30` stream writes its
            // present bytes and errors — ours used to refuse with nothing).
            if pos + 2 > input.len() {
                return Err(XzippyError::backend(
                    "corrupted input data (LZMA2:2) — uncompressed chunk size exhausted by the packed stream end",
                ));
            }
            let size = u16::from_be_bytes([input[pos], input[pos + 1]]) as usize + 1;
            pos += 2;
            let remaining = out_len - w.out_len();
            let take = size.min(remaining);
            let avail = input.len() - pos;
            let write = take.min(avail);
            w.copy_slice(&input[pos..pos + write]);
            pos += size;
            // Present bytes count for the pos-state/literal contexts like
            // any decoded byte (`LzDecoder::copy_uncompressed`).
            window_pos += write;
            if write < size {
                bound_cut = true;
                if avail < size {
                    // The pack ends inside the chunk's declared body (7zz's
                    // needs-more-input face: deliver-then-error).
                    return Err(XzippyError::backend(
                        "corrupted input data (LZMA2:1) — chunk's packed bytes exhausted before \
                         its declared output",
                    ));
                }
                // The caller-bound cut: the member's span ends inside the
                // chunk (the r10 F1(b) face) — silent, by design.
            }
        }
    }

    // The stream must terminate with the 0x00 end marker once the declared
    // output has been produced.
    if hit_marker || !bound_cut {
        if hit_marker {
            // A marker below the declared size: the stream is short.
            return Err(XzippyError::backend(
                "corrupted input data: LZMA2 end marker before the declared size",
            ));
        }
        // The walk completed the whole declared output in chunks that ran
        // to their own ends: the stream must terminate with 0x00.
        if pos >= input.len() || input[pos] != 0x00 {
            return Err(XzippyError::backend(
                "LZMA2 stream lacks the terminating byte or continues past the declared size",
            ));
        }
    }
    // bound-cut walks exit mid-stream by design (the caller's bound sit in
    // a chunk's interior); everything after the cut is unconsumed input.

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Walk a self-contained LZMA2 chunk stream and collect its control
    /// bytes, so shape-sensitive tests can assert the chunk layout the
    /// writer produced.
    fn chunk_controls(stream: &[u8]) -> Vec<u8> {
        let mut controls = Vec::new();
        let mut pos = 0usize;
        while pos < stream.len() {
            let control = stream[pos];
            pos += 1;
            controls.push(control);
            if control == 0x00 {
                break;
            }
            if control >= 0x80 {
                let packed = u16::from_be_bytes([stream[pos + 2], stream[pos + 3]]) as usize + 1;
                pos += 4;
                if control >= 0xC0 {
                    pos += 1;
                }
                pos += packed;
            } else {
                let size = u16::from_be_bytes([stream[pos], stream[pos + 1]]) as usize + 1;
                pos += 2;
                pos += size;
            }
        }
        controls
    }

    #[test]
    fn props_byte_zero_gives_4kib() {
        assert_eq!(props_byte_to_dict_size(0).unwrap(), 4096);
    }

    #[test]
    fn props_byte_12_gives_256kib() {
        assert_eq!(props_byte_to_dict_size(12).unwrap(), 262144);
    }

    #[test]
    fn props_byte_40_gives_u32_max() {
        assert_eq!(props_byte_to_dict_size(40).unwrap(), u32::MAX);
    }

    #[test]
    fn props_byte_41_is_invalid() {
        assert!(props_byte_to_dict_size(41).is_err());
    }

    #[test]
    fn decode_7z_rejects_wrong_props_length() {
        let err = decode_7z(&[], &[13, 0, 0, 0, 0], 0).unwrap_err();
        assert!(matches!(err, XzippyError::Backend(_)));
    }

    #[test]
    fn decode_7z_rejects_props_over_40() {
        let err = decode_7z(&[], &[41], 0).unwrap_err();
        assert!(matches!(err, XzippyError::InvalidProperties(41)));
    }

    /// Decompress an empty stream: the sole `0x00` end marker with zero
    /// declared output is a valid empty LZMA2 stream.
    #[test]
    fn decodes_empty_stream() {
        let out = decode_7z(&[0x00], &[12], 0).unwrap();
        assert!(out.is_empty());
    }

    /// Hand-built uncompressed-chunk stream (control `0x01`, dict reset,
    /// 16-bit LE size, raw bytes, `0x00` terminator).
    #[test]
    fn decodes_uncompressed_chunk_stream() {
        let data: Vec<u8> = (0..1200u32).map(|i| (i % 251) as u8).collect();
        let mut stream = vec![0x01];
        stream.extend((data.len() as u16 - 1).to_be_bytes());
        stream.extend_from_slice(&data);
        stream.push(0x00);

        let out = decode_7z(&stream, &[12], data.len() as u64).unwrap();
        assert_eq!(out, data);
    }

    /// Cutting the stream before the chunk payload refuses in the r11/N1
    /// wording class — the decoded bytes of the chunk that fit keep landing
    /// (7zz writes the present bytes and reports Data Error; the r22-N1
    /// repair), so the refusal is no longer the plain `Truncated` shape.
    #[test]
    fn truncated_uncompressed_chunk_refuses_in_pack_exhausted_class() {
        let mut stream = vec![0x01];
        stream.extend(1199u16.to_be_bytes());
        stream.extend(std::iter::repeat_n(0xABu8, 1200));
        stream.push(0x00);

        let err = decode_7z(&stream[..8], &[12], 1200).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("packed bytes exhausted") || matches!(err, XzippyError::Truncated),
            "unexpected error class: {err}"
        );
    }

    /// A missing `0x00` end marker after the declared output is an error.
    #[test]
    fn missing_end_marker_is_an_error() {
        let data = vec![b'x'; 100];
        let mut stream = vec![0x01];
        stream.extend(99u16.to_le_bytes());
        stream.extend_from_slice(&data);
        // No terminating 0x00.

        assert!(decode_7z(&stream, &[12], 100).is_err());
    }

    /// The trailing-fold rule on the LZMA1 streamed walk (the round-24
    /// r24-c BCJ2 branch-stage class): the reference decoder's finish
    /// folds ONE more trailing normalize at the stream end; the
    /// encoder's flush guarantee keeps the pristine dead byte's fold at
    /// zero, while a flip in a byte the walk never consumed lands a
    /// nonzero folded end state — the reference refuses with Data Error
    /// even though the decoded output stays byte-perfect.
    ///
    /// Those bytes are committed at `tests/lzma1-bcj2-branch-substream.lzma1`
    /// (4,026 packed bytes = a real 7zz `-m3=LZMA:d=64k` BCJ2 branch
    /// sub-stream): its decoded token stream completes at 0x0A60 bytes
    /// leaving the final flush byte unconsumed (`range < TOP` at the
    /// end), so the flipped byte only perturbs the fold — no writer-built
    /// stream produces this shape because our encoder normalizes to the
    /// TOP boundary at stream end.
    #[test]
    fn lzma1_unconsumed_trailing_flips_refuse_nonzero_fold() {
        let stream = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/lzma1-bcj2-branch-substream.lzma1"
        ));
        const OUT_LEN: u64 = 9824;
        let pristine: Vec<u8> = stream.to_vec();
        let decoded_len = {
            let mut out: Vec<u8> = Vec::new();
            crate::decode::decode_lzma1_streaming(&pristine, 0x5d, 1 << 16, OUT_LEN, &mut out)
                .expect("the pristine branch sub-stream decodes");
            out.len() as u64
        };
        assert_eq!(decoded_len, OUT_LEN, "fixture content changed");

        // The flip at the dead last byte: the decoded output stays
        // byte-perfect, but the folded end state is nonzero — refuse.
        let mut flipped = pristine.clone();
        let dead = flipped.len() - 1;
        flipped[dead] ^= 0x02;
        let err = crate::decode::decode_lzma1_streaming(
            &flipped,
            0x5d,
            1 << 16,
            OUT_LEN,
            &mut Vec::new(),
        )
        .expect_err("a flipped unconsumed trailing byte refuses at the fold");
        assert!(
            err.to_string()
                .contains("range coder trailing end state is not zero"),
            "unexpected error class: {err}"
        );

        // Zero-padded face: with the pristine last byte (0x00) the fold
        // lands at zero — the reference accepts the stream. (The padded
        // byte reads past the pack's flush; the fold consumes one byte,
        // the reference's own finish shape.)
        let mut padded = pristine.clone();
        padded.push(0x00);
        crate::decode::decode_lzma1_streaming(&padded, 0x5d, 1 << 16, OUT_LEN, &mut Vec::new())
            .expect("a zero trailing byte folds to the clean state");
    }

    /// lzma-rust2's writer produces real chunk streams; the native decoder
    /// must eat them byte-exactly, including multi-chunk streams that force
    /// LZMA state and dictionary resets between 512 KiB chunks.
    #[test]
    fn decodes_wrapper_written_multi_chunk_stream() {
        // fixtures::mixed runs + dict code 16 ↔ 1 MiB window so cross-chunk
        // back-references go through lazippy's persistent dictionary.
        let input = crate::tests::fixtures::mixed(2 * 512 * 1024 + 1234);
        let mut opts = lzma_rust2::Lzma2Options::with_preset(6);
        opts.chunk_size = std::num::NonZeroU64::new(512 * 1024);
        opts.lzma_options.dict_size = 1 << 20;
        use std::io::Write;
        let mut writer = lzma_rust2::Lzma2Writer::new(Vec::new(), opts);
        writer.write_all(&input).unwrap();
        let stream = writer.finish().unwrap();

        let decoded = decode_7z(&stream, &[16], input.len() as u64).unwrap();
        assert_eq!(decoded, input);
    }

    /// The regression behind the 7zz interop failure on the squishy census:
    /// 7zz (`-mx=5 -md=1m`) emits dict-preserving uncompressed chunks
    /// (control `0x02`) whenever a stretch is incompressible (data.parquet,
    /// tool.bin, movie.mp4), then resumes LZMA at the next chunk with the
    /// pos-state/literal contexts advanced across the raw bytes. The engine
    /// position used to stay frozen across `0x02` chunks, so the following
    /// LZMA chunk read its contexts at the wrong position and landed on a
    /// garbage match distance. Chunk size 131073 (≡ 1 mod 4) makes the shift
    /// visible in the 2-bit pb contexts preset 6 encodes.
    ///
    /// Note this writer-built shape alone cannot exhibit the 7zz failure:
    /// `write_uncompressed` always requests a state reset afterwards, and a
    /// fresh-prob resume tolerates a constant position offset (every
    /// (state, pos_state) prob cell pair stays isomorphic). The trained
    /// resume 7zz actually writes (`0x80` right after `0x02`) is pinned by
    /// the `decodes_7zz_stream_with_uncompressed_chunk_then_trained_resume`
    /// test below.
    #[test]
    fn uncompressed_chunk_advances_position_for_following_lzma_chunks() {
        use std::io::Write;
        // Long compressible prefix, then enough incompressible data for
        // several (≥ 2) uncompressed chunks, then compressible data again so
        // real LZMA chunks resume after the passthrough run.
        let mut input = crate::tests::fixtures::sequential(770_000);
        input.extend(crate::tests::fixtures::random_seeded(461_000));
        input.extend(crate::tests::fixtures::sequential(200_000));

        let mut opts = lzma_rust2::Lzma2Options::with_preset(6);
        opts.chunk_size = std::num::NonZeroU64::new(131_073);
        opts.lzma_options.dict_size = 1 << 20;
        let mut writer = lzma_rust2::Lzma2Writer::new(Vec::new(), opts);
        writer.write_all(&input).unwrap();
        let stream = writer.finish().unwrap();

        // The exact shape this guards against: a dict-preserving
        // uncompressed chunk followed by LZMA chunks that resume the walk.
        // (The writer signals a state reset after the run — `0xA0..0xBF` —
        // while 7zz resumes with plain `0x80`; the state reset is exactly
        // why this shape alone cannot catch the freeze.)
        let controls = chunk_controls(&stream);
        let first_02 = controls
            .iter()
            .position(|&c| c == 0x02)
            .expect("writer should emit 0x02 chunks for the incompressible stretch");
        controls[first_02..]
            .iter()
            .position(|&c| c >= 0x80)
            .expect("an LZMA chunk must resume after the uncompressed run");

        let decoded = decode_7z(&stream, &[16], input.len() as u64).unwrap();
        assert_eq!(decoded, input);
    }

    /// The 7zz interop regression, pinned with a real 7zz-written stream.
    ///
    /// 7-Zip 25.x, `a -t7z -m0=lzma2 -md=1m -mx=5 -mmt=1` over an input of
    /// [compressible][~64 KiB incompressible][compressible] produces the
    /// census-failing shape: a compressible `0xE1` chunk (props byte 93 →
    /// lc=3 lp=0 pb=2), a dict-preserving uncompressed `0x02` chunk, then a
    /// `0x80` chunk whose range-coded bits assume the probability tables as
    /// they stood across the raw bytes. Those bytes are committed at
    /// `tests/lzma2-7zz-uncompressed-resume.lzma2` (99,026 packed bytes,
    /// 158,000 unpacked) because no writer-built stream can produce it: the
    /// wrapper encoder state-resets after every uncompressed chunk, and a
    /// fresh-prob resume stays byte-exact even with a frozen position
    /// (constant pos_state shift = prob-cell isomorphism). With the frozen
    /// position this exact stream decoded to "distance ... exceeds available
    /// window"; the reference decoder agrees on the full content.
    #[test]
    fn decodes_7zz_stream_with_uncompressed_chunk_then_trained_resume() {
        use std::io::Read as _;
        let stream = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/lzma2-7zz-uncompressed-resume.lzma2"
        ));

        // The proven reference decodes the fixture to a fixed length; derive
        // it at runtime so the assertion survives a re-pinned fixture.
        let dict_size = props_byte_to_dict_size(0x0b).unwrap();
        let mut expected = Vec::new();
        lzma_rust2::Lzma2Reader::new(&stream[..], dict_size, None)
            .read_to_end(&mut expected)
            .unwrap();
        assert_eq!(expected.len(), 158_000, "fixture content changed");

        let decoded = decode_7z(stream, &[0x0b], expected.len() as u64).unwrap();
        assert_eq!(decoded, expected);
    }

    /// A truncated real chunk stream refuses in the LZMA2:1 pack-exhausted
    /// class (the round-23 N1 residual: 7zz reads the cut as Data Error, so
    /// the wording face rides "corrupted input data" instead of plain
    /// `Truncated`).
    #[test]
    fn truncated_real_stream_refuses_in_pack_exhausted_class() {
        let input = crate::tests::fixtures::sequential(4096);
        let (props, stream) = crate::encode::encode_7z(&input, 1 << 16).unwrap();
        // Chop past the chunk header (5 bytes: control + 2 sizes + props is
        // header-only for dict-reset chunks; 64 leaves packed data cut).
        let err = decode_7z(&stream[..stream.len() / 2], &props, input.len() as u64).unwrap_err();
        assert!(
            err.to_string().contains("corrupted input data"),
            "unexpected error class: {err}"
        );
    }

    /// The round-25 class: the LZMA1-with-EOS solid final pack byte.
    ///
    /// Recipe (7zz-crafted `-m0=lzma:lc=0:lp=4:pb=0:eos=on:d=64k`, one
    /// 257-byte member, 77-byte pack): the STREAMED entry consumes the
    /// whole pack. The reference decoder's FINISHED_WITH_MARK law reads
    /// the flush's own tail byte before the code == 0 acceptance, so a
    /// flip in the final pack byte decodes byte-perfect output yet lands
    /// a nonzero folded register exactly where both 7zz builds refuse
    /// Data Error (both builds row-for-row; ours accepted rc=0 pre-fix).
    /// The walk's end rule: on the clean marker (`Ok(true) && residual
    /// == 0`) the stream entry runs the trailing drain-fold and requires
    /// the folded residual == 0.
    #[test]
    fn eos_solid_final_pack_byte_flip_refuses() {
        // The pristine 77-byte LZMA1 pack (props 0x24 = lc0/lp4/pb0, dict
        // clamps at 4096; unpacked 257).
        const PRISTINE: [u8; 77] = [
            0, 49, 98, 119, 15, 177, 71, 23, 230, 198, 166, 99, 142, 31, 62, 8, 180, 194, 156, 194,
            207, 182, 20, 89, 103, 249, 134, 216, 175, 206, 66, 221, 186, 97, 56, 226, 216, 43,
            229, 246, 104, 215, 189, 112, 57, 89, 137, 156, 155, 15, 82, 37, 48, 140, 24, 216, 206,
            88, 80, 49, 199, 34, 116, 6, 93, 105, 159, 174, 231, 41, 168, 197, 255, 6, 195, 96, 0,
        ];
        {
            let mut got = Vec::new();
            decode_lzma1_streaming(&PRISTINE, 0x24, 0x10000, 257, &mut got)
                .expect("the pristine eos pack decodes byte-perfect");
            assert_eq!(got.len(), 257, "the pristine walk's declared span");
        }
        for offset in [75usize, 76] {
            let mut flipped = PRISTINE;
            flipped[offset] ^= 0x80;
            let mut got = Vec::new();
            let err = decode_lzma1_streaming(&flipped, 0x24, 0x10000, 257, &mut got)
                .expect_err("the final-pack-byte flips refuse Data Error");
            // The delivered prefix still rides the sink (the round-10 C2
            // flush shape).
            assert_eq!(got.len(), 257, "the full failing-run span delivered");
            assert!(
                err.to_string().contains("range coder stream-end"),
                "unexpected error class: {err}"
            );
        }
    }
}
