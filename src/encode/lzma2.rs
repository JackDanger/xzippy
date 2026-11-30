//! Native LZMA2 chunk-stream encoder (Phase 2).
//!
//! Orchestrates `lazippy::enc`'s own LZMA1 encoder into a canonical LZMA2
//! chunk stream — the shape the 7z codec (and `7zz`) store inside a folder —
//! replacing the Phase-1 `lzma-rust2` `Lzma2Writer` wrapper on the 7z-facing
//! production path.
//!
//! ## Chunk layout (worked out against the reference writer shapes)
//!
//! Every chunk is emitted self-contained, exactly as the reference writer
//! marks its independent chunks:
//!
//! - compressible slice → LZMA chunk, control byte `0xE0 | hi5` (props +
//!   state reset + dict reset), unpacked and packed size fields, props byte,
//!   then the raw LZMA1 sub-stream,
//! - incompressible slice → uncompressed passthrough chunks, control `0x01`
//!   (dict reset), 16-bit big-endian size, raw bytes,
//! - terminator byte `0x00`.
//!
//! The self-containment is what makes the composition legal: `lazippy::enc`
//! starts every LZMA1 sub-stream at position 0 with a fresh range coder, and
//! the decoder mirrors that by rewinding its window position to 0 on every
//! dictionary reset — so matching `0xE0`/`0x01` control bytes to every chunk
//! keeps the literal and pos-state contexts in exact agreement.
//!
//! The cost of the fresh-per-chunk shape is the format's own chunk ceilings:
//! the control byte's five low bits plus the 16-bit field carry
//! `unpacked - 1` in 21 bits (2 MiB unpacked) and the packed field carries
//! `packed - 1` in 16 bits (64 KiB), so a slice only fits one LZMA chunk when
//! the size fields represent it; bigger slices take a single-chunk attempt and
//! fall back to 64 KiB chunks when the packed form would not fit.

use lazippy::enc::encode_lzma_raw;

use crate::error::{XzippyError, XzippyResult};

/// Maximum unpacked size of one LZMA chunk: `unpacked - 1` spreads over the
/// control byte's five low bits and the 16-bit field (21 bits).
const UNPACKED_CHUNK_MAX: usize = 1 << 21;

/// Maximum packed size of one LZMA chunk: its 16-bit big-endian field.
const PACKED_CHUNK_MAX: usize = 1 << 16;

/// Maximum size of one uncompressed chunk: its 16-bit big-endian size field.
const UNCOMPRESSED_CHUNK_MAX: usize = 1 << 16;

/// Chunk size the bare encoder uses when none is requested: 64 MiB
/// (a whole input up to that size encodes as one chunk).
pub const DEFAULT_CHUNK_SIZE: usize = 64 << 20;

/// Dictionary size the bare encoder matches against when none is given:
/// 8 MiB, the preset-6 default.
pub const DEFAULT_DICT_SIZE: u32 = 8 << 20;

/// Compress `input` into a raw LZMA2 chunk stream.
///
/// `props_byte` is the per-chunk LZMA properties byte, `(pb * 5 + lp) * 9 +
/// lc` (the 7zz defaults bundle lc=3/lp=0/pb=2 into `93`), carried in every
/// chunk header. `chunk_size` splits the input into independent chunks —
/// `None` (or a size past the format's 2 MiB unpacked ceiling) chunks as
/// coarsely as the format allows.
///
/// # Errors
/// [`XzippyError::InvalidProperties`] when `props_byte` exceeds 224 or
/// carries `lc + lp` over 4 (the LZMA2 chunk rules), or
/// [`XzippyError::Backend`] if the underlying LZMA1 encoder rejects the
/// dictionary size.
pub fn encode_lzma2_stream(
    input: &[u8],
    props_byte: u8,
    chunk_size: Option<usize>,
) -> XzippyResult<Vec<u8>> {
    encode_chunk_stream(input, props_byte, chunk_size, DEFAULT_DICT_SIZE)
}

