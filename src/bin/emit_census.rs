//! Measurement-only babel binary for the emit census (`study/emit-census.md`).
//!
//! Compiles BOTH literal walks through this one binary on the same 2 MiB
//! sample that `benches/decode.rs` uses, so `--emit asm` produces the
//! wrapper's (`lzma-rust2` 0.16.5) monomorphized `LiteralSubDecoder::decode`
//! and our native `Engine::decode_literal` from the same rustc run:
//!
//! (a) wrapper path — `lzma_rust2::Lzma2Reader` over the same compressed
//!     stream (the bench's `lzma_rust2_direct` route),
//! (b) native path — `xzippy::decode::decode_7z` (the bench's `xzippy`
//!     route, lazippy's `RangeDecoder` machinery underneath).
//!
//! This is not a production path; it exists only so the emitted-assembly
//! census is a same-binary, same-profile comparison.

use std::io::Read;

/// Byte-for-byte the same sample `benches/decode.rs` measures: 2 MiB of
/// 64-byte compressible text runs interleaved with 16-byte LCG noise.
fn sample(n: usize) -> Vec<u8> {
    let mut state: u64 = 0xDEAD_BEEF_CAFE_BABE;
    let text = b"the quick brown fox jumps over the lazy dog. ";
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        for i in 0..64 {
            if out.len() == n {
                return out;
            }
            out.push(text[(out.len() + i) % text.len()]);
        }
        for _ in 0..16 {
            if out.len() == n {
                return out;
            }
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            out.push((state >> 33) as u8);
        }
    }
    out
}

fn main() {
    let input = sample(2 * 1024 * 1024);
    let (props, compressed) = xzippy::encode::encode_7z(&input, 262144).unwrap();

    // (a) wrapper path: lzma-rust2's Lzma2Reader (LiteralSubDecoder::decode
    // monomorphizes inside this crate).
    let mut wrapper = Vec::with_capacity(input.len());
    lzma_rust2::Lzma2Reader::new(&compressed[..], 262144, None)
        .read_to_end(&mut wrapper)
        .unwrap();
    assert_eq!(wrapper.len(), input.len(), "wrapper decode length mismatch");

    // (b) native path: xzippy's native decoder engine.
    let native = xzippy::decode::decode_7z(
        std::hint::black_box(compressed.as_slice()),
        std::hint::black_box(props.as_slice()),
        input.len() as u64,
    )
    .unwrap();
    assert_eq!(native, input, "native decode mismatch");
    assert_eq!(native, wrapper, "cross-engine byte mismatch");

    println!(
        "emit-census babel: {} bytes in, {} compressed, props {:#04x}; \
         wrapper + native decode both byte-exact",
        input.len(),
        compressed.len(),
        props[0],
    );
}
