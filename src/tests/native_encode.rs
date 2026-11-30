//! Native LZMA2 encode-path tests: round-trip through xzippy's own decoder,
//! cross-decode through the Phase-1 `lzma-rust2` reader, and the chunk
//! control-byte shape.

use std::io::Read;

use crate::encode::lzma2::{encode_lzma2_stream, DEFAULT_DICT_SIZE};
use crate::encode::{dict_size_to_props_byte, encode_7z};

/// The 7z properties blob the bare encoder's 8 MiB dictionary maps to.
fn bare_props() -> Vec<u8> {
    vec![dict_size_to_props_byte(DEFAULT_DICT_SIZE)]
}

/// Round-trip one sample through both chunkings: `chunk_size = None` (single
/// chunk where the format allows) and `Some(1 MiB)` (multi-chunk), decoded
/// with xzippy's own 7z decoder.
fn assert_native_round_trip(input: &[u8]) {
    let props = bare_props();
    let expected = input.to_vec();
    for (chunk_size, label) in [(None, "single"), (Some(1 << 20), "1mib chunks")] {
        let stream = encode_lzma2_stream(input, 93, chunk_size)
            .unwrap_or_else(|e| panic!("encode failed ({label}): {e}"));
        let out = crate::decode::decode_7z(&stream, &props, input.len() as u64)
            .unwrap_or_else(|e| panic!("decode failed ({label}): {e}"));
        assert_eq!(
            out,
            expected,
            "round-trip mismatch ({label}, {} bytes)",
            input.len()
        );
    }
}

/// The same streams must decode through the Phase-1 wrapper's reader too.
fn assert_rust2_cross_decode(input: &[u8]) {
    let props = bare_props();
    let dict = crate::decode::props_byte_to_dict_size(props[0]).unwrap();
    for (chunk_size, label) in [(None, "single"), (Some(1 << 20), "1mib chunks")] {
        let stream = encode_lzma2_stream(input, 93, chunk_size).unwrap();
        let mut out = Vec::with_capacity(input.len());
        lzma_rust2::Lzma2Reader::new(&stream[..], dict, None)
            .read_to_end(&mut out)
            .unwrap_or_else(|e| panic!("lzma-rust2 cross-decode failed ({label}): {e}"));
        assert_eq!(out, input, "lzma-rust2 cross-decode mismatch ({label})");
    }
}

#[test]
fn native_round_trip_empty() {
    let stream = encode_lzma2_stream(&[], 93, None).unwrap();
    assert_eq!(stream, vec![0x00], "an empty input is the sole end marker");
    assert!(crate::decode::decode_7z(&stream, &bare_props(), 0)
        .unwrap()
        .is_empty());
}

#[test]
fn native_round_trip_one_byte() {
    assert_native_round_trip(b"x");
    assert_rust2_cross_decode(b"x");
}

#[test]
fn native_round_trip_600kib_text() {
    let input = b"the quick brown fox jumps over the lazy dog. ".repeat(14_000);
    assert_native_round_trip(&input);
    assert_rust2_cross_decode(&input);
}

#[test]
fn native_round_trip_5mib_mixed() {
    let input = super::fixtures::mixed(5 << 20);
    assert_native_round_trip(&input);
    assert_rust2_cross_decode(&input);
}

#[test]
fn native_round_trip_all_zero_5mib() {
    let input = vec![0u8; 5 << 20];
    assert_native_round_trip(&input);
    assert_rust2_cross_decode(&input);
}

#[test]
fn native_round_trip_random_64kib() {
    let input = super::fixtures::random_seeded(64 * 1024);
    assert_native_round_trip(&input);
    assert_rust2_cross_decode(&input);
}

/// The incompressible sample walks passthrough chunks (`0x01`), everything
/// else opens with an `0xE0`-family LZMA chunk.
#[test]
fn native_stream_control_bytes() {
    let compressible = b"the quick brown fox jumps over the lazy dog. ".repeat(200);
    let stream = encode_lzma2_stream(&compressible, 93, None).unwrap();
    assert_eq!(
        stream[0] & 0xE0,
        0xE0,
        "compressible stream opens with a 0xE0-family chunk"
    );
    assert_eq!(
        *stream.last().unwrap(),
        0x00,
        "streams terminate with the end marker"
    );

    let random = super::fixtures::random_seeded(64 * 1024);
    let stream = encode_lzma2_stream(&random, 93, None).unwrap();
    assert_eq!(
        stream[0], 0x01,
        "incompressible data takes the passthrough chunks"
    );
    assert_eq!(
        *stream.last().unwrap(),
        0x00,
        "streams terminate with the end marker"
    );
    assert_eq!(
        crate::decode::decode_7z(&stream, &bare_props(), random.len() as u64).unwrap(),
        random
    );
}

/// The production [`encode_7z`] route runs the native path end-to-end: its
/// streams reflect the control-byte shape above and round-trip.
#[test]
fn production_encode_7z_route_stays_native() {
    let input = b"the quick brown fox jumps over the lazy dog. ".repeat(2_000);
    let (props, stream) = encode_7z(&input, DEFAULT_DICT_SIZE).unwrap();
    assert_eq!(props, bare_props(), "the 7z properties blob is unchanged");
    assert_eq!(
        stream[0] & 0xE0,
        0xE0,
        "the production path emits the native 0xE0 chunks"
    );
    let out = crate::decode::decode_7z(&stream, &props, input.len() as u64).unwrap();
    assert_eq!(out, input);
}
