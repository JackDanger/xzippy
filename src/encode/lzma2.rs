//! Native LZMA2 chunk-stream encoder (Phase 2).
//!
//! [`encode_lzma2_stream_persistent`] composes `lazippy::enc`'s streaming
//! LZMA1 encoder into a canonical LZMA2 chunk stream — the shape the 7z
//! codec (and `7zz`) store inside a folder. It is the production LZMA2
//! path: one persistent LZMA state flows across chunk boundaries, the way
//! `lzma-rust2`'s `Lzma2Writer` streams, instead of restarting the encoder
//! per chunk. The drive runs lazippy's priced (optimal) parse tier at
//! [`PRICED_PARSE_DEPTH`] — the tier whose A/B held the wrapper's ratio
//! parity at ~1:1 bench speed — and [`encode_lzma2_stream`] keeps the
//! older per-chunk-reset ("independent chunks") orchestration below it,
//! expressed through the same primitives, for callers that explicitly want
//! self-contained chunks.
//!
//! ## Persistent-state chunk layout (the `lzma-rust2` shapes)
//!
//! The reference LZMA2 writer runs ONE encoder across the whole stream and
//! cuts chunks wherever the chunk ceilings land, carrying continuity in the
//! control byte:
//!
//! - first chunk → LZMA chunk, control `0xE0 | hi16` (props + state reset +
//!   dict reset), unpacked/packed size fields, props byte, packed data;
//! - later chunks stay on `0x80 | hi16` continuity — the state, the
//!   dictionary window, and the pos-state/literal contexts continue;
//! - an incompressible stretch re-emits as uncompressed passthrough —
//!   `0x01` (dict reset) only when the stream has not opened a dictionary
//!   yet, `0x02` otherwise — and the *next* LZMA chunk lands on `0xC0` or
//!   `0xA0`, a plain state reset matching what the encoder dropped with the
//!   discarded packed bytes;
//! - terminator byte `0x00`.
//!
//! The match finder's dictionary window is continuous across every chunk
//! (only the first chunk resets it), so cross-chunk matches and trained
//! literal contexts survive — what the fresh-per-chunk shape gave up.
//! Reset semantics stay exact through [`lazippy::enc::StreamingLzmaEncoder`]:
//! chunk cuts split the sub-stream, not the state; passthrough flips reset
//! the probability model at the advanced window position while the dict
//! window carries on.

use lazippy::enc::{encode_lzma_raw, encode_lzma_raw_optimal, StreamingLzmaEncoder, SubStream};

use crate::error::{XzippyError, XzippyResult};

/// Maximum unpacked size of one LZMA chunk: `unpacked - 1` spreads over the
/// control byte's five low bits and the 16-bit field (21 bits).
const UNPACKED_CHUNK_MAX: usize = 1 << 21;

/// Maximum packed size of one LZMA chunk: its 16-bit big-endian field.
const PACKED_CHUNK_MAX: usize = 1 << 16;

/// Maximum size of one uncompressed chunk: its 16-bit big-endian size field.
const UNCOMPRESSED_CHUNK_MAX: usize = 1 << 16;

/// LZMA match-length ceiling: the largest unpacked overshoot one symbol can
/// add to a region over its budget (the same margin the reference writer
/// computes: `(2 << 20) - 273`).
#[cfg_attr(not(feature = "native-lzma2-encode"), allow(dead_code))]
const MATCH_LEN_MAX: usize = 273;

/// The open region's unpacked flush budget: just under the 2 MiB chunk
/// ceiling, leaving one worst-case symbol of overshoot.
#[cfg_attr(not(feature = "native-lzma2-encode"), allow(dead_code))]
const UNPACKED_REGION_BUDGET: usize = UNPACKED_CHUNK_MAX - MATCH_LEN_MAX;

/// The open region's packed flush budget: the reference writer's
/// `LZMA2_COMPRESSED_LIMIT` — a packed field of 64 KiB minus the margins a
/// largest-symbol overshoot and the five trailing flush bytes need.
#[cfg_attr(not(feature = "native-lzma2-encode"), allow(dead_code))]
const PACKED_REGION_BUDGET: usize = PACKED_CHUNK_MAX - 26;

/// How much input one `push_input` step carries into the streaming encoder.
/// A step below the packed region budget means a budget cut (and with it a
/// chunk completion) happens cleanly at a step boundary, before any symbol
/// of the *next* chunk gets coded on top of the region being decided.
#[cfg_attr(not(feature = "native-lzma2-encode"), allow(dead_code))]
const PUSH_STEP: usize = 1 << 14;

