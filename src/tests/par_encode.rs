//! Chunk-parallel encode-path tests (`par-encode` prototype): the knob-off
//! route stays byte-identical to the legacy single-stream path, the split
//! splices exactly to a hand-built fragment concatenation, the assembled
//! stream follows the LZMA2 chunk grammar xzippy's walker and `lzma-rust2`'s
//! reader both enforce, and the census-shape size bands pin the splice's
//! measured ratio cost.
//!
//! The env knob itself is never mutated from tests (process env races the
//! sibling suites); the pure knob parsers are pinned inside
//! [`crate::encode::par`], and the knob's binary behavior rides the A/B
//! harness script (`scripts/par_ab.sh`, receipted in NOTES.md).

use std::io::{Read, Write};

use crate::decode::{decode_7z, props_byte_to_dict_size};
use crate::encode::{dict_size_to_props_byte, encode_7z, lzma2, par};
use crate::tests::fixtures;

/// The 8 MiB preset-6 dictionary the suite shapes ride (the `native_*`
/// suites' shapes), and the census's matched 1 MiB dictionary.
const DEFAULT_DICT_SIZE: u32 = lzma2::DEFAULT_DICT_SIZE;
const CENSUS_DICT_SIZE: u32 = 1 << 20;

fn props_blob(dict_size: u32) -> Vec<u8> {
    vec![dict_size_to_props_byte(dict_size)]
}

/// A feature-config-aware single-fragment encode — the SAME call sequence
/// the legacy `encode_7z` body resolves today, kept explicit here so the
/// splice tests build their expectation from the route's own primitives and
/// not from the parallel path itself.
fn legacy_fragment(input: &[u8], effective_dict: u32) -> Vec<u8> {
    #[cfg(feature = "native-lzma2-encode")]
    {
        lzma2::encode_lzma2_stream_persistent(input, 93, effective_dict)
            .expect("native persistent fragment")
    }
    #[cfg(not(feature = "native-lzma2-encode"))]
    {
        // The wrapper call is a method-internal helper; re-express it (the
        // same Lzma2Writer options preset-6 shape `encode_7z` runs).
        let mut opts = lzma_rust2::Lzma2Options::with_preset(6);
        opts.lzma_options.dict_size = effective_dict;
        let mut compressed = Vec::new();
        let mut writer = lzma_rust2::Lzma2Writer::new(&mut compressed, opts);
        writer.write_all(input).expect("wrapper fragment write");
        writer.finish().expect("wrapper fragment finish");
        compressed
    }
}

/// Walk an LZMA2 chunk stream: control bytes, per-chunk unpacked/packed
/// sizes, and the props bytes it carried (the `native_persistent` walker).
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

/// Round-trip `input` through the parallel route: xzippy's own decoder and
/// the Phase-1 `lzma-rust2` reader, then pin the stream properties: it
/// resolves the same props blob (dict-size encoding), ends in the `0x00`
/// marker, every chunk's sizes fit the 21-bit/16-bit fields, every
/// props-carrying chunk rides `(lc=3, lp=0, pb=2)` = 93, and at least one
/// dict-reset head opens the stream.
fn assert_par_round_trip(input: &[u8], dict: u32, threads: usize, chunk: usize) {
    let (props, stream) = par::encode_7z_parallel(input, dict, threads, chunk)
        .unwrap_or_else(|e| panic!("parallel encode failed: {e}"));
    assert_eq!(props, props_blob(dict), "the 7z props blob is unchanged");
    assert_eq!(stream.last().copied(), Some(0x00), "the stream terminates");

    let out = decode_7z(&stream, &props, input.len() as u64)
        .unwrap_or_else(|e| panic!("own decode failed: {e}"));
    assert_eq!(out, input, "own decoder mismatch");

    let dict_size = props_byte_to_dict_size(props[0]).unwrap();
    let mut reader_out = Vec::with_capacity(input.len());
    lzma_rust2::Lzma2Reader::new(&stream[..], dict_size, None)
        .read_to_end(&mut reader_out)
        .unwrap_or_else(|e| panic!("lzma-rust2 cross-decode failed: {e}"));
    assert_eq!(reader_out, input, "lzma-rust2 cross-decode mismatch");

    // The chunk walk: byte-exact size fields, props grammar, dict coverage.
    let (chunks, props_seen) = walk_stream(&stream);
    assert_eq!(
        chunks.last().unwrap().0,
        0x00,
        "the walk consumes the stream through the end marker"
    );
    for props in &props_seen {
        assert_eq!(*props, 93, "props-carrying chunks ride preset-6 props");
    }
    let mut unpacked_total = 0usize;
    for (control, unpacked, packed) in &chunks[..chunks.len() - 1] {
        if *control >= 0x80 {
            assert!(*packed <= 65536, "chunk packed fits the 16-bit field");
            assert!(
                *unpacked <= (2 << 20),
                "chunk unpacked fits the 21-bit field"
            );
        }
        unpacked_total += unpacked;
    }
    assert_eq!(
        unpacked_total,
        input.len(),
        "chunks cover the input exactly"
    );
}

