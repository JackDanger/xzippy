//! Per-stream decode wall: 7-Zip C, 7-Zip asm (aarch64), and xzippy.
//!
//! `LAZIPPIER_FFI_STREAMS=<dir> cargo bench --features ffi-anchor --bench ffi_anchor -- [--reps N] [filter..]`
//!
//! Legs interleave per rep; each cell is the median wall. Prints a markdown
//! table: ms per leg, then ours/c and ours/asm.

#[path = "ffi/mod.rs"]
mod ffi;

use ffi::Leg;
use std::time::Instant;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn main() {
    let mut reps = 11usize;
    let mut filters = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--reps" => reps = args.next().unwrap().parse().unwrap(),
            "--bench" => {}
            _ => filters.push(a),
        }
    }
    let streams: Vec<_> = ffi::streams()
        .into_iter()
        .filter(|s| filters.is_empty() || filters.iter().any(|f| s.name.contains(f.as_str())))
        .collect();
    assert!(!streams.is_empty(), "set LAZIPPIER_FFI_STREAMS");
    let legs = Leg::all();
    let has_asm = legs.contains(&Leg::Asm);
    print!("| stream | MiB |");
    for l in &legs {
        print!(" {} ms |", l.name());
    }
    println!(" ours/c |{}", if has_asm { " ours/asm |" } else { "" });
    print!("|---|---:|");
    for _ in &legs {
        print!("---:|");
    }
    println!("---:|{}", if has_asm { "---:|" } else { "" });
    let (mut lc, mut la, mut k) = (0f64, 0f64, 0f64);
    let mut buf = Vec::new();
    for s in &streams {
        let mut t: Vec<Vec<f64>> = vec![Vec::new(); legs.len()];
        for _ in 0..reps {
            for (i, &l) in legs.iter().enumerate() {
                let t0 = Instant::now();
                ffi::decode(l, s, &mut buf);
                t[i].push(t0.elapsed().as_secs_f64() * 1e3);
                std::hint::black_box(&buf);
            }
        }
        let m: Vec<f64> = t.into_iter().map(median).collect();
        let ours = m[legs.len() - 1];
        print!("| {} | {:.1} |", s.name, s.size as f64 / (1 << 20) as f64);
        for v in &m {
            print!(" {v:.2} |");
        }
        print!(" {:.3} |", ours / m[0]);
        lc += (ours / m[0]).ln();
        if has_asm {
            print!(" {:.3} |", ours / m[1]);
            la += (ours / m[1]).ln();
        }
        println!();
        k += 1.0;
    }
    print!("| **geomean** | | ");
    for _ in &legs {
        print!(" |");
    }
    print!(" **{:.3}** |", (lc / k).exp());
    if has_asm {
        print!(" **{:.3}** |", (la / k).exp());
    }
    println!();
}
