//! Byte identity of xzippy's decode against 7-Zip's own C (and, on aarch64,
//! its asm) LZMA2 decoder on every stream in `$LAZIPPIER_FFI_STREAMS`
//! (`scripts/ffi_streams.py`). `cargo test --features ffi-anchor`.

#[path = "../benches/ffi/mod.rs"]
mod ffi;

use ffi::Leg;

#[test]
fn every_stream_matches_7zip() {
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
            assert!(buf == ours, "{}: ours != 7-Zip {leg:?}", s.name);
        }
    }
    eprintln!("{} streams byte-identical", streams.len());
}