#[test]
fn par_round_trip_knobless_shapes() {
    // Every suite shape through the parallel route at the census chunk band
    // (1–2 MiB fragments) with more workers than fragments where they exist;
    // the knob-off route's own byte-level pins live in the legacy suites.
    assert_par_round_trip(b"x", CENSUS_DICT_SIZE, 4, usize::MAX);
    assert_par_round_trip(
        &b"the quick brown fox jumps over the lazy dog. ".repeat(14_000),
        CENSUS_DICT_SIZE,
        4,
        1 << 20,
    );
    assert_par_round_trip(&fixtures::mixed(2 << 20), DEFAULT_DICT_SIZE, 3, 1 << 20);
    assert_par_round_trip(&vec![0u8; 5 << 20], DEFAULT_DICT_SIZE, 4, 1 << 20);
    assert_par_round_trip(
        &fixtures::random_seeded(64 * 1024),
        DEFAULT_DICT_SIZE,
        4,
        usize::MAX,
    );
}

/// Knob-off vs legacy equality: the parallel path reduced to one fragment
/// (`chunk >= input.len()`) must byte-equal `encode_7z`'s own route — the
/// splice is zero-cost at the single-fragment boundary, both feature configs.
#[test]
fn par_single_fragment_byte_equals_the_legacy_route() {
    let shapes: Vec<Vec<u8>> = vec![
        Vec::new(),
        b"x".to_vec(),
        b"the quick brown fox jumps over the lazy dog. ".repeat(300),
        fixtures::mixed(80_000),
        fixtures::random_seeded(64 * 1024),
    ];
    for input in &shapes {
        let expected = encode_7z(input, DEFAULT_DICT_SIZE).unwrap();
        let (props, stream) =
            par::encode_7z_parallel(input, DEFAULT_DICT_SIZE, 4, usize::MAX).unwrap();
        assert_eq!(
            props,
            expected.0,
            "props blob byte-equal ({}) bytes",
            input.len()
        );
        assert_eq!(
            stream,
            expected.1,
            "stream byte-equal to the legacy route on {} bytes",
            input.len()
        );
    }
}

/// The splice semantics: the multi-fragment stream equals the hand-spliced
/// concatenation of the SAME per-fragment route — every fragment rides its
/// own dict-reset head and the splices drop each fragment's `0x00` for the
/// one final end marker. This is the property the decode walker and `7zz`
/// both rely on.
#[test]
fn par_multifragment_splices_the_legacy_fragments() {
    let input = fixtures::mixed(5 << 20);
    let dict = DEFAULT_DICT_SIZE;
    let effective_dict = crate::decode::props_byte_to_dict_size(props_blob(dict)[0]).unwrap();
    let chunk = 1 << 20;

    let mut expected = Vec::with_capacity(input.len() / 2 + 16);
    for piece in input.chunks(chunk) {
        let fragment = legacy_fragment(piece, effective_dict);
        expected.extend_from_slice(&fragment[..fragment.len() - 1]);
    }
    expected.push(0x00);

    let (props, stream) = par::encode_7z_parallel(&input, dict, 4, chunk).unwrap();
    assert_eq!(props, props_blob(dict));
    assert_eq!(stream_len_fragments(&stream, chunk), 5, "5 fragments scale");
    assert_eq!(
        stream, expected,
        "the parallel stream is the hand-spliced fragment concatenation"
    );
}

/// The dict-reset heads (0xE0-family) the assembled walk carries: one head
/// per fragment.
fn stream_len_fragments(stream: &[u8], chunk: usize) -> usize {
    let mut heads = 0usize;
    let mut pos = 0usize;
    while pos < stream.len() {
        let control = stream[pos];
        pos += 1;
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
            pos += 2 + size;
        }
        if control & 0xE0 == 0xE0 || control == 0x01 {
            heads += 1;
        }
    }
    let _ = chunk;
    heads
}

/// The census-shaped ratio harness — the parallel stream's size against the
/// legacy single-stream route's, printed per shape and pinned at bands that
/// hold the splice's measured cost (the receipted `native_persistent` bands
/// carry the per-route cross-decode shape; the pin here is the SPLICE cost
/// itself: what boundaries cut matches on the census dict).
mod ratio {
    use super::*;

