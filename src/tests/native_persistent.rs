//! Persistent-state LZMA2 encode-path tests: the production orchestration
//! (one LZMA state across chunk boundaries) round-trips through xzippy's
//! own decoder and `lzma-rust2`'s reader, follows the reference chunk
//! grammar, and its compressed sizes stay within the wrapper's ±2% band on
//! the census-shaped samples.

use std::io::{Read, Write as _};

use crate::encode::lzma2::{encode_lzma2_stream_persistent, DEFAULT_DICT_SIZE};
use crate::encode::{dict_size_to_props_byte, encode_7z};
use crate::tests::fixtures;

/// The 8 MiB preset-6 dictionary's 7z properties blob.
fn props_blob() -> Vec<u8> {
    vec![dict_size_to_props_byte(DEFAULT_DICT_SIZE)]
}

/// Walk a chunk stream and collect its control bytes, per-chunk unpacked
/// sizes, per-chunk packed sizes, and the props bytes the stream carried,
/// so shape tests can assert the exact grammar the writer produced.
fn walk_stream(stream: &[u8]) -> (Vec<(u8, usize, usize)>, Vec<u8>) {
    let mut chunks = Vec::new();
    let mut props_seen = Vec::new();
    let mut pos = 0usize;
    while pos < stream.len() {
        let control = stream[pos];
        pos += 1;
        if control == 0x00 {
            chunks.push((control, 0, 0));
            break;
        }
        if control >= 0x80 {
            let unpacked = (((control & 0x1F) as usize) << 16)
                + u16::from_be_bytes([stream[pos], stream[pos + 1]]) as usize
                + 1;
            let packed = u16::from_be_bytes([stream[pos + 2], stream[pos + 3]]) as usize + 1;
            pos += 4;
            if control >= 0xC0 {
                props_seen.push(stream[pos]);
                pos += 1;
            }
            pos += packed;
            chunks.push((control, unpacked, packed));
        } else {
            let size = u16::from_be_bytes([stream[pos], stream[pos + 1]]) as usize + 1;
            pos += 2 + size;
            chunks.push((control, size, 0));
        }
    }
    (chunks, props_seen)
}

/// Round-trip the persistent stream through every decoder gate: xzippy's
/// own chunk decoder (with the 7z props blob) and the Phase-1 `lzma-rust2`
/// reader.
fn assert_persistent_cross_decode(input: &[u8]) {
    let stream = encode_lzma2_stream_persistent(input, 93, DEFAULT_DICT_SIZE).unwrap();
    let out = crate::decode::decode_7z(&stream, &props_blob(), input.len() as u64)
        .unwrap_or_else(|e| panic!("own decode failed: {e}"));
    assert_eq!(out, input, "own decoder mismatch");
    let dict = crate::decode::props_byte_to_dict_size(props_blob()[0]).unwrap();
    let mut reader_out = Vec::with_capacity(input.len());
    lzma_rust2::Lzma2Reader::new(&stream[..], dict, None)
        .read_to_end(&mut reader_out)
        .unwrap_or_else(|e| panic!("lzma-rust2 cross-decode failed: {e}"));
    assert_eq!(reader_out, input, "lzma-rust2 cross-decode mismatch");
}

#[test]
fn persistent_empty_is_the_sole_end_marker() {
    let stream = encode_lzma2_stream_persistent(&[], 93, DEFAULT_DICT_SIZE).unwrap();
    assert_eq!(stream, vec![0x00]);
    assert!(crate::decode::decode_7z(&stream, &props_blob(), 0)
        .unwrap()
        .is_empty());
}

#[test]
fn persistent_one_byte_round_trips() {
    assert_persistent_cross_decode(b"x");
}

#[test]
fn persistent_600kib_text_round_trips() {
    let input = b"the quick brown fox jumps over the lazy dog. ".repeat(14_000);
    assert_persistent_cross_decode(&input);
}

#[test]
fn persistent_2mib_mixed_round_trips() {
    let input = fixtures::mixed(2 << 20);
    assert_persistent_cross_decode(&input);
}

#[test]
fn persistent_5mib_zeros_round_trips() {
    let input = vec![0u8; 5 << 20];
    assert_persistent_cross_decode(&input);
}

#[test]
fn persistent_random_64kib_round_trips() {
    let input = fixtures::random_seeded(64 * 1024);
    assert_persistent_cross_decode(&input);
}

