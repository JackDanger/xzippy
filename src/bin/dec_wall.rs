//! Measurement-only: decode wall of raw LZMA2 streams through xzippy's public
//! decode (`decode::decode_7z`). Receipts: study/decode-fanout-adoption.md,
//! study/decode-output-window.md.
//!
//! Usage: dec_wall <reps> <raw_dir> <file.lzma2raw>...
//!
//! Each `<stem>.lzma2raw` is a raw LZMA2 chunk stream
//! (`xz --format=raw --lzma2=preset=6,dict=1MiB`, props byte 16 = 1 MiB);
//! `<raw_dir>/<stem>` is its original. Before timing, the decode is asserted
//! byte-identical to the original and to lzma-rust2's `Lzma2Reader`, and the
//! CRC32 of the output is printed. The `chain` arm is the same decode through
//! the pre-adoption per-bit walks (`decode_7z_single_bit_chain`, also asserted
//! identical); the `ring` arm is the same decode through lazippy's ring
//! `Dict` instead of the output-backed window (`decode_7z_ring_window`, also
//! asserted identical). Reps interleave the four decoders. One tab-separated
//! row per stream:
//!
//! `stream  out_bytes  crc32  xzippy_MiBps  chain_MiBps  rust2_MiBps  xzippy_ms  ring_MiBps`

use std::io::Read;
use std::time::Instant;

const DICT_CODE: u8 = 16; // 1 MiB

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *t = c;
    }
    let mut crc = !0u32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

fn rust2(stream: &[u8]) -> Vec<u8> {
    let mut r = lzma_rust2::Lzma2Reader::new(stream, 1 << 20, None);
    let mut out = Vec::new();
    r.read_to_end(&mut out).expect("rust2 lzma2 decode");
    out
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: dec_wall <reps> <raw_dir> <file.lzma2raw>...");
        std::process::exit(2);
    }
    let reps: usize = args[1].parse().expect("reps");
    let raw_dir = std::path::PathBuf::from(&args[2]);
    println!(
        "stream\tout_bytes\tcrc32\txzippy_MiBps\tchain_MiBps\trust2_MiBps\txzippy_ms\tring_MiBps"
    );
    for path in &args[3..] {
        let stream = std::fs::read(path).expect("read stream");
        let name = std::path::Path::new(path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let original =
            std::fs::read(raw_dir.join(name.trim_end_matches(".lzma2raw"))).expect("original");
        let n = original.len() as u64;
        let ours = xzippy::decode::decode_7z(&stream, &[DICT_CODE], n).expect("xzippy decode");
        assert!(ours == original, "{name}: xzippy != original");
        assert!(rust2(&stream) == original, "{name}: rust2 != original");
        let chain = |s: &[u8]| xzippy::decode::decode_7z_single_bit_chain(s, &[DICT_CODE], n);
        assert!(
            chain(&stream).unwrap() == original,
            "{name}: chain != original"
        );
        let ring = |s: &[u8]| xzippy::decode::decode_7z_ring_window(s, &[DICT_CODE], n);
        assert!(
            ring(&stream).unwrap() == original,
            "{name}: ring != original"
        );
        let mib = n as f64 / (1024.0 * 1024.0);
        let (mut a, mut b, mut c, mut d) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for _ in 0..reps {
            let t = Instant::now();
            std::hint::black_box(xzippy::decode::decode_7z(&stream, &[DICT_CODE], n).unwrap());
            a.push(t.elapsed().as_secs_f64());
            let t = Instant::now();
            std::hint::black_box(chain(&stream).unwrap());
            c.push(t.elapsed().as_secs_f64());
            let t = Instant::now();
            std::hint::black_box(rust2(&stream));
            b.push(t.elapsed().as_secs_f64());
            let t = Instant::now();
            std::hint::black_box(ring(&stream).unwrap());
            d.push(t.elapsed().as_secs_f64());
        }
        let (ta, tb, tc, td) = (median(a), median(b), median(c), median(d));
        println!(
            "{name}\t{n}\t{:08x}\t{:.1}\t{:.1}\t{:.1}\t{:.3}\t{:.1}",
            crc32(&ours),
            mib / ta,
            mib / tc,
            mib / tb,
            ta * 1e3,
            mib / td
        );
    }
}
