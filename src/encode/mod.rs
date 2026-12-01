//! LZMA2 encoder — native chunk stream via `lazippy::enc` (Phase 2), with
//! the Phase-1 `lzma-rust2` wrapper wired behind it as the unsupported-input
//! fallback.
//!
//! [`encode_7z`] returns the compressed raw LZMA2 chunk stream plus the
//! 1-byte 7z properties blob encoding the dictionary size. The chunk
//! orchestration lives in [`lzma2`].

pub mod lzma2;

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
pub fn encode_7z(input: &[u8], dict_size: u32) -> XzippyResult<(Vec<u8>, Vec<u8>)> {
    #[cfg(feature = "native-lzma2-encode")]
    {
        encode_7z_native(input, dict_size)
    }
    #[cfg(not(feature = "native-lzma2-encode"))]
    {
        let props_byte = dict_size_to_props_byte(dict_size);
        let effective_dict = props_byte_to_dict_size(props_byte)?;
        let stream = encode_7z_fallback(input, effective_dict)?;
        Ok((vec![props_byte], stream))
    }
}

/// Native-loving route (feature-gated): the persistent-state LZMA2
/// orchestration — one LZMA state flowing across chunk boundaries, in the
/// shape the `lzma-rust2` reference writer streams — driving lazippy's
/// priced (optimal) parse tier at the route's pinned depth.
#[cfg(feature = "native-lzma2-encode")]
pub fn encode_7z_native(input: &[u8], dict_size: u32) -> XzippyResult<(Vec<u8>, Vec<u8>)> {
    let props_byte = dict_size_to_props_byte(dict_size);
    // The encode window is the dictionary the 7z properties byte declares to
    // the decoder (rounded up from the request), so the match finder never
    // reaches past what the receiving side holds.
    let effective_dict = props_byte_to_dict_size(props_byte)?;
    match lzma2::encode_lzma2_stream_persistent(input, CHUNK_PROPS_BYTE, effective_dict) {
        Ok(stream) => Ok((vec![props_byte], stream)),
        // The native orchestrator accepts every input encode_7z can be
        // handed (its only rejections are props-byte shapes; the element
        // here comes from dict_size_to_props_byte and cannot carry them).
        // The wrapper keeps the path total for any input nonetheless.
        Err(_) => {
            let stream = encode_7z_fallback(input, effective_dict)?;
            Ok((vec![props_byte], stream))
        }
    }
}

/// The LZMA properties byte carried in every native chunk header: the 7zz
/// defaults, `lc=3/lp=0/pb=2` (preset 6), matching the Phase-1 wrapper's
/// `LzmaOptions::default`.
#[cfg(feature = "native-lzma2-encode")]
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
