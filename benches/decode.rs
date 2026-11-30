use std::io::Read;

use criterion::{black_box, criterion_group, criterion_main, Criterion, Throughput};

/// 2 MiB of mixed realistic data: compressible text-ish runs interleaved with
/// pseudo-random bytes (deterministic LCG, fixed seed) so decode speed is
/// measured on a stream shaped like real payloads, not degenerate zeros.
fn sample(n: usize) -> Vec<u8> {
    let mut state: u64 = 0xDEAD_BEEF_CAFE_BABE;
    let text = b"the quick brown fox jumps over the lazy dog. ";
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        // 64-byte compressible run
        for i in 0..64 {
            if out.len() == n {
                return out;
            }
            out.push(text[(out.len() + i) % text.len()]);
        }
        // 16-byte random chunk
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

fn bench_decode(c: &mut Criterion) {
    let input = sample(2 * 1024 * 1024);
    let (props, compressed) = xzippy::encode::encode_7z(&input, 262144).unwrap();

    // Cross-check in setup: the old backend must agree on the same stream.
    let mut expected = Vec::with_capacity(input.len());
    lzma_rust2::Lzma2Reader::new(&compressed[..], 262144, None)
        .read_to_end(&mut expected)
        .unwrap();
    assert_eq!(expected, input, "bench sample round-trip mismatch");

    let mut group = c.benchmark_group("decode");
    group.throughput(Throughput::Bytes(input.len() as u64));
    group.bench_function("lzma2_2mib_mixed_xzippy", |b| {
        b.iter(|| {
            xzippy::decode::decode_7z(black_box(&compressed), &props, input.len() as u64).unwrap()
        });
    });
    // The retired lzma-rust2 wrapper backend, benched explicitly for A/B
    // against xzippy's production path above.
    group.bench_function("lzma2_2mib_mixed_lzma_rust2_direct", |b| {
        b.iter(|| {
            let mut reader = lzma_rust2::Lzma2Reader::new(black_box(&compressed[..]), 262144, None);
            let mut out = Vec::with_capacity(input.len());
            reader.read_to_end(&mut out).unwrap();
            out
        });
    });
    group.finish();
}

criterion_group!(benches, bench_decode);
criterion_main!(benches);
