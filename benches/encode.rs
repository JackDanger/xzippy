use std::io::Write;

use criterion::{black_box, criterion_group, criterion_main, Criterion, Throughput};

/// 2 MiB of mixed realistic data: compressible text-ish runs interleaved with
/// pseudo-random bytes (deterministic LCG, fixed seed) so encode speed is
/// measured on a stream shaped like real payloads, not degenerate zeros. The
/// same shape the decode bench measures.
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

fn bench_encode(c: &mut Criterion) {
    // 64 KiB of zeros (highly compressible) as the input.
    let zeros = vec![0u8; 64 * 1024];
    // 2 MiB of mixed realistic input for the native-vs-wrapper A/B.
    let mixed = sample(2 * 1024 * 1024);

    let mut group = c.benchmark_group("encode");

    group.throughput(Throughput::Bytes(zeros.len() as u64));
    group.bench_function("lzma2_64k_zeros", |b| {
        b.iter(|| xzippy::encode::encode_7z(black_box(&zeros), 262144).unwrap());
    });

    // Cross-check in setup: the production path's stream round-trips.
    let (props, native) = xzippy::encode::encode_7z(&mixed, 262144).unwrap();
    let out = xzippy::decode::decode_7z(&native, &props, mixed.len() as u64).unwrap();
    assert_eq!(out, mixed, "bench sample round-trip mismatch");

    group.throughput(Throughput::Bytes(mixed.len() as u64));
    // The routed production path: `encode_7z` under the feature is the
    // native priced route; with the feature off this row benches the
    // wrapper route (see `encode_rust2` below) — use
    // `cargo bench --features native-lzma2-encode --bench encode` for the
    // native rows.
    group.bench_function("encode_native_l2m", |b| {
        b.iter(|| xzippy::encode::encode_7z(black_box(&mixed), 262144).unwrap());
    });
    // The `native-lzma2-encode` feature's production route made explicit:
    // the persistent-state orchestrator driving lazippy's priced (optimal)
    // parse tier, benched against the wrapper (`encode_rust2`).
    #[cfg(feature = "native-lzma2-encode")]
    group.bench_function("encode_native_l2m_priced", |b| {
        b.iter(|| xzippy::encode::encode_7z_native(black_box(&mixed), 262144).unwrap());
    });
    // The retired lzma-rust2 wrapper backend, benched explicitly for A/B
    // against xzippy's production path above (with the same options the
    // pre-swap production path used: preset 6, 256 KiB dictionary).
    group.bench_function("encode_rust2", |b| {
        b.iter(|| {
            let mut opts = lzma_rust2::Lzma2Options::with_preset(6);
            opts.lzma_options.dict_size = 262144;
            let mut compressed = Vec::new();
            let mut writer = lzma_rust2::Lzma2Writer::new(&mut compressed, opts);
            writer.write_all(black_box(&mixed)).unwrap();
            writer.finish().unwrap();
            compressed
        });
    });
    group.finish();
}

criterion_group!(benches, bench_encode);
criterion_main!(benches);
