//! Window differential gate: the output-backed window (`FlatWindow`, the
//! production shape behind `decode_7z`) must decode every input exactly as
//! lazippy's ring dictionary (`RingWindow`, `decode_7z_ring_window`) does —
//! the same bytes for valid streams, and the same error (or the same bytes)
//! for corrupted, truncated, mis-sized and garbage ones. Template: lazippy's
//! `src/tests/window_shapes.rs` (lazippy#21).
//!
//! Window wrap is the case that matters, so most streams use the 4 KiB
//! minimum dictionary (props byte 0) over inputs many times larger: the ring
//! wraps hundreds of times and matches reach right up to the window edge.
//! The LZMA2-specific shapes ride along: mid-stream dictionary resets (the
//! chunk-parallel splice, one `0xE0`/`0x01` head per fragment), uncompressed
//! chunks with and without a dict reset (`0x01`/`0x02`), state resets after
//! them (`0xA0`/`0xC0`), and 7zz's own trained-resume fixture.

use std::io::Write as _;

use crate::decode::{decode_7z, decode_7z_ring_window};
use crate::encode::{encode_7z_with_backend, EncodeBackend};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// Mixed-entropy input: repeated phrases at varying distances (long
/// matches, rep matches, overlapping RLE runs, back-references past a 4 KiB
/// window) interleaved with noise and incompressible stretches.
fn sample(rng: &mut Rng, len: usize) -> Vec<u8> {
    let words: [&[u8]; 6] = [
        b"xzippy ",
        b"window ",
        b"output-backed ",
        b"\x00\x00\x00\x00",
        b"abababab",
        b"zz",
    ];
    let mut v = Vec::with_capacity(len);
    while v.len() < len {
        match rng.next() % 7 {
            0 => v.push(rng.next() as u8),
            1 if v.len() > 300 => {
                let d = 1 + (rng.next() % 6000).min(v.len() as u64 - 1) as usize;
                let n = 2 + (rng.next() % 300) as usize;
                for _ in 0..n {
                    let b = v[v.len() - d];
                    v.push(b);
                }
            }
            2 => {
                let b = rng.next() as u8;
                let n = 1 + (rng.next() % 300) as usize;
                v.extend(std::iter::repeat_n(b, n));
            }
            3 if rng.next().is_multiple_of(16) => {
                // An incompressible stretch long enough to force uncompressed
                // passthrough chunks mid-stream.
                for _ in 0..70_000 {
                    v.push(rng.next() as u8);
                }
            }
            _ => v.extend_from_slice(words[(rng.next() % 6) as usize]),
        }
    }
    v.truncate(len);
    v
}

/// Compare the two window shapes on one input.
fn same(stream: &[u8], props: &[u8], size: u64, what: &str) -> bool {
    let flat = decode_7z(stream, props, size);
    let ring = decode_7z_ring_window(stream, props, size);
    match (&ring, &flat) {
        (Ok(a), Ok(b)) => assert!(a == b, "{what}: window shapes decoded different bytes"),
        (Err(a), Err(b)) => assert_eq!(
            a.to_string(),
            b.to_string(),
            "{what}: window shapes errored differently"
        ),
        _ => panic!(
            "{what}: one shape decoded, the other errored (ring ok: {}, flat ok: {})",
            ring.is_ok(),
            flat.is_ok()
        ),
    }
    ring.is_ok()
}

/// The `lzma-rust2` writer at explicit lc/lp/pb and dict: exercises literal
/// contexts the native encoder (pinned to lc=3/lp=0/pb=2) never writes.
fn rust2_stream(data: &[u8], dict: u32, lc: u32, lp: u32, pb: u32) -> Vec<u8> {
    let mut opts = lzma_rust2::Lzma2Options::with_preset(6);
    opts.lzma_options.dict_size = dict;
    opts.lzma_options.lc = lc;
    opts.lzma_options.lp = lp;
    opts.lzma_options.pb = pb;
    let mut out = Vec::new();
    let mut w = lzma_rust2::Lzma2Writer::new(&mut out, opts);
    w.write_all(data).unwrap();
    w.finish().unwrap();
    out
}

