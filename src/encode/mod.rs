//! LZMA2 encoder — native chunk stream via `lazippy::enc` (Phase 2), with
//! the Phase-1 `lzma-rust2` wrapper wired behind it as the unsupported-input
//! fallback.
//!
//! [`encode_7z`] returns the compressed raw LZMA2 chunk stream plus the
//! 1-byte 7z properties blob encoding the dictionary size. The chunk
//! orchestration lives in [`lzma2`].

pub mod lzma2;
pub(crate) mod par;

// The chunk-parallel knob's public names — `XZIPPY_PAR_THREADS` engages the
// parallel framing through `encode_7z`, `XZIPPY_PAR_CHUNK` resizes the
// fragments; the module docs in [`par`] carry the full contract.
pub use par::{default_chunk_size, CHUNK_SIZE_MIN, PAR_ENV_CHUNK, PAR_ENV_THREADS};

use std::io::Write;

use lzma_rust2::{Lzma2Options, Lzma2Writer, LzmaOptions};

use crate::decode::props_byte_to_dict_size;
use crate::error::{XzippyError, XzippyResult};

/// Encode the dictionary size as a 7z LZMA2 properties byte.
///
/// Finds the smallest `b` such that `props_byte_to_dict_size(b) >= dict_size`.
/// Returns `40` (meaning `UINT32_MAX`) if no smaller value fits.
pub fn dict_size_to_props_byte(dict_size: u32) -> u8 {
    for b in 0u8..40 {
        let candidate = (2u32 | (b as u32 & 1)) << ((b as u32 >> 1) + 11);
        if candidate >= dict_size {
            return b;
        }
    }
    40
}

/// Compress bytes using raw LZMA2 and return `(props_bytes, compressed_bytes)`.
///
/// `props_bytes` is a 1-element `Vec<u8>` with the LZMA2 properties byte
/// (the dictionary-size encoding that 7z stores as the coder properties).
/// `compressed_bytes` is the raw LZMA2 chunk stream.
///
/// The production route under the `native-lzma2-encode` feature is
/// [`encode_7z_native`]: xzippy's own persistent-state chunk orchestration
/// ([`lzma2::encode_lzma2_stream_persistent`]) driving lazippy's priced
/// (optimal) parse tier — the tier whose A/B held the wrapper's census
/// ratio row at ~1:1 bench speed, where the greedy parse sat at 1.28
/// (census v3 receipt: docs/board/sprint-2026-11-30; lazippy c326abb
/// census-proxy A/B). The Phase-1 `lzma-rust2` `Lzma2Writer` stays wired
/// behind it as the documented fallback when the native route errors, and
/// remains the default build's (feature-off) route.
///
/// # Errors
/// Returns an error if compression fails on both the native and the
/// fallback path.
///
/// Setting `XZIPPY_PAR_THREADS` to a positive thread count routes this call
/// through the chunk-parallel framing ([`par`]): the input splits at
/// fragment boundaries and each fragment encodes through the same per-chunk
/// path this router owns (the wrapper when the feature is off, the native
/// persistent orchestration when on), splicing back into one LZMA2 stream.
pub fn encode_7z(input: &[u8], dict_size: u32) -> XzippyResult<(Vec<u8>, Vec<u8>)> {
    if let Some(par_config) = par::config_from_env() {
        return par::encode_7z_parallel(
            input,
            dict_size,
            par_config.threads,
            par::chunk_size_for(dict_size),
        );
    }
    let (props_byte, effective_dict) = resolve_7z_props(dict_size)?;
    let stream = encode_fragment(input, effective_dict)?;
    Ok((vec![props_byte], stream))
}

/// Encode a whole batch of files through one fragment-granular work queue —
/// the cross-file shape the CLI's add fan-out rides (census v15's residue).
///
/// Returns one `(props_bytes, stream)` pair per input, in input order,
/// byte-identical to what [`encode_7z`] produces for the same file under
/// the same environment: the knob rules hold ([`PAR_ENV_THREADS`] engages
/// the parallel framing, [`PAR_ENV_CHUNK`] resizes the fragments), each
/// file's fragment boundaries are the single-file route's own, and every
/// fragment still encodes through the same self-contained per-chunk path
/// with the same splice semantics. Only the scheduling moves — with the
/// knob engaged the workers pull fragment jobs across the WHOLE file set
/// off one queue ([`par::encode_batch_parallel`]) instead of every file
/// owning its own chunk-worker group, so the knob's thread count is the
/// queue's worker count and files' fragments interleave at the tail. With
/// the knob off, each file rides the legacy single-stream shape (one
/// full-input fragment) sequentially — byte-identical to [`encode_7z`]
/// there, the queue degenerate.
///
/// A failed batch fails as a whole: one fragment's error fails the call
/// (the caller re-encodes or reports; the per-chunk path's own fallbacks
/// make this unreachable for supported inputs).
///
/// # Errors
/// The same errors [`encode_7z`] propagates, resolved once per call.
pub fn encode_7z_with_fragment_queue(
    files: &[&[u8]],
    dict_size: u32,
) -> XzippyResult<Vec<(Vec<u8>, Vec<u8>)>> {
    let (props_byte, effective_dict) = resolve_7z_props(dict_size)?;
    let streams = match par::config_from_env() {
        Some(par_config) => par::encode_batch_parallel(
            files,
            effective_dict,
            par_config.threads,
            par::chunk_size_for(dict_size),
        )?,
        None => files
            .iter()
            .map(|file| encode_fragment(file, effective_dict))
            .collect::<XzippyResult<Vec<_>>>()?,
    };
    Ok(streams
        .into_iter()
        .map(|stream| (vec![props_byte], stream))
        .collect())
}

