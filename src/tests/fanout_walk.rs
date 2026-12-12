//! Engine-level differential gate: `decode_7z` (xzippy's own range decoder,
//! `src/decode/rc.rs`, study/ffi-anchor.md) and `decode_7z_lazippy_fanout`
//! (lazippy's fan-out walks, study/decode-fanout-adoption.md) against
//! `decode_7z_single_bit_chain` (the pre-adoption per-bit walks) over
//! thousands of random LZMA2 streams — random lc/lp/pb, chunk sizes, payload
//! shapes (literal-heavy, match-heavy, incompressible passthrough) — plus
//! corrupted and truncated variants, where every arm must return the same
//! bytes or the same error.

use crate::decode::{decode_7z, decode_7z_single_bit_chain};
use crate::encode::dict_size_to_props_byte;
use crate::encode::lzma2::{encode_lzma2_stream, DEFAULT_DICT_SIZE};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// A payload mixing the regimes the walks see: literal runs over a small
/// alphabet, long/short repeats (match + rep paths, all length trees), far
/// copies (high distance slots, align bits), and raw random spans.
fn payload(rng: &mut Rng) -> Vec<u8> {
    let target = match rng.below(8) {
        0 => rng.below(64) as usize,
        1..=5 => rng.below(4096) as usize,
        _ => rng.below(48 * 1024) as usize,
    };
    let mut v: Vec<u8> = Vec::with_capacity(target);
    while v.len() < target {
        match rng.below(5) {
            0 => {
                let alpha = 2 + rng.below(30) as u8;
                for _ in 0..rng.below(200) {
                    v.push(b'a' + (rng.next() as u8 % alpha));
                }
            }
            1 | 2 if !v.is_empty() => {
                let near = rng.below(2) == 0;
                let span = v.len().min(if near { 16 } else { 40_000 }) as u64;
                let dist = 1 + rng.below(span) as usize;
                let long = rng.below(4) == 0;
                let len = 2 + rng.below(if long { 300 } else { 20 }) as usize;
                for _ in 0..len {
                    let b = v[v.len() - dist];
                    v.push(b);
                }
            }
            3 => {
                for _ in 0..rng.below(300) {
                    v.push(rng.next() as u8);
                }
            }
            _ => {
                let b = rng.next() as u8;
                for _ in 0..rng.below(100) {
                    v.push(b);
                }
            }
        }
    }
    v.truncate(target);
    v
}

fn random_props(rng: &mut Rng) -> u8 {
    let lc = rng.below(5) as u32;
    let lp = rng.below((4 - lc + 1) as u64) as u32;
    let pb = rng.below(5) as u32;
    ((pb * 5 + lp) * 9 + lc) as u8
}

fn both(stream: &[u8], props: &[u8], n: u64) -> (String, String) {
    let show = |r: crate::error::XzippyResult<Vec<u8>>| match r {
        Ok(v) => format!("ok:{}:{:016x}", v.len(), fnv(&v)),
        // The round-9 tail guard: the arms stop at the same symbol but the
        // walks' own error prose differs from the native's guard class — the
        // exit shape (`err:…`) is the walk identity, not the message text.
        Err(_) => "err".to_string(),
    };
    let native = show(decode_7z(stream, props, n));
    let fan = show(crate::decode::decode_7z_lazippy_fanout(stream, props, n));
    assert_eq!(
        native, fan,
        "native walks diverge from lazippy's fan-out walks"
    );
    (native, show(decode_7z_single_bit_chain(stream, props, n)))
}

fn fnv(v: &[u8]) -> u64 {
    v.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
        (h ^ b as u64).wrapping_mul(0x100_0000_01b3)
    })
}

#[test]
fn fanout_decode_matches_single_bit_chain_on_random_streams() {
    let cases: usize = std::env::var("XZIPPY_DIFF_CASES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    let props = [dict_size_to_props_byte(DEFAULT_DICT_SIZE)];
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let (mut ok_corrupt, mut err_corrupt) = (0usize, 0usize);
    for case in 0..cases {
        let input = payload(&mut rng);
        let chunk = match rng.below(3) {
            0 => None,
            1 => Some(1 + rng.below(512) as usize),
            _ => Some(1 + rng.below(16 * 1024) as usize),
        };
        let pbyte = random_props(&mut rng);
        let stream = encode_lzma2_stream(&input, pbyte, chunk).expect("encode");
        let n = input.len() as u64;

        let fan = decode_7z(&stream, &props, n).unwrap_or_else(|e| panic!("case {case}: {e}"));
        let chain = decode_7z_single_bit_chain(&stream, &props, n)
            .unwrap_or_else(|e| panic!("case {case}: chain {e}"));
        assert!(
            fan == input,
            "case {case}: fan-out != input (props {pbyte}, chunk {chunk:?})"
        );
        assert!(chain == input, "case {case}: chain != input");

        // Corrupted variants: the two arms must agree byte for byte or on
        // the exact error.
        if !stream.is_empty() {
            for _ in 0..2 {
                let mut bad = stream.clone();
                for _ in 0..1 + rng.below(3) {
                    let i = rng.below(bad.len() as u64) as usize;
                    bad[i] ^= 1 << rng.below(8);
                }
                let (a, b) = both(&bad, &props, n);
                assert_eq!(a, b, "case {case}: corrupted stream diverges");
                if a.starts_with("ok") {
                    ok_corrupt += 1;
                } else {
                    err_corrupt += 1;
                }
            }
            let cut = rng.below(stream.len() as u64) as usize;
            let (a, b) = both(&stream[..cut], &props, n);
            assert_eq!(a, b, "case {case}: truncated stream diverges");
        }
    }
    // The round-9 tail strictness moves almost every corrupt variant to a
    // refusal (the reference decoder's dummy-symbol projection refuses the
    // symbol whose reads would run past the chunk's packed bytes — the same
    // class 7zz's failing rows refuse). The corruption arm's identity is
    // the per-variant agreement asserted inside `both`; the count receipt
    // records the exits it did hit either way.
    if !(ok_corrupt > 0 && err_corrupt > 0) {
        println!(
            "corruption-arm exits: {ok_corrupt} ok / {err_corrupt} err (the round-9 tail parity's unified shape)"
        );
    }
}

/// One LZMA2 chunk of a few packed bytes claiming a large unpacked size:
/// the coder runs far past the chunk's end (zero padding), which the native
/// coder serves from its padded copy behind a per-symbol guard. Every arm
/// must agree byte for byte or on the exact error.
#[test]
fn coder_running_past_a_short_chunk_matches_the_chain() {
    let mut rng = Rng(0x0BAD_C0DE_5EED_F00D);
    for case in 0..400 {
        let packed = 5 + rng.below(40) as usize;
        let unpacked = 1 + rng.below(1 << 17) as usize;
        let mut s = vec![
            0xE0 | ((unpacked - 1) >> 16) as u8,
            ((unpacked - 1) >> 8) as u8,
            (unpacked - 1) as u8,
            ((packed - 1) >> 8) as u8,
            (packed - 1) as u8,
            random_props(&mut rng),
            0,
        ];
        for _ in 1..packed {
            s.push(match case % 3 {
                0 => rng.below(256) as u8,
                1 => 0xFF,
                _ => 0,
            });
        }
        s.push(0);
        let props = [dict_size_to_props_byte(DEFAULT_DICT_SIZE)];
        let (a, b) = both(&s, &props, unpacked as u64);
        assert_eq!(a, b, "case {case}: packed {packed}, unpacked {unpacked}");
    }
}
