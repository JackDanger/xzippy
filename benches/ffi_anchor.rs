//! Per-stream decode wall: 7-Zip C, xz 5.6.x liblzma, 7-Zip asm (aarch64),
//! and xzippy.
//!
//! `LAZIPPIER_FFI_STREAMS=<dir> cargo bench --features ffi-anchor --bench ffi_anchor -- [--reps N] [filter..]`
//!
//! Legs interleave per rep; each cell is the median wall. Prints a markdown
//! table: ms per leg, then ours/<competitor> per competitor leg.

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
    // Ratio columns follow the leg order, ours last: ours/c ours/xz
    // ours/asm [ours/fan].
    let ratios = leg_index(&legs);
    print!("| stream | MiB |");
    for l in &legs {
        print!(" {} ms |", l.name());
    }
    let ours_i = legs.len() - 1;
    for li in &ratios {
        print!(" ours/{} |", leg_name(&legs, *li));
    }
    println!();
    print!("|---|---:|");
    for _ in &legs {
        print!("---:|");
    }
    for _ in &leg_index(&legs) {
        print!("---:|");
    }
    println!();
    // ln sums accumulate one geomean per competitor column.
    let mut logsum: Vec<f64> = vec![0.0; ratios.len()];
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
        let ours = m[ours_i];
        print!("| {} | {:.1} |", s.name, s.size as f64 / (1 << 20) as f64);
        for v in &m {
            print!(" {v:.2} |");
        }
        for (col, li) in ratios.iter().enumerate() {
            print!(" {:.3} |", ours / m[*li]);
            logsum[col] += (ours / m[*li]).ln();
        }
        println!();
    }
    print!("| **geomean** | | ");
    for _ in &legs {
        print!(" |");
    }
    for g in &logsum {
        print!(" **{:.3}** |", (g / streams.len() as f64).exp());
    }
    println!();
}

fn leg_name(legs: &[Leg], i: usize) -> &'static str {
    legs[i].name()
}

fn leg_index(legs: &[Leg]) -> Vec<usize> {
    legs.iter()
        .enumerate()
        .filter(|(_, l)| **l != Leg::Ours && **l != Leg::Fan)
        .map(|(i, _)| i)
        .collect()
}
