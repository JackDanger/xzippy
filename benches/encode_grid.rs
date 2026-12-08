//! Per-input encode wall: 7-Zip's C encoder, xz 5.6.x's liblzma encoder,
//! and xzippy's two production backends.
//!
//! `LAZIPPIER_FFI_INPUTS=<dir> cargo bench --features ffi-anchor --bench encode_grid -- [--reps N] [filter..]`
//!
//! Matched envelope: same input, same effective dictionary (the props
//! byte's own size), each competitor at its own level-5 ladder value
//! (7-Zip `LzmaEncProps` level, liblzma preset). Legs interleave per rep;
//! each cell is the median wall. A decode round-trip through xzippy's own
//! decoder gates every leg's bytes once before timing. Prints ms + output
//! bytes per leg, then our rows as ratios of each competitor.

#[path = "ffi/mod.rs"]
mod ffi;

use ffi::{EncLeg, Input};
use std::time::Instant;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn main() {
    let mut reps = 5usize;
    let mut filters = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--reps" => reps = args.next().unwrap().parse().unwrap(),
            "--bench" => {}
            _ => filters.push(a),
        }
    }
    let inputs: Vec<Input> = ffi::inputs()
        .into_iter()
        .filter(|s| filters.is_empty() || filters.iter().any(|f| s.name.contains(f.as_str())))
        .collect();
    assert!(!inputs.is_empty(), "set LAZIPPIER_FFI_INPUTS");
    let legs = EncLeg::all();
    let idx = |name: &str| legs.iter().position(|l| l.name() == name).unwrap();
    let (sz_i, xz_i) = (idx("7z"), idx("xz"));
    let (wrap_i, nat_i) = (idx("ours-wrap"), idx("ours-native"));
    // The byte-identity gate before any timing: every leg's output
    // re-decodes to the input through xzippy's production decoder.
    for leg in &legs {
        for i in &inputs {
            ffi::assert_round_trip(*leg, i, ffi::CENSUS_DICT);
        }
    }
    print!("| input | in MiB |");
    for l in &legs {
        print!(" {} ms | {} B |", l.name(), l.name());
    }
    print!(" wrap/7z | wrap/xz | nat/7z | nat/xz |");
    println!();
    print!("|---|---:|");
    for _ in 0..2 {
        for _ in &legs {
            print!("---:|---:|");
        }
    }
    print!("---:|---:|---:|---:|");
    println!();
    for input in &inputs {
        print!(
            "| {} | {:.1} |",
            input.name,
            input.data.len() as f64 / (1 << 20) as f64
        );
        let mut t: Vec<Vec<f64>> = vec![Vec::new(); legs.len()];
        for _ in 0..reps {
            for (i, &l) in legs.iter().enumerate() {
                let t0 = Instant::now();
                let produced = ffi::encode(l, input, ffi::CENSUS_DICT);
                t[i].push(t0.elapsed().as_secs_f64() * 1e3);
                std::hint::black_box(&produced);
            }
        }
        let m: Vec<f64> = t.into_iter().map(median).collect();
        let out: Vec<usize> = legs
            .iter()
            .map(|&l| ffi::encode(l, input, ffi::CENSUS_DICT).len())
            .collect();
        for (ms, b) in m.iter().zip(out.iter()) {
            print!(" {:.1} | {} |", ms, b);
        }
        print!(
            " {:.3} | {:.3} | {:.3} | {:.3} |",
            m[wrap_i] / m[sz_i],
            m[wrap_i] / m[xz_i],
            m[nat_i] / m[sz_i],
            m[nat_i] / m[xz_i]
        );
        println!();
    }
}