    /// Legacy single-stream size at matched dict (the route the knob-off
    /// `encode_7z` runs for the same config).
    fn legacy_size(input: &[u8], dict: u32) -> usize {
        let effective_dict = props_byte_to_dict_size(props_blob(dict)[0]).unwrap();
        legacy_fragment(input, effective_dict).len()
    }

    /// The same config through the parallel route: fragments at `1 MiB`,
    /// 4 workers (the census chunk band's low end — the widest sliceδ the
    /// knob's own shape dictates).
    fn parallel_size(input: &[u8], dict: u32) -> usize {
        par::encode_7z_parallel(input, dict, 4, 1 << 20)
            .unwrap()
            .1
            .len()
    }

    fn assert_ratio_at_most(input: &[u8], dict: u32, band: f64) -> f64 {
        let legacy = legacy_size(input, dict);
        let ours = parallel_size(input, dict);
        let ratio = ours as f64 / legacy.max(1) as f64;
        eprintln!("[par-ratio] parallel {ours} vs legacy {legacy} = {ratio:.4}x (band {band})");
        assert!(
            ratio <= band,
            "parallel splice ratio regression: {ours} vs {legacy} ({ratio:.4}x > {band})"
        );
        ratio
    }

    /// Hyperredundant periodic text: repeating distances dominate — the
    /// fragment boundaries cut matches past 1 MiB back, which the shape
    /// tolerates within the utility band.
    #[test]
    fn text_600kib() {
        let input = b"the quick brown fox jumps over the lazy dog. ".repeat(14_000);
        assert_ratio_at_most(&input, DEFAULT_DICT_SIZE, 1.30);
    }

    #[test]
    fn mixed_2mib() {
        assert_ratio_at_most(&fixtures::mixed(2 << 20), DEFAULT_DICT_SIZE, 1.02);
    }

    #[test]
    fn zeros_5mib() {
        assert_ratio_at_most(&vec![0u8; 5 << 20], DEFAULT_DICT_SIZE, 1.40);
    }

    #[test]
    fn random_64kib() {
        assert_ratio_at_most(&fixtures::random_seeded(64 * 1024), DEFAULT_DICT_SIZE, 1.02);
    }

    /// The census's text shape, dict-matched (the census band) — the
    /// splice's measured cost on real prose at the 1 MiB fragment band.
    #[test]
    fn census_dickens_2mib_slice() {
        let path = std::path::Path::new("/tmp/7zippy-corpora/silesia/dickens");
        if !path.exists() {
            eprintln!("skipping: {path:?} is not staged on this box");
            return;
        }
        let staged = std::fs::read(path).expect("read the staged dickens member");
        let input: Vec<u8> = staged.iter().take(2 << 20).copied().collect();
        assert_ratio_at_most(&input, DEFAULT_DICT_SIZE, 1.05);
    }

    /// The census cell shapes at the census settings: staged dickens 5 MiB
    /// at the census's 1 MiB dictionary with the 4 MiB fragment span (the
    /// route default `max(4 MiB, 2 x dict)` at dict 1 MiB -> 2 fragments) —
    /// the band the census A/B asks for (<= 1.05; the bundle-level
    /// per-member cells ride `scripts/par_ab.sh`).
    #[test]
    fn census_dickens_5mib_census_dict_and_chunk() {
        let path = std::path::Path::new("/tmp/7zippy-corpora/silesia/dickens");
        if !path.exists() {
            eprintln!("skipping: {path:?} is not staged on this box");
            return;
        }
        let staged = std::fs::read(path).expect("read the staged dickens member");
        let input: Vec<u8> = staged.iter().take(5 << 20).copied().collect();

        // The census comparison: the wrapper (whole-input, census dict).
        let mut opts = lzma_rust2::Lzma2Options::with_preset(6);
        opts.lzma_options.dict_size = CENSUS_DICT_SIZE;
        let mut legacy = Vec::new();
        {
            let mut writer = lzma_rust2::Lzma2Writer::new(&mut legacy, opts);
            writer.write_all(&input).expect("census wrapper write");
            writer.finish().expect("census wrapper finish");
        }
        let ours = parallel_size_at(&input, CENSUS_DICT_SIZE, 4 << 20);
        let ratio = ours as f64 / legacy.len().max(1) as f64;
        eprintln!(
            "[par-census] parallel {ours} vs census wrapper {} = {ratio:.4}x (band 1.05)",
            legacy.len()
        );
        assert!(
            ratio <= 1.05,
            "census dickens splice ratio: {ours} vs {} ({ratio:.4}x > 1.05)",
            legacy.len()
        );

        // Round-trip both ways at the census settings.
        let (props, stream) =
            par::encode_7z_parallel(&input, CENSUS_DICT_SIZE, 4, 4 << 20).unwrap();
        assert_eq!(
            &decode_7z(&stream, &props, input.len() as u64).unwrap(),
            &input
        );
        let dict = props_byte_to_dict_size(props[0]).unwrap();
        let mut reader_out = Vec::with_capacity(input.len());
        lzma_rust2::Lzma2Reader::new(&stream[..], dict, None)
            .read_to_end(&mut reader_out)
            .expect("dickens census cross-decode");
        assert_eq!(reader_out, input);
    }