/// Chunk size the bare encoder uses when none is requested: 64 MiB
/// (a whole input up to that size encodes as one chunk).
pub const DEFAULT_CHUNK_SIZE: usize = 64 << 20;

/// Dictionary size the bare encoder matches against when none is given:
/// 8 MiB, the preset-6 default.
pub const DEFAULT_DICT_SIZE: u32 = 8 << 20;

/// The priced (optimal) parse depth the native route drives lazippy's
/// encoder with: 512 chain-walk steps per position. The lazippy A/B that
/// landed the tier (lazippy c326abb, `census_proxy` receipt) measured
/// depth 0 vs 512 differing ≤0.2% on census-real slices while 512 held
/// wrapper parity and bench speed, so the route pins 512 instead of
/// plumbing a parse-depth knob through the production signatures.
pub(crate) const PRICED_PARSE_DEPTH: usize = 512;
pub(crate) fn priced_parse_depth() -> usize {
    std::env::var("XZIPPY_PRICED_DEPTH")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(PRICED_PARSE_DEPTH)
}

/// Probe-only nice_len override for the priced tier (the census's matched
/// 7zz level-5 build rides `fb = 32` by its own props-normalize defaults;
/// the route's standing pin is lazippy's `NICE_LEN` = 96). Unset keeps the
/// standing production row bit-exact.
fn priced_parse_nice() -> usize {
    std::env::var("XZIPPY_PRICED_NICE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(PRICE_NICE_CENSUS)
}

/// The priced tier's sweep/nice cap at the census's matched settings: the
/// 7zz level-5 build's own props-normalize default is `fb = 32`
/// (`LzmaEncProps_Normalize`, level < 7), and the S14/S15 probes measured
/// this repo's route at that cap riding twin parity on the parse volumes
/// (windows 0.0209 vs 0.0205/B, walks 0.0921 vs 0.0880/B, finds 0.1108 vs
/// 0.1085/B) with nci bytes at 0.999× 7zz — see
/// `study/encode-campaign/lzma2-band.md`. The route pins 32.
pub(crate) const PRICE_NICE_CENSUS: usize = 32;

/// Compress `input` into a raw LZMA2 chunk stream with one persistent LZMA
/// state flowing across chunk boundaries — the production path.
///
/// The composition rides `lazippy::enc`'s [`StreamingLzmaEncoder`]: the
/// match finder's hash chains, the dictionary window, the probability model,
/// and the rep distances persist across chunk boundaries, so chunks carry
/// cross-chunk matches and trained literal contexts exactly the way the
/// `lzma-rust2` reference writer streams. The drive runs lazippy's priced
/// (optimal) parse tier at [`PRICED_PARSE_DEPTH`] — each drive step prices
/// the bounded symbol-recipe window against the live probability model and
/// codes the cheapest path, the tier whose A/B held the wrapper's census
/// parity. Regions cut at the format's own
/// chunk ceilings (`UNPACKED_REGION_BUDGET` / `PACKED_REGION_BUDGET`, the
/// reference writer's `LZMA2_UNCOMPRESSED_LIMIT` / `LZMA2_COMPRESSED_LIMIT`)
/// and cover it with chunk headers in the reference writer's control
/// grammar:
///
/// - the first LZMA chunk opens with a dict reset and carries the props
///   byte once (`0xE0`-family);
/// - further LZMA chunks continue state, dict, and both context positions
///   on `0x80`-family heads;
/// - an incompressible region re-emits its raw span as uncompressed
///   passthrough chunks — `0x01` while the stream still needs its first
///   dictionary reset, `0x02` afterwards — followed by a state-reset head
///   (`0xC0`/`0xA0`) on the next LZMA chunk;
/// - every completed chunk's packed size fits the 16-bit field because the
///   region budgets flush before the format's ceilings can be crossed —
///   chunks split the *input*, never the state.
///
/// `props_byte` is the per-chunk LZMA properties byte, `(pb * 5 + lp) * 9 +
/// lc`, carried in every props-carrying chunk header. `dict_size` is the
/// match-finder window: it must never exceed what the decoder builds from
/// the 7z properties byte's dictionary code.
///
/// # Errors
/// [`XzippyError::InvalidProperties`] when `props_byte` exceeds 224 or
/// carries `lc + lp` over 4 (the LZMA2 chunk rules), or
/// [`XzippyError::Backend`] if `dict_size` is below the LZMA minimum of
/// 4096.
#[cfg_attr(not(feature = "native-lzma2-encode"), allow(dead_code))]
pub(crate) fn encode_lzma2_stream_persistent(
    input: &[u8],
    props_byte: u8,
    dict_size: u32,
) -> XzippyResult<Vec<u8>> {
    encode_lzma2_stream_persistent_with(
        input,
        props_byte,
        dict_size,
        NativeParse::Priced {
            depth: PRICED_PARSE_DEPTH,
        },
    )
}

/// Which `lazippy::enc` parse tier the persistent orchestration drives.
///
/// Both tiers share the whole chunk grammar below (persistent state, region
/// budgets, passthrough flips); only the per-position symbol decision
/// differs, so both decode through the same chunk walk by construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeParse {
    /// lazippy's greedy leaderboard over the hash-chain match finder at the
    /// given `nice_len` / chain `depth` (lazippy's own defaults are
    /// `NICE_LEN`/`CHAIN_DEPTH` = 96/96).
    Greedy {
        /// Stop searching once a match is this long.
        nice_len: usize,
        /// Hash-chain walk depth per position.
        depth: usize,
    },
    /// The priced (optimal) parse tier at an explicit match-finder walk
    /// `depth` (0 = lazippy's tier default; the feature route pins
    /// [`PRICED_PARSE_DEPTH`]).
    Priced {
        /// Match-finder walk budget per position.
        depth: usize,
    },
}

