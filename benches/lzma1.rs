//! Measurement-only bench for the emit census (`study/emit-census.md`):
//! the receipted LZMA1 A/B from the lazippy-side decode campaign, re-run on
//! THIS box and THIS rustc so both wall rows and both emitted literal loops
//! come from one binary. Stream shapes mirror the receipted rows exactly
//! (h2-asm-bit / h2-inline-boundary `benches/decode.rs`): ~671 KiB sample,
//! 8 MiB dict, props lc=3/lp=0/pb=2.

use std::io::Read;

use criterion::{criterion_group, criterion_main, Criterion, Throughput};

fn compress_sample() -> (Vec<u8>, Vec<u8>, u64) {
    let mut state: u64 = 0x1234_5678_9ABC_DEF0;
    let mut sample: Vec<u8> = b"the quick brown fox jumps over the lazy dog. ".repeat(12_000);
    for _ in 0..2048 {
        for _ in 0..64 {
            state = state.wrapping_mul(6_364_136_223_846_793_005) ^ (state >> 13) ^ 1;
            sample.push((state >> 33) as u8);
        }
    }
    let props = lazippy::decode::header::Properties {
        lc: 3,
        lp: 0,
        pb: 2,
        dict_size: 1 << 23,
        uncompressed_size: Some(sample.len() as u64),
    };
    let packed = lazippy::encode::encode(&sample, props).expect("encode sample");
    // split the 13-byte .lzma header off
    (
        packed[..5].to_vec(),
        packed[13..].to_vec(),
        sample.len() as u64,
    )
}

fn bench_decode(c: &mut Criterion) {
    let (props, packed, uncomp) = compress_sample();

    let mut group = c.benchmark_group("decode");
    group.throughput(Throughput::Bytes(uncomp));
    group.bench_function("lzma1_native_2mb", |b| {
        b.iter(|| {
            let out = lazippy::decode::decode_7z(&packed, &props, uncomp).expect("native decode");
            assert_eq!(out.len() as u64, uncomp);
        });
    });
    group.bench_function("lzma1_rust2_wrapper_2mb", |b| {
        b.iter(|| {
            let mut reader = lzma_rust2::LzmaReader::new_with_props(
                &packed[..],
                uncomp,
                props[0],
                u32::from_le_bytes([props[1], props[2], props[3], props[4]]),
                None,
            )
            .expect("rust2 reader");
            let mut out = Vec::with_capacity(uncomp as usize);
            reader.read_to_end(&mut out).expect("rust2 decode");
            out.len() as u64
        });
    });
    group.finish();
}

criterion_group!(benches, bench_decode);
criterion_main!(benches);