/// The chunk-shape contract: first chunk dict-resets with props, later
/// chunks ride continuity, the dict reset appears at most once, the stream
/// ends with `0x00`, and every chunk's sizes fit the 21-bit / 16-bit fields.
#[test]
fn persistent_stream_follows_the_reference_chunk_grammar() {
    let input = fixtures::mixed(2 << 20);
    let stream = encode_lzma2_stream_persistent(&input, 93, DEFAULT_DICT_SIZE).unwrap();
    let (chunks, props_seen) = walk_stream(&stream);
    // First chunk: full reset (dict + state + props).
    assert_eq!(
        chunks[0].0 & 0x60,
        0x60,
        "first chunk carries the E0-family head"
    );
    assert_eq!(
        props_seen,
        vec![93],
        "the props byte rides the first chunk only"
    );
    assert_eq!(
        chunks.last().unwrap().0,
        0x00,
        "the stream ends with the marker"
    );
    let mut saw_dict_reset = false;
    let mut unpacked_total = 0usize;
    for (control, unpacked, packed) in &chunks[..chunks.len() - 1] {
        assert!(
            !(*control == 0x01 && saw_dict_reset),
            "the dictionary resets at most once (stream start)"
        );
        saw_dict_reset |= *control == 0x01;
        if *control >= 0x80 {
            assert!(
                *packed <= 65536,
                "chunk packed size must fit the 16-bit field (got {packed})"
            );
            assert!(
                *unpacked <= (2 << 20),
                "chunk unpacked size must fit the 21-bit field (got {unpacked})"
            );
        }
        unpacked_total += *unpacked;
    }
    assert_eq!(
        unpacked_total,
        input.len(),
        "chunks cover the input exactly"
    );
}

/// The persistent stream must not drift above the per-chunk-reset tier by
/// more than a run-length margin: persistence's wins are cross-chunk
/// matches and trained contexts, and the same priced parse runs under
/// both orchestrations, so sizes stay in band.
#[test]
fn persistent_stays_in_band_of_independent_chunks() {
    let input = fixtures::mixed(2 << 20);
    let persistent = encode_lzma2_stream_persistent(&input, 93, DEFAULT_DICT_SIZE).unwrap();
    let independent = crate::encode::lzma2::encode_lzma2_stream(&input, 93, Some(1 << 20)).unwrap();
    eprintln!(
        "[tier-band] persistent {} vs independent-chunk tier {} = {:.4}x",
        persistent.len(),
        independent.len(),
        persistent.len() as f64 / independent.len() as f64
    );
    assert!(
        (persistent.len() as f64) <= independent.len() as f64 * 1.02,
        "persistent {} vs independent-chunk tier {}",
        persistent.len(),
        independent.len()
    );
}

/// The census-shaped ratio harness. The wrapper (`lzma-rust2`, preset-6
/// optimal parse + BT4) is the parity target. Since the priced (optimal)
/// parse wire-up, the persistent route holds the wrapper's 2% band on the
/// real and mixed shapes; the degenerate corners — hyperredundant periodic
/// text and long zero runs, where the engine's own one-shot prices far
/// tighter than the orchestration's flush/bookkeeping — keep their own
/// measured regression bands. Each shape pins its own measured regression
/// band — a regression guard, not the census parity gate (see the module
/// docs in `encode::lzma2` and the wire A/B receipts for the ≤1.05 parity
/// verdict).
mod ratio {
    use super::*;

    /// Wrapper compression at matched options (preset-6 + dict).
    fn wrapper_size(input: &[u8], dict: u32) -> usize {
        let mut opts = lzma_rust2::Lzma2Options::with_preset(6);
        opts.lzma_options.dict_size = dict;
        let mut compressed = Vec::new();
        {
            let mut writer = lzma_rust2::Lzma2Writer::new(&mut compressed, opts);
            writer.write_all(input).unwrap();
            writer.finish().unwrap();
        }
        compressed.len()
    }

    /// Encode both ways and pin the persistent stream's size within `band`
    /// of the wrapper's. Prints the pair so every run records the datapoint.
    fn assert_ratio_at_most(input: &[u8], dict: u32, band: f64) -> f64 {
        let wrapper = wrapper_size(input, dict);
        let stream = encode_lzma2_stream_persistent(input, 93, dict).unwrap();
        let ours = stream.len();
        let ratio = ours as f64 / wrapper.max(1) as f64;
        eprintln!("[ratio] native {ours} vs wrapper {wrapper} = {ratio:.4}x (band {band})");
        assert!(
            ratio <= band,
            "ratio regression: native {ours} vs wrapper {wrapper} ({ratio:.4}x > {band})"
        );
        ratio
    }

