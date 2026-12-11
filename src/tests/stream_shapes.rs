//! Streaming identity gate: [`crate::decode::decode_7z_streaming`] writes
//! exactly [`crate::decode::decode_7z`]'s bytes on every input class — the
//! same encode fixtures, corrupted / truncated / mis-sized variants, the
//! out-of-window distance errors, and the garbage sweep — and surfaces a
//! write failure as the underlying [`std::io::Error`]. Template:
//! `window_shapes.rs` (the window differential gate).

use std::io::Write;

use crate::decode::{decode_7z, decode_7z_streaming};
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

/// Mixed-entropy input: phrases at long distances, overlapping RLE runs,
/// back-references past a 4 KiB window, incompressible stretches forcing
/// uncompressed chunks mid-stream.
fn sample(rng: &mut Rng, len: usize) -> Vec<u8> {
    let words: [&[u8]; 6] = [
        b"xzippy ",
        b"streaming ",
        b"window tail ",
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

/// Compare the whole-Vec route against the streaming route on one input.
fn same(stream: &[u8], props: &[u8], size: u64, what: &str) -> bool {
    let whole = decode_7z(stream, props, size);
    let mut out: Vec<u8> = Vec::new();
    let streamed = decode_7z_streaming(stream, props, size, &mut out);
    match (&whole, &streamed) {
        (Ok(bytes), Ok(())) => assert_eq!(
            bytes, &out,
            "{what}: streaming wrote bytes the whole-Vec route did not produce (or vice versa)"
        ),
        (Err(a), Err(b)) => assert_eq!(
            a.to_string(),
            b.to_string(),
            "{what}: streaming errored differently"
        ),
        (Ok(_), Err(e)) => {
            // The one divergence contract: a failed sink surfaces its own
            // io error while the whole route decodes fine; Vec never fails,
            // so this arm is unreachable for the writer under test.
            panic!("{what}: streaming errored ({e}) where the whole-Vec route decoded");
        }
        (Err(_), Ok(())) => {
            panic!(
                "{what}: streaming succeeded where the whole-Vec route errored ({:?})",
                whole
            )
        }
    }
    streamed.is_ok()
}

/// A writer that fails after `n` good bytes (the umbrella's Fan aborts the
/// decode on the first failed target write).
struct FailAfter {
    n: usize,
    written: usize,
}

impl Write for FailAfter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.written + buf.len() > self.n {
            return Err(std::io::Error::other("sink blown"));
        }
        self.written += buf.len();
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Valid streams of every writer this crate carries, plus their corrupted /
/// truncated / mis-sized variants, decoded streaming and compared byte for
/// byte against the whole-Vec route.
#[test]
fn streaming_matches_whole_vec_lzma2() {
    let mut rng = Rng(0x0057_EA12_00B1);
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
                // Mid-stream dictionary resets (the chunk-parallel splice).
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
                for (lc, lp, pb) in [(0, 0, 0), (1, 2, 2), (4, 0, 0), (2, 2, 1)] {
                    let mut opts = lzma_rust2::Lzma2Options::with_preset(6);
                    opts.lzma_options.dict_size = dict;
                    opts.lzma_options.lc = lc;
                    opts.lzma_options.lp = lp;
                    opts.lzma_options.pb = pb;
                    let mut packed = Vec::new();
                    let mut w = lzma_rust2::Lzma2Writer::new(&mut packed, opts);
                    w.write_all(&data).unwrap();
                    w.finish().unwrap();
                    streams.push((format!("rust2 lc{lc}lp{lp}pb{pb}"), packed));
                }
            }
            for (name, stream) in &streams {
                let what = format!("{name} dict={dict} len={len}");
                assert!(
                    same(stream, &props, len as u64, &what),
                    "{what}: valid stream failed to decode"
                );
                // Mis-declared sizes and truncations: the streaming route
                // must fail (or not be reached) exactly like the whole one.
                same(stream, &props, len as u64 / 2, &format!("{what} short"));
                same(stream, &props, len as u64 + 7, &format!("{what} long"));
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
                for _ in 0..12 {
                    let mut bad = stream.clone();
                    let at = (rng.next() as usize) % bad.len();
                    bad[at] ^= 1 << (rng.next() % 8);
                    same(&bad, &props, len as u64, &format!("{what} flip@{at}"));
                }
            }
        }
    }
}

/// A declared dictionary smaller than the encoder's: the distance error
/// fires at the same symbol on both routes (same message).
#[test]
fn streaming_agrees_on_out_of_window_distances() {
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

/// Garbage bodies behind every control family: neither route panics and
/// they agree (errors or bytes).
#[test]
fn streaming_matches_whole_vec_garbage() {
    let mut rng = Rng(0x6A7B_A6E8);
    let cases: usize = std::env::var("XZIPPY_DIFF_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(300);
    for case in 0..cases {
        let n = 1 + (rng.next() % 3000) as usize;
        let mut stream: Vec<u8> = (0..n).map(|_| rng.next() as u8).collect();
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

/// A writer failing mid-stream surfaces its own io error from the decode
/// (the Fan contract's abort), does not panic, and the run stays bounded.
#[test]
fn streaming_surfaces_writer_failure() {
    let data = sample(&mut Rng(0x0F1A_1E2B), 300_000);
    let (props, stream) =
        encode_7z_with_backend(&data, 1 << 16, EncodeBackend::NativeGreedy).expect("encode");
    for keep in [0usize, 7, 1000, 299_999] {
        let mut w = FailAfter {
            n: keep,
            written: 0,
        };
        let res = decode_7z_streaming(&stream, &props, data.len() as u64, &mut w);
        match res {
            Err(crate::error::XzippyError::Io(_)) => {}
            other => panic!("keep={keep}: expected the writer's io error, got {other:?}"),
        }
    }
    // After the failure the writer's bytes stay whatever it got; nothing
    // is promised about them (the caller surfaces the error first).
}