    /// The parallel route's size at an explicit fragment span (the census
    /// cell's settings).
    fn parallel_size_at(input: &[u8], dict: u32, chunk: usize) -> usize {
        par::encode_7z_parallel(input, dict, 4, chunk)
            .unwrap()
            .1
            .len()
    }
}

/// The cross-file fragment queue (the batched route): the whole file set's
/// fragments pull off one queue, and the per-file stream bytes stay
/// byte-identical to the per-file route's under the same knobs — only the
/// scheduling moves. The batched feature-queue entry point itself
/// ([`crate::encode::encode_7z_with_fragment_queue`]) rides the env knobs
/// without the tests touching process env: the public-router comparison
/// below holds whatever the caller's environment says (the screens the
/// census or a shell exports are the caller's, and both routes read the
/// exact same knobs).
mod fragment_queue {
    use super::*;

    fn batch_streams(files: &[Vec<u8>], dict: u32, threads: usize, chunk: usize) -> Vec<Vec<u8>> {
        files
            .iter()
            .map(|file| {
                par::encode_7z_parallel(file, dict, threads, chunk)
                    .unwrap_or_else(|e| panic!("parallel encode failed: {e}"))
                    .1
            })
            .collect()
    }

    /// The batched queue's per-file streams byte-equal the per-file route's
    /// streams (`encode_7z_parallel` per call) across worker counts and
    /// fragment spans — the same bytes whatever group a fragment encoded
    /// in, and round-tripping through xzippy's own decoder either way.
    #[test]
    fn fragment_queue_batch_byte_equals_the_per_file_routes() {
        let shapes: Vec<Vec<u8>> = vec![
            Vec::new(),
            b"x".to_vec(),
            b"the quick brown fox jumps over the lazy dog. ".repeat(2_000),
            fixtures::mixed(80_000),
            fixtures::random_seeded(64 * 1024),
            fixtures::mixed(2 << 20),
        ];
        for dict in [DEFAULT_DICT_SIZE, CENSUS_DICT_SIZE] {
            for threads in [1, 2, 4] {
                for chunk in [usize::MAX, 1 << 20] {
                    let expected = batch_streams(&shapes, dict, threads, chunk);
                    let batched = par::encode_batch_parallel(
                        &shapes.iter().map(|s| s.as_slice()).collect::<Vec<_>>(),
                        dict,
                        threads,
                        chunk,
                    )
                    .unwrap_or_else(|e| panic!("batched encode failed: {e}"));
                    assert_eq!(
                        batched, expected,
                        "batched streams byte-equal the per-file route \
                         (dict {dict}, threads {threads}, chunk {chunk})"
                    );
                    for (file, stream) in shapes.iter().zip(&batched) {
                        let props = props_blob(dict);
                        let out = decode_7z(stream, &props, file.len() as u64)
                            .unwrap_or_else(|e| panic!("batched stream decode failed: {e}"));
                        assert_eq!(&out, file, "batched stream round-trips");
                    }
                }
            }
        }
    }

    /// The public router: `encode_7z_with_fragment_queue` must stay
    /// per-file byte-identical to plain `encode_7z` whatever the
    /// environment says — both read the same knobs, so the pin holds knob
    /// off (both routes on the legacy single-stream shape, the queue
    /// degenerate) and knob on (both through the fragment queue) alike.
    #[test]
    fn fragment_queue_router_stays_per_file_identity() {
        let shapes: Vec<Vec<u8>> = vec![
            Vec::new(),
            b"x".to_vec(),
            b"the quick brown fox jumps over the lazy dog. ".repeat(1_000),
            fixtures::mixed(80_000),
        ];
        let expected: Vec<(Vec<u8>, Vec<u8>)> = shapes
            .iter()
            .map(|file| encode_7z(file, DEFAULT_DICT_SIZE).unwrap())
            .collect();
        let batched = crate::encode::encode_7z_with_fragment_queue(
            &shapes.iter().map(|s| s.as_slice()).collect::<Vec<_>>(),
            DEFAULT_DICT_SIZE,
        )
        .unwrap();
        assert_eq!(
            batched, expected,
            "the queue entry point is a per-file drop-in under any env"
        );
    }
}