/// Compress `input` into a raw LZMA2 chunk stream with an explicit dictionary
/// size for the match finder.
///
/// The match finder must never reach further back than the window the
/// decoder builds from the 7z properties byte, so callers that constrain
/// `dict_size` (the production [`crate::encode::encode_7z`] path, which
/// derives it from the declared 7z dictionary) pass it here.
///
/// # Errors
/// [`XzippyError::InvalidProperties`] when `props_byte` carries `lc + lp`
/// over 4, or [`XzippyError::Backend`] if `dict_size` is below the LZMA
/// minimum of 4096.
pub(super) fn encode_chunk_stream(
    input: &[u8],
    props_byte: u8,
    chunk_size: Option<usize>,
    dict_size: u32,
) -> XzippyResult<Vec<u8>> {
    let (lc, lp, pb) = parse_props_byte(props_byte)?;
    let mut out = Vec::with_capacity(input.len() / 2 + 8);
    if input.is_empty() {
        // An empty input is the sole 0x00 end marker: no chunk precedes it.
        out.push(0x00);
        return Ok(out);
    }
    let split = chunk_size
        .unwrap_or(DEFAULT_CHUNK_SIZE)
        .clamp(1, UNPACKED_CHUNK_MAX);
    for slice in input.chunks(split) {
        encode_slice(&mut out, slice, lc, lp, pb, props_byte, dict_size);
    }
    // The sole 0x00 end marker terminates the stream.
    out.push(0x00);
    Ok(out)
}

/// Encode one input slice into chunks appended to `out`.
///
/// Slices above one uncompressed-chunk size first try a single LZMA chunk
/// (a 64 KiB packed field can carry an arbitrarily compressible slice); when
/// the packed form would not fit, the slice falls back to independent
/// 64 KiB chunks.
fn encode_slice(
    out: &mut Vec<u8>,
    slice: &[u8],
    lc: u32,
    lp: u32,
    pb: u32,
    props_byte: u8,
    dict_size: u32,
) {
    if slice.len() > UNCOMPRESSED_CHUNK_MAX {
        let packed = encode_lzma_raw(slice, lc, lp, pb, match_dict(dict_size, slice), false)
            .expect("valid props and dict per parse_props_byte")
            .1;
        if packed.len() <= PACKED_CHUNK_MAX && packed.len() + 2 < slice.len() {
            push_lzma_chunk(out, slice.len(), &packed, props_byte);
            return;
        }
        for piece in slice.chunks(UNCOMPRESSED_CHUNK_MAX) {
            encode_small_slice(out, piece, lc, lp, pb, props_byte, dict_size);
        }
    } else {
        encode_small_slice(out, slice, lc, lp, pb, props_byte, dict_size);
    }
}

/// Encode a slice of at most 64 KiB into one chunk: an LZMA chunk when the
/// packed form wins two bytes over the raw form (the LZMA packed field can
/// represent anything lighter), an uncompressed passthrough otherwise.
fn encode_small_slice(
    out: &mut Vec<u8>,
    slice: &[u8],
    lc: u32,
    lp: u32,
    pb: u32,
    props_byte: u8,
    dict_size: u32,
) {
    let packed = encode_lzma_raw(slice, lc, lp, pb, match_dict(dict_size, slice), false)
        .expect("valid props and dict per parse_props_byte")
        .1;
    if packed.len() + 2 < slice.len() {
        push_lzma_chunk(out, slice.len(), &packed, props_byte);
    } else {
        push_uncompressed_chunk(out, slice);
    }
}

/// Append one LZMA chunk: control `0xE0 | hi5(unpacked - 1)` (props + state
/// reset + dict reset), the size fields, the props byte, the packed data.
fn push_lzma_chunk(out: &mut Vec<u8>, unpacked: usize, packed: &[u8], props_byte: u8) {
    // packed + 2 < unpacked and unpacked <= UNPACKED_CHUNK_MAX pin the
    // packed form inside its 16-bit field.
    let pack_len = packed.len();
    out.push(0xE0 | (((unpacked - 1) >> 16) as u8));
    out.extend_from_slice(&((unpacked - 1) as u16).to_be_bytes());
    out.extend_from_slice(&((pack_len - 1) as u16).to_be_bytes());
    out.push(props_byte);
    out.extend_from_slice(packed);
}