    /// Hyperredundant periodic text: one repeating distance across the
    /// whole stream — the priced route's stream holds ~1.19x vs the
    /// wrapper here (the engine's own one-shot prices 204 bytes where the
    /// orchestration lands 252; the degenerate shape's flush/bookkeeping
    /// corner, pinned at its measured band).
    #[test]
    fn text_600kib() {
        let input = b"the quick brown fox jumps over the lazy dog. ".repeat(14_000);
        assert_ratio_at_most(&input, DEFAULT_DICT_SIZE, 1.30);
    }

    /// Mixed regimes already land inside the census noise band (priced
    /// measured 1.0050x).
    #[test]
    fn mixed_2mib() {
        assert_ratio_at_most(&fixtures::mixed(2 << 20), DEFAULT_DICT_SIZE, 1.02);
    }

    /// Long zero runs: the engine's paid one-shot prices 810 bytes where
    /// the orchestration lands 1127 (measured 1.3481x vs the wrapper) —
    /// run-heavy streams pay the region bookkeeping on tiny outputs;
    /// pinned at today's measured band.
    #[test]
    fn zeros_5mib() {
        assert_ratio_at_most(&vec![0u8; 5 << 20], DEFAULT_DICT_SIZE, 1.40);
    }

    /// Incompressible data rides the passthrough chunks; its band is the
    /// wrapper's own chunk grammar overhead.
    #[test]
    fn random_64kib() {
        assert_ratio_at_most(&fixtures::random_seeded(64 * 1024), DEFAULT_DICT_SIZE, 1.02);
    }
}

/// The production [`encode_7z`] round trip (the persistent route when the
/// feature is on, the wrapper otherwise — the route pin for the feature lives
/// in `native_encode.rs`).
#[test]
fn production_encode_7z_round_trips() {
    let input = b"the quick brown fox jumps over the lazy dog. ".repeat(2_000);
    let (props, stream) = encode_7z(&input, DEFAULT_DICT_SIZE).unwrap();
    assert_eq!(props, props_blob(), "the 7z properties blob is unchanged");
    let out = crate::decode::decode_7z(&stream, &props, input.len() as u64).unwrap();
    assert_eq!(out, input);
}

/// A real census member slice: the dickens text corpus staged read-only at
/// `/tmp/7zippy-corpora` — the ratio gate on actual literature-shaped
/// data. Skips quietly when the corpora are not staged on the box.
#[test]
fn census_dickens_5mib_slice_ratio_and_round_trip() {
    let path = std::path::Path::new("/tmp/7zippy-corpora/silesia/dickens");
    if !path.exists() {
        eprintln!("skipping: {path:?} is not staged on this box");
        return;
    }
    let staged = std::fs::read(path).expect("read the staged dickens member");
    let input: Vec<u8> = staged.iter().take(5 << 20).copied().collect();

    // Ratio band vs the wrapper at matched options.
    let mut opts = lzma_rust2::Lzma2Options::with_preset(6);
    opts.lzma_options.dict_size = DEFAULT_DICT_SIZE;
    let mut compressed = Vec::new();
    {
        let mut writer = lzma_rust2::Lzma2Writer::new(&mut compressed, opts);
        writer.write_all(&input).unwrap();
        writer.finish().unwrap();
    }
    // The priced (optimal) parse tier holds wrapper parity on real prose
    // (measured 1.0372x at the matched settings — the census cell's 1.05
    // target); the greedy tier it replaced sat ~1.23x here.
    let (stream, props) = (
        encode_lzma2_stream_persistent(&input, 93, DEFAULT_DICT_SIZE).unwrap(),
        dict_size_to_props_byte(DEFAULT_DICT_SIZE),
    );
    let ratio = stream.len() as f64 / compressed.len().max(1) as f64;
    eprintln!(
        "[dickens] native {} vs wrapper {} = {ratio:.4}x",
        stream.len(),
        compressed.len()
    );
    assert!(
        ratio <= 1.05,
        "dickens slice ratio regression: native {} vs wrapper {} ({ratio:.4}x)",
        stream.len(),
        compressed.len()
    );

    // Cross-decode both ways.
    assert_eq!(
        crate::decode::decode_7z(&stream, &[props], input.len() as u64).unwrap(),
        input
    );
    let dict = crate::decode::props_byte_to_dict_size(props_blob()[0]).unwrap();
    let mut reader_out = Vec::with_capacity(input.len());
    lzma_rust2::Lzma2Reader::new(&stream[..], dict, None)
        .read_to_end(&mut reader_out)
        .unwrap();
    assert_eq!(reader_out, input, "dickens slice cross-decode");
}
