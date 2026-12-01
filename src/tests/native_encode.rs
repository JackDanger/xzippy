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

/// The `native-lzma2-encode` feature's priced (optimal) parse route: the
/// production `encode_7z` path under the feature and its receipts — the
/// producer pin (the native orchestrator's stream via the chunk-header
/// shape), the parse-tier pin (priced ≥1.2% under the greedy tier on a
/// real text slice, lazippy's `encode_lzma_raw` as the greedy reference),
/// the wrapper ratio band on the census text shape, and decode-compat on
/// the census shapes.
#[cfg(feature = "native-lzma2-encode")]
mod priced_route {
    use crate::tests::fixtures;
    use std::io::{Read, Write as _};

    use crate::encode::lzma2::{encode_lzma2_stream_persistent, DEFAULT_DICT_SIZE};
    use crate::encode::{dict_size_to_props_byte, encode_7z};

    /// The census's matched dictionary: 1 MiB, what `-mlzma2:1m` encodes.
    const CENSUS_DICT_SIZE: u32 = 1 << 20;

    /// ~644 KB of periodic literature-shaped text: a degenerate
    /// compression shape (one repeating distance) — it keeps regression
    /// bands, not the parity pins (see the `ratio` module in
    /// `native_persistent.rs` for its pre-existing band).
    fn text_600kib() -> Vec<u8> {
        b"the quick brown fox jumps over the lazy dog. ".repeat(14_000)
    }

    /// A ~600 KB slice of real prose (the census's text shape, dickens) —
    /// the "text-like sample" the tier and ratio pins ride on. None when
    /// the corpora are not staged on the box; the pins then skip quietly,
    /// like the `ratio` module's dickens gate.
    fn real_text_600kib() -> Option<Vec<u8>> {
        let path = std::path::Path::new("/tmp/7zippy-corpora/silesia/dickens");
        if !path.exists() {
            eprintln!("[skip] /tmp/7zippy-corpora/silesia/dickens is not staged on this box");
            return None;
        }
        let staged = std::fs::read(path).expect("read the staged dickens member");
        Some(staged.iter().take(600 * 1024).copied().collect())
    }

    /// Wrapper size at matched options (preset 6 + dict), the parity target.
    fn wrapper_size(input: &[u8], dict: u32) -> usize {
        let mut opts = lzma_rust2::Lzma2Options::with_preset(6);
        opts.lzma_options.dict_size = dict;
        let mut compressed = Vec::new();
        let mut writer = lzma_rust2::Lzma2Writer::new(&mut compressed, opts);
        writer.write_all(input).unwrap();
        writer.finish().unwrap();
        compressed.len()
    }

    /// Producer pin: the routed `encode_7z` stream IS the native
    /// orchestrator's stream — byte-equal to `encode_lzma2_stream_persistent`
    /// at matched props/dict and wearing its chunk-header shape (a silent
    /// re-wire onto the wrapper breaks byte-equality on this sample; the
    /// wrapper's stream differs byte-for-byte there).
    #[test]
    fn routed_producer_is_the_native_priced_stream() {
        let input = text_600kib();
        let (props, stream) = encode_7z(&input, DEFAULT_DICT_SIZE).unwrap();
        assert_eq!(
            props,
            vec![dict_size_to_props_byte(DEFAULT_DICT_SIZE)],
            "the 7z properties blob is unchanged"
        );

        let native = encode_lzma2_stream_persistent(&input, 93, DEFAULT_DICT_SIZE).unwrap();
        assert_eq!(
            stream, native,
            "encode_7z must emit the native orchestrator's priced stream"
        );

        assert_eq!(
            stream[0] & 0xE0,
            0xE0,
            "the native stream opens with the E0-family full-reset head"
        );
        assert_eq!(
            *stream.last().unwrap(),
            0x00,
            "the stream ends with the end marker"
        );
    }