/// The persistent orchestration with an explicit parse tier; see
/// [`encode_lzma2_stream_persistent`] for the chunk grammar.
pub(crate) fn encode_lzma2_stream_persistent_with(
    input: &[u8],
    props_byte: u8,
    dict_size: u32,
    parse: NativeParse,
) -> XzippyResult<Vec<u8>> {
    let (lc, lp, pb) = parse_props_byte(props_byte)?;
    let mut out = Vec::with_capacity(input.len() / 2 + 16);
    if input.is_empty() {
        // An empty input is the sole 0x00 end marker: no chunk precedes it.
        out.push(0x00);
        return Ok(out);
    }

    let (nice_len, depth) = match parse {
        NativeParse::Greedy { nice_len, depth } => (nice_len, depth),
        NativeParse::Priced { .. } => (priced_parse_nice(), lazippy::enc::CHAIN_DEPTH),
    };
    let mut enc = StreamingLzmaEncoder::new(lc, lp, pb, dict_size.max(4096), nice_len, depth)
        .map_err(|e| XzippyError::Backend(e.to_string()))?;
    if let NativeParse::Priced { depth } = parse {
        enc = enc.with_optimal_parse(depth);
    }
    let mut enc = enc.with_region_budgets(UNPACKED_REGION_BUDGET, PACKED_REGION_BUDGET);

    // Chunk grammar book-keeping, mirroring the reference writer's flags:
    // props ride the first LZMA chunk, the dict reset happens exactly once
    // at stream start, and a state reset (fresh probabilities) is declared
    // after every passthrough run — the same rules the wrapper's writer
    // follows.
    let mut props_needed = true;
    let mut dict_reset_needed = true;
    let mut state_reset_needed = false;
    // Unpacked bytes represented by chunks so far (LZMA + passthrough): the
    // position every region's input span slices from.
    let mut stream_pos = 0usize;

    // `force_raw` re-emits a region as passthrough whatever its packed size:
    // the finish tail uses it for regions coded after a tail flip (below).
    let mut handle_region = |out: &mut Vec<u8>, region: SubStream, force_raw: bool| -> bool {
        let flipped = if !force_raw && region.packed.len() + 2 < region.unpacked {
            // LZMA chunk; the control byte follows the reference writer's
            // grammar: props byte rides the first LZMA chunk (a dict reset
            // at stream start turns it into the full-reset head), a state
            // reset is declared after a passthrough run, plain continuity
            // otherwise. The unpacked size's hi bits ride the five low
            // control bits in push_region_lzma_chunk.
            let control = if props_needed {
                if dict_reset_needed {
                    0xE0
                } else {
                    0xC0
                }
            } else if state_reset_needed {
                0xA0
            } else {
                0x80
            };
            push_region_lzma_chunk(out, region.unpacked, &region.packed, control, props_byte);
            props_needed = false;
            state_reset_needed = false;
            dict_reset_needed = false;
            false
        } else {
            // Incompressible region: passthrough keeps the window continuous
            // (the raw span slices straight off the tracked stream
            // position), while the discarded region's probability training
            // resets — matching what the decoder does across the raw
            // chunks.
            let raw = &input[stream_pos..stream_pos + region.unpacked];
            push_passthrough_chunks(out, raw, &mut dict_reset_needed);
            state_reset_needed = true;
            true
        };
        stream_pos += region.unpacked;
        flipped
    };

    for step in input.chunks(PUSH_STEP) {
        for region in enc.push_input(step) {
            if handle_region(&mut out, region, false) {
                enc.advance_uncompressed();
            }
        }
    }
    let (_props, tail) = enc
        .finish_stream()
        .map_err(|e| XzippyError::Backend(e.to_string()))?;
    // The finish drive can return more than one region (a budget cut inside
    // the held-back tail, then the final flush), and it codes them all
    // before we see any — so `advance_uncompressed` cannot run between
    // them. Once a tail region flips to passthrough, every later tail region
    // was coded on the probability state the flip discards; labelling it a
    // state-reset LZMA chunk would desynchronise the decoder (lazippy#20's
    // priced hold-back reached this on squishy/tool.bin). Those regions go
    // out as passthrough too: the bytes are exact, the cost is a raw tail.
    let mut tail_flipped = false;
    for region in tail {
        // The zero-unpacked range-coder prologue flush only exists for the
        // `.lzma` empty-stream convention; real regions carry bytes.
        if region.unpacked > 0 {
            tail_flipped |= handle_region(&mut out, region, tail_flipped);
        }
    }
    // The sole 0x00 end marker terminates the stream.
    out.push(0x00);
    Ok(out)
}

