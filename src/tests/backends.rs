//! Every named encode backend ([`EncodeBackend`]) round-trips through
//! xzippy's own decoder and cross-decodes through the `lzma-rust2` reader,
//! at the census dict (1 MiB) and a small one (64 KiB, many window wraps).

use std::io::Read;

use crate::encode::{encode_7z_with_backend, parse_backend, EncodeBackend};

use super::fixtures;

const BACKENDS: [EncodeBackend; 4] = [
    EncodeBackend::Wrapper,
    EncodeBackend::NativeGreedy,
    EncodeBackend::NativeGreedyAt {
        nice_len: 32,
        depth: 8,
    },
    EncodeBackend::NativePriced,
];

fn samples() -> Vec<(&'static str, Vec<u8>)> {
    let mut half_random = fixtures::mixed(300_000);
    half_random.extend(fixtures::random_seeded(200_000));
    half_random.extend(fixtures::zeros(100_000));
    vec![
        ("empty", Vec::new()),
        ("one", b"x".to_vec()),
        ("mixed-1.2m", fixtures::mixed(1_200_000)),
        // > 2 MiB of runs: forces the unpacked-ceiling region cut.
        ("zeros-3m", fixtures::zeros(3 << 20)),
        // incompressible span forces passthrough flips mid-stream.
        ("mixed+random+zeros", half_random),
        ("sequential", fixtures::sequential(300_000)),
    ]
}

#[test]
fn every_backend_round_trips_and_cross_decodes() {
    for dict in [64 << 10, 1 << 20] {
        for (name, input) in samples() {
            for backend in BACKENDS {
                let (props, stream) = encode_7z_with_backend(&input, dict, backend).unwrap();
                let out = crate::decode::decode_7z(&stream, &props, input.len() as u64)
                    .unwrap_or_else(|e| panic!("{backend:?} {name} dict={dict}: {e}"));
                assert!(out == input, "{backend:?} {name} dict={dict}: mismatch");
                let d = crate::decode::props_byte_to_dict_size(props[0]).unwrap();
                let mut back = Vec::new();
                lzma_rust2::Lzma2Reader::new(&stream[..], d, None)
                    .read_to_end(&mut back)
                    .unwrap_or_else(|e| panic!("{backend:?} {name}: rust2 {e}"));
                assert!(back == input, "{backend:?} {name}: rust2 mismatch");
            }
        }
    }
}

#[test]
fn wrapper_backend_is_the_default_route_bytes() {
    // With the knob unset and the feature off, encode_7z IS the wrapper.
    #[cfg(not(feature = "native-lzma2-encode"))]
    if std::env::var_os(crate::encode::ENC_ENV_BACKEND).is_none()
        && std::env::var_os(crate::encode::PAR_ENV_THREADS).is_none()
    {
        let input = fixtures::mixed(400_000);
        assert_eq!(
            crate::encode::encode_7z(&input, 1 << 20).unwrap(),
            encode_7z_with_backend(&input, 1 << 20, EncodeBackend::Wrapper).unwrap()
        );
    }
}

#[test]
fn backend_knob_grammar() {
    assert_eq!(parse_backend("wrapper"), Some(EncodeBackend::Wrapper));
    assert_eq!(parse_backend(" greedy "), Some(EncodeBackend::NativeGreedy));
    assert_eq!(parse_backend("priced"), Some(EncodeBackend::NativePriced));
    assert_eq!(
        parse_backend("greedy:64:16"),
        Some(EncodeBackend::NativeGreedyAt {
            nice_len: 64,
            depth: 16
        })
    );
    for bad in [
        "",
        "fast",
        "greedy:",
        "greedy:1:4",
        "greedy:64",
        "greedy:64:16:1",
    ] {
        assert_eq!(parse_backend(bad), None, "{bad:?}");
    }
}
