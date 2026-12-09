//! Byte identity of xzippy's decode against 7-Zip's own C (and, on aarch64,
//! its asm) LZMA2 decoder on every stream in `$LAZIPPIER_FFI_STREAMS`
//! (`scripts/ffi_streams.py`). `cargo test --features ffi-anchor`.

#[path = "../benches/ffi/mod.rs"]
mod ffi;

use ffi::Leg;

#[test]
fn every_stream_matches_the_competitors() {
    let streams = ffi::streams();
    if streams.is_empty() {
        eprintln!("LAZIPPIER_FFI_STREAMS unset or empty: nothing to check");
        return;
    }
    let mut buf = Vec::new();
    for s in &streams {
        let ours = ffi::ours(s);
        for leg in Leg::all().into_iter().filter(|l| *l != Leg::Ours) {
            ffi::decode(leg, s, &mut buf);
            assert!(
                buf == ours,
                "{}: ours != {} decode",
                s.name,
                match leg {
                    Leg::C => "7-Zip c",
                    Leg::Asm => "7-Zip asm",
                    Leg::Xz => "xz 5.6.x",
                    Leg::Fan => "lazippy fan-out",
                    Leg::Ours => unreachable!(),
                }
            );
        }
    }
    eprintln!("{} streams byte-identical", streams.len());
}