/// Append uncompressed passthrough chunks covering `slice` (its `0x01`
/// control byte resets the dictionary, matching a fresh chunk start).
fn push_uncompressed_chunk(out: &mut Vec<u8>, slice: &[u8]) {
    for piece in slice.chunks(UNCOMPRESSED_CHUNK_MAX) {
        out.push(0x01);
        out.extend_from_slice(&((piece.len() - 1) as u16).to_be_bytes());
        out.extend_from_slice(piece);
    }
}

/// The match finder's dictionary for one slice: the encoder must never reach
/// further back than the window the decoder holds (the 7z properties setup
/// supplies the same `dict_size` on both sides) and a self-contained slice
/// cannot reference its own start, so the window caps at the slice length.
///
/// The floor keeps `lazippy::enc`'s 4096-byte dictionary minimum (a tiny
/// slice's matches are bounded by `pos < slice.len()` regardless).
fn match_dict(dict_size: u32, slice: &[u8]) -> u32 {
    dict_size.max(4096).min(slice.len().max(4096) as u32)
}

/// Split an LZMA props byte into `(lc, lp, pb)`.
///
/// Mirrors the LZMA2 chunk rules the decode engine enforces
/// ([`crate::decode::engine::Engine::new`]): the byte stays under 224 and
/// `lc + lp` stays at most 4.
fn parse_props_byte(props_byte: u8) -> XzippyResult<(u32, u32, u32)> {
    let props_num = u32::from(props_byte);
    if props_num > (4 * 5 + 4) * 9 + 8 {
        return Err(XzippyError::InvalidProperties(props_byte));
    }
    let pb = props_num / (9 * 5);
    let rest = props_num - pb * 9 * 5;
    let lp = rest / 9;
    let lc = rest - lp * 9;
    if lc + lp > 4 {
        return Err(XzippyError::InvalidProperties(props_byte));
    }
    Ok((lc, lp, pb))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::{decode_7z, props_byte_to_dict_size};

    /// The 7z properties byte the bare encoder's dictionary maps to.
    fn bare_dict_props() -> Vec<u8> {
        vec![crate::encode::dict_size_to_props_byte(DEFAULT_DICT_SIZE)]
    }

    #[test]
    fn empty_input_is_the_sole_end_marker() {
        let stream = encode_lzma2_stream(&[], 93, None).unwrap();
        assert_eq!(stream, vec![0x00]);
        let out =
            decode_7z(&stream, &bare_dict_props(), 0).expect("empty stream must decode empty");
        assert!(out.is_empty());
    }

    #[test]
    fn one_byte_slice_passes_through_uncompressed() {
        let stream = encode_lzma2_stream(b"x", 93, None).unwrap();
        assert_eq!(
            &stream[..3],
            &[0x01, 0x00, 0x00],
            "a lone byte cannot win an LZMA chunk"
        );
        assert_eq!(&stream[3..stream.len() - 1], b"x");
        let out = decode_7z(&stream, &bare_dict_props(), 1).expect("passthrough chunk decodes");
        assert_eq!(out, b"x");
    }

    /// The canonical single-chunk stream shape: first byte in the `0xE0`
    /// family (dict reset + state reset + props), `0x00` terminator.
    #[test]
    fn single_chunk_stream_starts_with_a_dict_reset_lzma_chunk() {
        let input = b"the quick brown fox jumps over the lazy dog. ".repeat(200);
        let stream = encode_lzma2_stream(&input, 93, None).unwrap();
        assert_eq!(
            stream[0] & 0xE0,
            0xE0,
            "first chunk must carry the E0 family control"
        );
        assert_eq!(
            *stream.last().unwrap(),
            0x00,
            "stream ends with the end marker"
        );
        let out = decode_7z(&stream, &bare_dict_props(), input.len() as u64).unwrap();
        assert_eq!(out, input);
    }

    /// Multi-chunk streams stay all-dict-reset (independent chunks), and the
    /// per-chunk unpacked size fields reassemble the exact input length.
    #[test]
    fn multichunk_stream_splits_independent_dict_reset_chunks() {
        let input = vec![b'A'; 2 * 64 * 1024 + 3];
        let chunk = 4096; // small chunk size forces many chunks
        let stream = encode_lzma2_stream(&input, 93, Some(chunk)).unwrap();

        // Walk the walk: every LZMA chunk is E0-family, every passthrough
        // 0x01, and the sizes count to the input exactly.
        let mut walk = 0usize;
        let mut unpacked_total = 0usize;
        loop {
            let control = stream[walk];
            walk += 1;
            assert!(control == 0x00 || control & 0xE0 == 0xE0 || control == 0x01);
            if control == 0x00 {
                break;
            }
            if control >= 0x80 {
                let unpacked = (((control & 0x1F) as usize) << 16)
                    + u16::from_be_bytes([stream[walk], stream[walk + 1]]) as usize
                    + 1;
                let packed = u16::from_be_bytes([stream[walk + 2], stream[walk + 3]]) as usize + 1;
                unpacked_total += unpacked;
                walk += 4;
                if control >= 0xC0 {
                    assert_eq!(stream[walk], 93, "every chunk carries the requested props");
                    walk += 1;
                }
                walk += packed;
            } else {
                let size = u16::from_be_bytes([stream[walk], stream[walk + 1]]) as usize + 1;
                unpacked_total += size;
                walk += 2 + size;
            }
        }
        assert_eq!(unpacked_total, input.len());
        assert_eq!(
            walk,
            stream.len(),
            "walk consumed the stream through the end marker"
        );

        let out = decode_7z(&stream, &bare_dict_props(), input.len() as u64).unwrap();
        assert_eq!(out, input);
    }

    /// Chunking at or above the input length yields the single-chunk shape:
    /// the same stream bytes either way.
    #[test]
    fn chunk_size_past_the_input_is_a_no_op() {
        let input = crate::tests::fixtures::mixed(80_000);
        let single = encode_lzma2_stream(&input, 93, None).unwrap();
        let big = encode_lzma2_stream(&input, 93, Some(64 << 20)).unwrap();
        // Both sizes exceed the input, so both run the None-default path.
        assert_eq!(single, big);
        assert_eq!(
            decode_7z(&big, &bare_dict_props(), input.len() as u64).unwrap(),
            input
        );
    }

    #[test]
    fn props_byte_93_parses_lc3_lp0_pb2() {
        let (lc, lp, pb) = parse_props_byte(93).unwrap();
        assert_eq!((lc, lp, pb), (3, 0, 2));
    }

    #[test]
    fn invalid_props_bytes_are_rejected() {
        // 225 overflows the lc/lp/pb encoding; lc=4 + lp=1 sums over 4.
        assert!(matches!(
            parse_props_byte(225),
            Err(XzippyError::InvalidProperties(225))
        ));
        assert!(matches!(
            parse_props_byte(58), // lc=4, lp=1, pb=1
            Err(XzippyError::InvalidProperties(_))
        ));
        // ...while lc=4 + lp=0 (pb=2) and lc=2 + lp=2 (pb=0) stay legal.
        assert!(parse_props_byte(94).is_ok());
        assert!(parse_props_byte(20).is_ok());
    }

    /// The decoder's dictionary (from the 7z properties byte) must be at
    /// least the dict the encoder matched against: 40 pins 1 MiB, and small
    /// dict codes 0..=4 pin 4..16 KiB.
    #[test]
    fn bare_dict_props_round_trip_through_decoder_mapping() {
        let byte = crate::encode::dict_size_to_props_byte(DEFAULT_DICT_SIZE);
        let dict = props_byte_to_dict_size(byte).unwrap();
        assert!(
            dict >= DEFAULT_DICT_SIZE,
            "the 7z props window must cover the match finder"
        );
    }
}
