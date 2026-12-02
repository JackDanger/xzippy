//! The warm-dict census map (throwaway instrument for `perf/warm-dict-fragments`).
//!
//! Per staged census member, three wires through the public env-knobbed
//! router (`xzippy::encode::encode_7z`):
//! - `single` — knob off: the whole-input single-stream route (the census
//!   wrapper shape, the ratio ideal);
//! - `cold` — `XZIPPY_PAR_THREADS=4 XZIPPY_PAR_CHUNK=3145728`: the #11
//!   chunk-parallel splice at the census config (every fragment a fresh
//!   dict-reset-headed self-contained sub-stream);
//! - `warm` — the same plus `XZIPPY_PAR_WARM=1`: interior fragments seeded
//!   with the file's own preceding bytes on dict-preserving continuity
//!   heads.
//!
//! Every produced stream decodes through `xzippy::decode::decode_7z` and
//! must return the input byte-exactly; a warm stream a conformant walker
//! cannot decode fails the run loudly.
//!
//! Use: `cargo run --release --example warm_census_map [path...]` — no
//! args = the v15 receipt's 8 smallest silesia+squishy members, plus the
//! silesia dickens row (the text shape the task scopes the delta on; it
//! rides outside the bundle totals).
use std::env;
use std::time::Instant;

use xzippy::decode::decode_7z;
use xzippy::encode::encode_7z;

const CENSUS_DICT: u32 = 1 << 20;
const CENSUS_CHUNK: &str = "3145728";
const THREADS: &str = "4";

/// The v15 receipt's bundle members (in bundle order) plus the silesia
/// dickens row last — outside the bundle totals.
const BUNDLE: &[(&str, &str)] = &[
    ("/tmp/7zippy-corpora/squishy/engine.wasm", "engine.wasm"),
    ("/tmp/7zippy-corpora/squishy/symbols.dwarf", "symbols.dwarf"),
    ("/tmp/7zippy-corpora/squishy/armexe.elf", "armexe.elf"),
    ("/tmp/7zippy-corpora/squishy/minjs.min.js", "minjs.min.js"),
    ("/tmp/7zippy-corpora/squishy/winexe.exe", "winexe.exe"),
    ("/tmp/7zippy-corpora/silesia/xml", "xml"),
    ("/tmp/7zippy-corpora/silesia/ooffice", "ooffice"),
    ("/tmp/7zippy-corpora/squishy/photo.jpg", "photo.jpg"),
    ("/tmp/7zippy-corpora/silesia/dickens", "dickens"),
];

fn main() {
    let paths: Vec<String> = env::args().skip(1).collect();
    let sources: Vec<(String, String)> = if paths.is_empty() {
        BUNDLE
            .iter()
            .map(|(p, n)| (p.to_string(), n.to_string()))
            .collect()
    } else {
        paths
            .iter()
            .map(|p| {
                let name = p.rsplit('/').next().unwrap_or(p).to_string();
                (p.clone(), name)
            })
            .collect()
    };
    let members: Vec<(String, Vec<u8>)> = sources
        .into_iter()
        .filter_map(|(path, name)| match std::fs::read(&path) {
            Ok(bytes) => Some((name, bytes)),
            Err(e) => {
                eprintln!("skip {name}: {path}: {e}");
                None
            }
        })
        .collect();

    clear_knobs();
    println!(
        "{:<12} {:>11} {:>11} {:>11} {:>11} {:>8} {:>8} {:>9} {:>9}",
        "member", "in", "single", "cold", "warm", "c/single", "w/single", "cold wall", "warm wall"
    );

    let mut eight = [0usize; 4]; // in, single, cold, warm over the bundle's 8
    let mut this_cold = 0.0;
    let mut this_warm = 0.0;
    for (row, (name, input)) in members.iter().enumerate() {
        let (single, _) = wire(name, "single", input);
        env::set_var("XZIPPY_PAR_THREADS", THREADS);
        env::set_var("XZIPPY_PAR_CHUNK", CENSUS_CHUNK);
        env::remove_var("XZIPPY_PAR_WARM");
        let (cold, cold_wall) = wire(name, "cold", input);
        env::set_var("XZIPPY_PAR_WARM", "1");
        let (warm, warm_wall) = wire(name, "warm", input);
        clear_knobs();

        println!(
            "{:<12} {:>11} {:>11} {:>11} {:>11} {:>7.4}x {:>7.4}x {:>8.2}s {:>8.2}s",
            label(name),
            input.len(),
            single,
            cold,
            warm,
            cold as f64 / single as f64,
            warm as f64 / single as f64,
            cold_wall,
            warm_wall,
        );
        this_cold += cold_wall;
        this_warm += warm_wall;
        if row < 8 {
            eight[0] += input.len();
            eight[1] += single;
            eight[2] += cold;
            eight[3] += warm;
        }
    }
    println!(
        "bundle 8: in {} single {} cold {} (c/single {:.5}) warm {} (w/single {:.5}); walls c {:.1}s w {:.1}s",
        seven(eight[0]),
        seven(eight[1]),
        seven(eight[2]),
        eight[2] as f64 / eight[1] as f64,
        seven(eight[3]),
        eight[3] as f64 / eight[1] as f64,
        this_cold,
        this_warm,
    );
}

/// Clear the knobs (the single-stream wire reads none of the three).
fn clear_knobs() {
    for knob in ["XZIPPY_PAR_THREADS", "XZIPPY_PAR_CHUNK", "XZIPPY_PAR_WARM"] {
        env::remove_var(knob);
    }
}

/// One encode row through the env-knobbed router, decode-checked.
fn wire(name: &str, shape: &str, input: &[u8]) -> (usize, f64) {
    let start = Instant::now();
    let (props, stream) =
        encode_7z(input, CENSUS_DICT).unwrap_or_else(|e| panic!("{name} {shape}: {e}"));
    let wall = start.elapsed().as_secs_f64();
    let out = decode_7z(&stream, &props, input.len() as u64)
        .unwrap_or_else(|e| panic!("{name} {shape}: decode failed: {e}"));
    assert_eq!(out, input, "{name} {shape}: decode mismatch");
    (stream.len(), wall)
}

/// Short display label (first component of the file name).
fn label(name: &str) -> String {
    name.split('.').next().unwrap_or(name).to_string()
}

/// Thousands separators.
fn seven(value: usize) -> String {
    let text = value.to_string();
    let mut out = String::new();
    for (position, ch) in text.chars().enumerate() {
        if position > 0 && (text.len() - position).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
