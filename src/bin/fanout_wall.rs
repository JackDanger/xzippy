//! Measurement-only: single-folder decode wall of raw LZMA2 streams through
//! xzippy's public one-worker decode (`decode::decode_7z`) for the
//! decode-fanout empty row (7zz -mmt A/B; study/decode-fanout.md).
//!
//! Usage: `fanout_wall <reps> <file.l2>...`
//!
//! Each `<stem>.l2` is the raw LZMA2 stream `scripts/ffi_streams.py` writes:
//! `[props byte][u64 LE unpacked size][raw LZMA2 chunks]`. Before timing the
//! decode is asserted to produce exactly the declared size; the per-chunk
//! chunk-walk census (scripts/fanout_chunk_census.py) pins the stream shapes
//! this bench reads. One tab-separated row per rep:
//!
//! `ours  <name>  <rep>  <ms>  <MiBps>` — the median rep row adds the median.

use std::time::Instant;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: fanout_wall <reps> <file.l2>...");
        std::process::exit(2);
    }
    let reps: usize = args[1].parse().expect("reps");
    for path in &args[2..] {
        let b = std::fs::read(path).expect("read l2");
        let name = std::path::Path::new(path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .trim_end_matches(".l2")
            .to_string();
        let prop = b[0];
        let size = u64::from_le_bytes(b[1..9].try_into().unwrap()) as usize;
        let mib = size as f64 / (1024.0 * 1024.0);
        let mut walls = Vec::with_capacity(reps);
        for rep in 0..reps {
            let t = Instant::now();
            let out = xzippy::decode::decode_7z(&b[9..], &[prop], size as u64).expect("decode_7z");
            walls.push(t.elapsed().as_secs_f64() * 1e3);
            assert_eq!(out.len(), size, "{name}: decode size mismatch");
            if rep + 1 < reps {
                std::hint::black_box(&out);
            }
        }
        for (rep, ms) in walls.iter().enumerate() {
            println!("ours\t{name}\t{rep}\t{ms:.3}\t{:.1}", mib / (ms / 1e3));
        }
        let m = median(walls);
        println!("ours\t{name}\tmedian\t{m:.3}\t{:.1}", mib / (m / 1e3));
    }
}