/// Append one LZMA chunk built from a finished region: the control byte
/// (`control` carries the full reset family; the unpacked size's hi bits
/// ride its five low bits), the three size fields, the props byte when the
/// stream has not carried it yet, then the packed data.
#[cfg_attr(not(feature = "native-lzma2-encode"), allow(dead_code))]
fn push_region_lzma_chunk(
    out: &mut Vec<u8>,
    unpacked: usize,
    packed: &[u8],
    control: u8,
    props_byte: u8,
) {
    // unpacked + packed stay inside their fields: the region budgets flush
    // before the 2 MiB unpacked and 64 KiB packed ceilings can be crossed.
    out.push(control | (((unpacked - 1) >> 16) as u8));
    out.extend_from_slice(&((unpacked - 1) as u16).to_be_bytes());
    out.extend_from_slice(&((packed.len() - 1) as u16).to_be_bytes());
    if control >= 0xC0 {
        out.push(props_byte);
    }
    out.extend_from_slice(packed);
}

/// Append uncompressed passthrough chunks covering `raw` (each at most
/// `UNCOMPRESSED_CHUNK_MAX` bytes): a dict-resetting `0x01` head while the
/// stream owes its first dictionary reset, `0x02` (dictionary preserved)
/// afterwards.
#[cfg_attr(not(feature = "native-lzma2-encode"), allow(dead_code))]
fn push_passthrough_chunks(out: &mut Vec<u8>, raw: &[u8], dict_reset_needed: &mut bool) {
    for piece in raw.chunks(UNCOMPRESSED_CHUNK_MAX) {
        out.push(if *dict_reset_needed { 0x01 } else { 0x02 });
        *dict_reset_needed = false;
        out.extend_from_slice(&((piece.len() - 1) as u16).to_be_bytes());
        out.extend_from_slice(piece);
    }
}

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

/// The priced one-shot the per-chunk tier encodes slices with:
/// `lazippy::enc`'s optimal parse at the route's depth, with the greedy
/// one-shot as the fallback if the priced route errors — the fallback
/// re-runs the same props/dict validations, so a rejection keeps the shape
/// the callers already handle while the priced parse owns output sizes.
fn encode_lzma_raw_priced(
    input: &[u8],
    lc: u32,
    lp: u32,
    pb: u32,
    dict_size: u32,
) -> XzippyResult<Vec<u8>> {
    match encode_lzma_raw_optimal(input, lc, lp, pb, dict_size, false, PRICED_PARSE_DEPTH) {
        Ok((_props, packed)) => Ok(packed),
        Err(_) => encode_lzma_raw(input, lc, lp, pb, dict_size, false)
            .map(|(_props, packed)| packed)
            .map_err(|e| XzippyError::Backend(e.to_string())),
    }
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
        let packed = encode_lzma_raw_priced(slice, lc, lp, pb, match_dict(dict_size, slice))
            .expect("valid props and dict per parse_props_byte");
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
    let packed = encode_lzma_raw_priced(slice, lc, lp, pb, match_dict(dict_size, slice))
        .expect("valid props and dict per parse_props_byte");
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