/// Valid streams of every writer this crate carries, plus their
/// corrupted / truncated / mis-sized variants.
#[test]
fn window_shapes_decode_identically_lzma2() {
    let mut rng = Rng(0x005E_ED0F_0A71);
    // props byte 0 = 4 KiB dict and 2 = 8 KiB (the ring wraps constantly),
    // 12 = 256 KiB. The lzma-rust2 writer panics on some inputs at a 4 KiB
    // dict (lz_encoder.rs:341, 0.16.5; study/decode-output-window.md), so
    // the 4 KiB rows ride the native writers only.
    for (props_byte, dict) in [(0u8, 4096u32), (2, 8192), (12, 256 << 10)] {
        let rust2_ok = dict > 4096;
        let props = [props_byte];
        for len in [1usize, 300, 5_000, 200_000, 900_000] {
            let data = sample(&mut rng, len);
            let mut streams: Vec<(String, Vec<u8>)> = vec![
                (
                    "greedy".into(),
                    encode_7z_with_backend(&data, dict, EncodeBackend::NativeGreedy)
                        .unwrap()
                        .1,
                ),
                (
                    "priced:0".into(),
                    encode_7z_with_backend(&data, dict, EncodeBackend::NativePricedAt { depth: 0 })
                        .unwrap()
                        .1,
                ),
                // Mid-stream dictionary resets: the chunk-parallel splice.
                (
                    "par-64k".into(),
                    crate::encode::par::encode_7z_parallel(&data, dict, 2, 64 << 10)
                        .unwrap()
                        .1,
                ),
            ];
            if rust2_ok {
                streams.push((
                    "wrapper".into(),
                    encode_7z_with_backend(&data, dict, EncodeBackend::Wrapper)
                        .unwrap()
                        .1,
                ));
            }
            for (lc, lp, pb) in [(0, 0, 0), (1, 2, 2), (4, 0, 0), (2, 2, 1)] {
                if !rust2_ok {
                    break;
                }
                streams.push((
                    format!("rust2 lc{lc}lp{lp}pb{pb}"),
                    rust2_stream(&data, dict, lc, lp, pb),
                ));
            }
            for (name, stream) in &streams {
                let what = format!("{name} dict={dict} len={len}");
                assert!(
                    same(stream, &props, len as u64, &what),
                    "{what}: valid stream failed to decode"
                );
                // Mis-declared sizes: short (stops mid-stream: the end
                // marker check fires) and long (truncation).
                same(stream, &props, len as u64 / 2, &format!("{what} short"));
                same(stream, &props, len as u64 + 7, &format!("{what} long"));
                // Truncations.
                for cut in [1usize, 5, stream.len() / 3, stream.len() / 2] {
                    if cut < stream.len() {
                        same(
                            &stream[..stream.len() - cut],
                            &props,
                            len as u64,
                            &format!("{what} cut{cut}"),
                        );
                    }
                }
                // Byte flips (header and body): wrong distances, bad
                // controls, garbage chunk sizes.
                for _ in 0..24 {
                    let mut bad = stream.clone();
                    let at = (rng.next() as usize) % bad.len();
                    bad[at] ^= 1 << (rng.next() % 8);
                    same(&bad, &props, len as u64, &format!("{what} flip@{at}"));
                }
            }
        }
    }
}

/// A smaller declared dictionary than the encoder used: matches reach past
/// the decoder's window, so both shapes must raise the same distance error
/// at the same symbol.
#[test]
fn window_shapes_agree_on_out_of_window_distances() {
    let mut rng = Rng(0xD157_A7CE);
    let data = sample(&mut rng, 400_000);
    let (_, stream) = encode_7z_with_backend(&data, 1 << 20, EncodeBackend::Wrapper).unwrap();
    for props_byte in [0u8, 2, 6] {
        same(
            &stream,
            &[props_byte],
            data.len() as u64,
            &format!("1m stream under props {props_byte}"),
        );
    }
}

/// Garbage bodies behind every control-byte family, with the fuzz target's
/// input shape (any props byte, any declared size): neither window may
/// panic, and both must agree.
#[test]
fn window_shapes_decode_identically_garbage() {
    let mut rng = Rng(0x6A7B_A6E5);
    // `XZIPPY_DIFF_CASES` widens the sweep (the fan-out tests' knob).
    let cases: usize = std::env::var("XZIPPY_DIFF_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(400);
    for case in 0..cases {
        let n = 1 + (rng.next() % 3000) as usize;
        let mut stream: Vec<u8> = (0..n).map(|_| rng.next() as u8).collect();
        // Half the cases start on a valid dict-reset LZMA head so the
        // engine (not the control walk) consumes the garbage.
        if case % 2 == 0 {
            stream[0] = 0xE0 | (rng.next() as u8 & 0x1F);
            if stream.len() > 5 {
                stream[5] = 93;
            }
        }
        let size = rng.next() % 200_000;
        same(
            &stream,
            &[(rng.next() % 41) as u8],
            size,
            &format!("garbage #{case}"),
        );
    }
}

/// Hand-built uncompressed-chunk streams: `0x01` dict reset, `0x02`
/// continuation, and a dict reset mid-stream after LZMA chunks.
#[test]
fn window_shapes_decode_identically_uncompressed_chunks() {
    let mut rng = Rng(0x000C_0DE5);
    let a = sample(&mut rng, 150_000);
    let b = sample(&mut rng, 150_000);
    let (_, sa) =
        encode_7z_with_backend(&a, 4096, EncodeBackend::NativePricedAt { depth: 0 }).unwrap();
    let (_, sb) = encode_7z_with_backend(&b, 4096, EncodeBackend::NativeGreedy).unwrap();
    let raw: Vec<u8> = (0..1000).map(|_| rng.next() as u8).collect();
    for (first, second) in [(0x01u8, 0x02u8), (0x01, 0x01)] {
        let mut s = Vec::new();
        // LZMA body, then raw chunks, then another dict-reset LZMA body.
        s.extend_from_slice(&sa[..sa.len() - 1]);
        for ctl in [first, second] {
            s.push(ctl);
            s.extend_from_slice(&((raw.len() - 1) as u16).to_be_bytes());
            s.extend_from_slice(&raw);
        }
        s.extend_from_slice(&sb);
        let total = (a.len() + 2 * raw.len() + b.len()) as u64;
        assert!(same(
            &s,
            &[0],
            total,
            &format!("raw {first:#04x}/{second:#04x}")
        ));
    }
}

/// 7zz's own stream: an uncompressed chunk, then a trained (no state reset)
/// LZMA resume — the shape no writer here produces.
#[test]
fn window_shapes_decode_identically_7zz_fixture() {
    let stream = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/lzma2-7zz-uncompressed-resume.lzma2"
    ));
    assert!(same(stream, &[0x0b], 158_000, "7zz fixture"));
}