/// Resolve the 7z-facing props pair: the properties byte (the dictionary
/// size encoding) and the effective dictionary it declares, which is what
/// the match finder may reach with and the decoder builds from the blob.
pub(crate) fn resolve_7z_props(dict_size: u32) -> XzippyResult<(u8, u32)> {
    let props_byte = dict_size_to_props_byte(dict_size);
    let effective_dict = props_byte_to_dict_size(props_byte)?;
    Ok((props_byte, effective_dict))
}

/// Encode one fragment through the per-chunk path `encode_7z` owns: the
/// feature-on native persistent orchestration with the wrapper behind it, or
/// the bare wrapper when the feature is off. One fragment == one fresh
/// encoder invocation == one self-contained LZMA2 stream shape (a
/// dict-reset head, the props byte when present, and the `0x00` end marker).
fn encode_fragment(input: &[u8], effective_dict: u32) -> XzippyResult<Vec<u8>> {
    if let Some(backend) = backend_from_env() {
        return fragment_with_backend(input, effective_dict, backend);
    }
    #[cfg(feature = "native-lzma2-encode")]
    {
        match lzma2::encode_lzma2_stream_persistent(input, CHUNK_PROPS_BYTE, effective_dict) {
            Ok(stream) => Ok(stream),
            Err(_) => encode_7z_fallback(input, effective_dict),
        }
    }
    #[cfg(not(feature = "native-lzma2-encode"))]
    {
        encode_7z_fallback(input, effective_dict)
    }
}

/// The measurement knob naming the per-fragment backend at run time:
/// `wrapper`, `greedy`, `greedy:<nice_len>:<depth>`, `priced`, or
/// `priced:<depth>`. Unset (or
/// unparseable) leaves the build's default route — byte-identical to the
/// knob-free behaviour. It composes with `XZIPPY_PAR_THREADS`: every
/// fragment of the parallel framing encodes through the named backend.
pub const ENC_ENV_BACKEND: &str = "XZIPPY_ENC_BACKEND";

/// Parse an [`ENC_ENV_BACKEND`] value.
pub fn parse_backend(value: &str) -> Option<EncodeBackend> {
    Some(match value.trim() {
        "wrapper" => EncodeBackend::Wrapper,
        "greedy" => EncodeBackend::NativeGreedy,
        "priced" => EncodeBackend::NativePriced,
        other if other.starts_with("priced:") => EncodeBackend::NativePricedAt {
            depth: other["priced:".len()..].parse().ok()?,
        },
        other => {
            let mut it = other.strip_prefix("greedy:")?.split(':');
            let nice_len = it.next()?.parse().ok().filter(|&n: &usize| n >= 2)?;
            let depth = it.next()?.parse().ok()?;
            if it.next().is_some() {
                return None;
            }
            EncodeBackend::NativeGreedyAt { nice_len, depth }
        }
    })
}

fn backend_from_env() -> Option<EncodeBackend> {
    std::env::var(ENC_ENV_BACKEND)
        .ok()
        .and_then(|v| parse_backend(&v))
}

/// One fragment through one named backend; native backends fall back to the
/// wrapper when lazippy's encoder rejects the regime.
fn fragment_with_backend(
    input: &[u8],
    effective_dict: u32,
    backend: EncodeBackend,
) -> XzippyResult<Vec<u8>> {
    let parse = match backend {
        EncodeBackend::Wrapper => return encode_7z_fallback(input, effective_dict),
        EncodeBackend::NativeGreedy => lzma2::NativeParse::Greedy {
            nice_len: lazippy::enc::NICE_LEN,
            depth: lazippy::enc::CHAIN_DEPTH,
        },
        EncodeBackend::NativeGreedyAt { nice_len, depth } => {
            lzma2::NativeParse::Greedy { nice_len, depth }
        }
        EncodeBackend::NativePriced => lzma2::NativeParse::Priced {
            depth: lzma2::priced_parse_depth(),
        },
        EncodeBackend::NativePricedAt { depth } => lzma2::NativeParse::Priced { depth },
    };
    match lzma2::encode_lzma2_stream_persistent_with(input, CHUNK_PROPS_BYTE, effective_dict, parse)
    {
        Ok(stream) => Ok(stream),
        Err(_) => encode_7z_fallback(input, effective_dict),
    }
}

