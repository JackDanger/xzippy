//! Measurement-only: encode wall + ratio per backend over one file, with a
//! round-trip through xzippy's own decoder. Receipt: study/native-greedy-encode.md.
//!
//! Usage: enc_wall <file> <dict_bytes> <reps> <backend>... [--emit <dir>]
//! backends: wrapper | greedy | greedy:<nice>:<depth> | priced | routed
//! (`routed` = `encode_7z`, honouring XZIPPY_PAR_THREADS).
//! `--emit <dir>` writes `<dir>/<backend>.lzma2` + `.props` for 7zz checks.

use std::time::Instant;

use xzippy::encode::{encode_7z, encode_7z_with_backend, parse_backend};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 5 {
        eprintln!("usage: enc_wall <file> <dict_bytes> <reps> <backend>... [--emit <dir>]");
        std::process::exit(2);
    }
    let input = std::fs::read(&args[1]).expect("read input");
    let dict: u32 = args[2].parse().expect("dict");
    let reps: usize = args[3].parse().expect("reps");
    let mut emit = None;
    let mut names = Vec::new();
    let mut i = 4;
    while i < args.len() {
        if args[i] == "--emit" {
            emit = Some(args[i + 1].clone());
            i += 2;
        } else {
            names.push(args[i].clone());
            i += 1;
        }
    }
    for name in names {
        let mut walls = Vec::new();
        let mut last = None;
        for _ in 0..reps {
            let t = Instant::now();
            let r = if name == "routed" {
                encode_7z(&input, dict)
            } else {
                encode_7z_with_backend(&input, dict, parse_backend(&name).expect("backend"))
            }
            .expect("encode");
            walls.push(t.elapsed().as_secs_f64());
            last = Some(r);
        }
        walls.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let (props, stream) = last.unwrap();
        if let Some(dir) = &emit {
            let tag = name.replace(':', "_");
            std::fs::write(format!("{dir}/{tag}.lzma2"), &stream).unwrap();
            std::fs::write(format!("{dir}/{tag}.props"), &props).unwrap();
        }
        let t = Instant::now();
        let back = match xzippy::decode::decode_7z(&stream, &props, input.len() as u64) {
            Ok(back) => back,
            Err(e) => {
                println!(
                    "{name}\tin={}\tout={}\tDECODE_ERROR={e}",
                    input.len(),
                    stream.len()
                );
                continue;
            }
        };
        let dwall = t.elapsed().as_secs_f64();
        if back != input {
            let at = back.iter().zip(&input).position(|(a, b)| a != b);
            println!("{name}\tin={}\tMISMATCH first_diff={at:?}", input.len());
            continue;
        }
        let med = walls[walls.len() / 2];
        println!(
            "{name}\tin={}\tout={}\tratio={:.4}\tenc_med_s={med:.4}\tenc_MiBps={:.2}\tdec_s={dwall:.4}\troundtrip=ok",
            input.len(),
            stream.len(),
            stream.len() as f64 / input.len() as f64,
            input.len() as f64 / med / (1 << 20) as f64,
        );
    }
    #[cfg(feature = "enc-attr")]
    lazippy::enc::attr::print("enc_wall", input.len() as usize);
}