    /// Parse-tier pin: the routed (priced) stream sits ≥1.2% under the
    /// greedy tier's LZMA1 stream on real prose. lazippy's `encode_lzma_raw`
    /// is the greedy reference — xzippy's per-chunk tier runs the priced
    /// one-shot itself since the wire-up, so the greedy reference comes
    /// from the engine behind it. Sample: the ~600 KB real text slice at
    /// the census's matched dictionary (measured 0.88x: the priced parse's
    /// own win over greedy).
    #[test]
    fn priced_stream_beats_the_greedy_tier_on_text() {
        let Some(input) = real_text_600kib() else {
            return;
        };
        let (_, stream) = encode_7z(&input, CENSUS_DICT_SIZE).unwrap();
        let (_props, greedy) =
            lazippy::enc::encode_lzma_raw(&input, 3, 0, 2, CENSUS_DICT_SIZE, false).unwrap();
        let ratio = stream.len() as f64 / greedy.len() as f64;
        eprintln!(
            "[priced-pin] routed {} vs greedy tier {} = {ratio:.4}x (pin <= 0.988)",
            stream.len(),
            greedy.len()
        );
        assert!(
            ratio <= 0.988,
            "the priced route must sit >=1.2% under the greedy tier: {ratio:.4}x"
        );
    }

    /// The census-shaped ratio pin: the priced route's stream lands within
    /// 2% of the wrapper's on the ~600 KB real text slice at the matched
    /// dictionary (never worse than the 1.03x hard floor) — the ratio row
    /// the census A/B asked the wire-up for (measured 1.0066x).
    #[test]
    fn priced_stream_holds_the_wrapper_ratio_band_on_text() {
        let Some(input) = real_text_600kib() else {
            return;
        };
        let (_, stream) = encode_7z(&input, CENSUS_DICT_SIZE).unwrap();
        let wrapper = wrapper_size(&input, CENSUS_DICT_SIZE);
        let ratio = stream.len() as f64 / wrapper.max(1) as f64;
        eprintln!(
            "[priced-band] native {native} vs wrapper {wrapper} = {ratio:.4}x (band 1.02, floor 1.03)",
            native = stream.len(),
        );
        assert!(
            ratio <= 1.02,
            "ratio regression: native {} vs wrapper {} ({ratio:.4}x > 1.02)",
            stream.len(),
            wrapper,
        );
    }

    /// The routed priced stream round-trips through every decode gate on
    /// the census shapes: xzippy's own 7z decoder and the Phase-1
    /// `lzma-rust2` reader (the 7zz archive-level gate rides the umbrella's
    /// `layer5_cross::seven_zip_reads_our_lzma2_archive` oracle test).
    #[test]
    fn priced_stream_decode_compat_on_census_shapes() {
        let samples: Vec<(&str, Vec<u8>)> = vec![
            ("text", text_600kib()),
            ("mixed", fixtures::mixed(2 << 20)),
            ("zeros", fixtures::zeros(5 << 20)),
            ("random", fixtures::random_seeded(64 * 1024)),
        ];
        let dict =
            crate::decode::props_byte_to_dict_size(dict_size_to_props_byte(DEFAULT_DICT_SIZE))
                .unwrap();
        for (shape, input) in &samples {
            let (props, stream) = encode_7z(input, DEFAULT_DICT_SIZE)
                .unwrap_or_else(|e| panic!("encode failed ({shape}): {e}"));
            let own = crate::decode::decode_7z(&stream, &props, input.len() as u64)
                .unwrap_or_else(|e| panic!("own decode failed ({shape}): {e}"));
            assert_eq!(&own, input, "own decoder mismatch on {shape}");
            let mut reader_out = Vec::with_capacity(input.len());
            lzma_rust2::Lzma2Reader::new(&stream[..], dict, None)
                .read_to_end(&mut reader_out)
                .unwrap_or_else(|e| panic!("lzma-rust2 cross-decode failed ({shape}): {e}"));
            assert_eq!(
                &reader_out, input,
                "lzma-rust2 cross-decode mismatch on {shape}"
            );
        }
    }

    /// The wire-up's empty-input contract rides the feature path too: the
    /// routed producer emits the sole `0x00` end marker.
    #[test]
    fn priced_route_empty_is_the_sole_end_marker() {
        let (props, stream) = encode_7z(&[], DEFAULT_DICT_SIZE).unwrap();
        assert_eq!(props, vec![dict_size_to_props_byte(DEFAULT_DICT_SIZE)]);
        assert_eq!(stream, vec![0x00]);
        assert!(crate::decode::decode_7z(&stream, &props, 0)
            .unwrap()
            .is_empty());
    }
}