/// Native-loving route (feature-gated): the persistent-state LZMA2
/// orchestration — one LZMA state flowing across chunk boundaries, in the
/// shape the `lzma-rust2` reference writer streams — driving lazippy's
/// priced (optimal) parse tier at the route's pinned depth. The explicit
/// route stays knob-free: the `XZIPPY_PAR_THREADS` framing engages only
/// through [`encode_7z`], so the pins that byte-compare the two routes below
/// hold whatever the environment says.
#[cfg(feature = "native-lzma2-encode")]
pub fn encode_7z_native(input: &[u8], dict_size: u32) -> XzippyResult<(Vec<u8>, Vec<u8>)> {
    let (props_byte, effective_dict) = resolve_7z_props(dict_size)?;
    let stream = encode_fragment(input, effective_dict)?;
    Ok((vec![props_byte], stream))
}

/// An explicit encode backend, for A/B measurement and callers that pin one.
///
/// [`encode_7z`] picks the production backend itself; this names every
/// backend the crate carries so receipts (`src/bin/enc_wall.rs`,
/// `study/native-greedy-encode.md`) can drive each one over the same input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeBackend {
    /// The Phase-1 `lzma-rust2` `Lzma2Writer` (preset 6 at the given dict).
    Wrapper,
    /// The native persistent orchestration on lazippy's greedy parse at
    /// lazippy's `NICE_LEN`/`CHAIN_DEPTH`.
    NativeGreedy,
    /// The native persistent orchestration on lazippy's greedy parse at an
    /// explicit `nice_len` / chain `depth`.
    NativeGreedyAt {
        /// Stop searching once a match is this long.
        nice_len: usize,
        /// Hash-chain walk depth per position.
        depth: usize,
    },
    /// The native persistent orchestration on lazippy's priced parse.
    NativePriced,
    /// The native persistent orchestration on lazippy's priced parse at an
    /// explicit match-finder walk `depth` (0 = lazippy's tier default).
    NativePricedAt {
        /// Match-finder walk budget per position.
        depth: usize,
    },
}

/// [`encode_7z`] through one named backend, single-threaded (the
/// `XZIPPY_PAR_THREADS` knob is ignored). Native backends fall back to the
/// wrapper on error, exactly as the production route does.
///
/// # Errors
/// As [`encode_7z`].
pub fn encode_7z_with_backend(
    input: &[u8],
    dict_size: u32,
    backend: EncodeBackend,
) -> XzippyResult<(Vec<u8>, Vec<u8>)> {
    let (props_byte, effective_dict) = resolve_7z_props(dict_size)?;
    let stream = fragment_with_backend(input, effective_dict, backend)?;
    Ok((vec![props_byte], stream))
}

/// The LZMA properties byte carried in every native chunk header: the 7zz
/// defaults, `lc=3/lp=0/pb=2` (preset 6), matching the Phase-1 wrapper's
/// `LzmaOptions::default`.
const CHUNK_PROPS_BYTE: u8 = 93;

/// The Phase-1 `lzma-rust2` wrapper, kept as the unsupported-input fallback.
fn encode_7z_fallback(input: &[u8], dict_size: u32) -> XzippyResult<Vec<u8>> {
    let opts = Lzma2Options {
        lzma_options: {
            let mut o = LzmaOptions::with_preset(6);
            o.dict_size = dict_size;
            o
        },
        ..Lzma2Options::with_preset(6)
    };

    let mut compressed = Vec::new();
    {
        let mut writer = Lzma2Writer::new(&mut compressed, opts);
        writer
            .write_all(input)
            .map_err(|e| XzippyError::Backend(e.to_string()))?;
        writer
            .finish()
            .map_err(|e| XzippyError::Backend(e.to_string()))?;
    }
    Ok(compressed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::{decode_7z, props_byte_to_dict_size};

    #[test]
    fn dict_size_to_props_byte_256k() {
        // 262144 = 256 KiB -> props_byte should be 12
        assert_eq!(dict_size_to_props_byte(262144), 12);
    }

    #[test]
    fn dict_size_to_props_byte_round_trips() {
        for b in 0u8..=40 {
            let d = props_byte_to_dict_size(b).unwrap();
            // dict_size_to_props_byte should recover b (or the next-larger b)
            let b2 = dict_size_to_props_byte(d);
            let d2 = props_byte_to_dict_size(b2).unwrap();
            assert_eq!(d, d2, "round-trip failed for b={b}");
        }
    }

    #[test]
    fn encode_decode_round_trip() {
        let input = b"Hello, LZMA2 world! This is a round-trip test.";
        let (props, compressed) = encode_7z(input, 262144).unwrap();
        let decompressed = decode_7z(&compressed, &props, input.len() as u64).unwrap();
        assert_eq!(decompressed, input);
    }
}
