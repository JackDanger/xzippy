# Emit census — the wrapper's literal loop vs ours, same box, same rustc

Question this study closes: the decode campaign's ledger (8 receipts)
bounded the residual wrapper-vs-native gap to "body-level codegen", but the
prior emit census measured ONLY OUR side (the 19-instruction steady bit,
17 in-loop + 2 normalize) against a paper-asm model. The wrapper's actual
emitted literal loop was never put on the table. This census puts it there:
same box, same rustc 1.100.1, same `--emit asm` flag pass, extracted from
the wrapper's own monomorphized emit and ours, and weighted against the
receipted `decode_attr` counters.

Mandate: measurement only. No production-code change anywhere. The only
added files are measurement artifacts (a babel binary, a third bench —
see Artifacts), written so every number below is reproducible in one build.

## Instruments

- Clone: `/tmp/h2-emit-census` @ `98a74be` (xzippy main: inline-boundary-era
  HEAD after the `perf/frag-queue` merge), branch `study/emit-census`.
- Cross-dep: `/tmp/lazippy` @ `b2d033f` (clean worktree, `Merge PR #11
  perf/priced-wall-refresh-skip`) — used as-is at compile time via the
  `../lazippy` path dependency; the clone was never written to.
- Wrapper: `lzma-rust2 0.16.5` from the registry source dir
  (`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/lzma-rust2-0.16.5`).
- Box: aarch64, Neoverse-V1, 4 cores, `perf_event_paranoid=4`.
- Toolchain: stable rustc 1.100.1 (`20ddd0171`, 2026-11-25), the clone's
  `rust-toolchain.toml` channel — the same rustc every prior receipt ran.
- Emission: `RUSTFLAGS="--emit asm" cargo build --release` over the
  whole dependency graph (xzippy + lazippy + lzma-rust2), then the bench
  build to also pull the raw-LZMA wrapper route's instantiation. `--emit
  asm` does not touch codegen flags; the .s files are what the normal
  release build compiles. Both passes ran `Finished release` clean.
- Babel binary `src/bin/emit_census.rs`: runs BOTH decode paths/sites on
  the same 2 MiB bench sample — (a) our native `decode_7z` (LZMA2 shape,
  xzippy engine over lazippy's `RangeDecoder`), (b) the wrapper's
  `Lzma2Reader` (the `LiteralSubDecoder` machinery monomorphizing inside
  lzma-rust2) — with byte-exact cross-asserts:
  2,097,152 B in → 456,157 B packed, props `0x0c` (lc=3, lp=0, pb=2).
- Third bench `benches/lzma1.rs`: the receipted LZMA1 A/B (lazippy native
  `decode_7z` vs `lzma_rust2::LzmaReader`) re-run in THIS binary — the
  box/rustc re-anchor for the campaign's wall numbers.

## Wall re-anchor (same box, same rustc, today)

`cargo bench --bench lzma1` (criterion, one run, box checked quiet):

| row | time | throughput | receipt band (h2-asm-bit / h2-inline-boundary) |
|---|---|---|---|
| `lzma1_native_2mb` (lazippy `decode_7z`) | 6.0790 ms | 105.28 MiB/s | receipts 6.0807–6.0881 ms / 105.1–105.3 (0.03% below lower edge) |
| `lzma1_rust2_wrapper_2mb` (`LzmaReader`) | 5.4887 ms | 116.60 MiB/s | receipts 5.4876–5.4944 ms / 116.5–116.6 ✓ |

native/wrapper = 1.1076 — the **10.7% wrapper win reproduces exactly**
(lane shares from the receipts: 1,205,509 rc bits per decode; per-bit
wall ours 5.046 ns vs wrapper 4.553 ns, Δ 0.493 ns/bit).

Control observation, recorded for honesty: the campaign's wrapper win is a
property of the LZMA1 route pair. xzippy's own bench (`--bench decode`,
LZMA2 shape, 256 KiB dict) reads the other way:

| row | time | throughput |
|---|---|---|
| `lzma2_2mib_mixed_xzippy` (native) | 19.019 ms | 105.16 MiB/s |
| `lzma2_2mib_mixed_lzma_rust2_direct` (`Lzma2Reader`) | 19.526 ms | 102.43 MiB/s |

The wrapper row carries LZMA2-chunk streaming machinery the raw route
doesn't; the native row is the LZMA2 walker engine. Same literal loop
(shown below), opposite sign — the route each side rides matters as much
as the engine body. The census target stays the receipted LZMA1 pair.

## Per-bit census of the literal loops

All numbers read from the emitted assembly of THIS build (crates compiled
under the identical flags; aarch64, same rustc). The steady literal
bit-loop (normal lane, the 86.2% lane) is:

| engine (route) | symbol | in-loop ins | normalize check | spills in steady body |
|---|---|---|---|---|
| ours LZMA1 — lazippy `Engine::decode_exact` | `.LBB33_26` (+`.LBB33_27`) | **17** | 2 (`lsr`/`cbnz`) | none |
| ours LZMA2 — xzippy `Engine` fused in `decode_chunk_stream` | `.LBB48_85` (+`.LBB48_86`) | **17** | 2 | none |
| wrapper LZMA1 — `LzmaReader<&[u8]>` (whole `LzmaDecoder::decode` fused inside) | `.LBB156_38` (+`.LBB156_39`) | **17** | 2 | none |
| wrapper LZMA2 — `LzmaDecoder::decode<RangeDecoderBuffer>` | `.LBB0_26` (+`.LBB0_27`) | **17** | 2 | none |

All four emit the SAME 17-instruction body, item-for-item:

```
mov/refresh node (strh address uses the pre-advance node)
lsr   range >> 11
ldrh  prob at [row, node] (scaled-index form)
mul   bound
cmp   code, bound              ; branchless decision
sub   range - bound
csel  offset  (0 | RC_BIT_MODEL_OFFSET)
csel  range   (bound | range-bound)
csel  bound&mask
add   prob + offset
cinc/orr node advance (fused lsl)
cmp   node, #128               ; tree bound (pre-advance < 0x80)
sub   prob update (lsl #5 folded)
sub   code -= bound&mask
strh  store prob
b.hs  loop exit
```

plus the two-instruction normalize header (`lsr range,#24; cbnz`). The
pull arm (once per ≈7 bits) is the same 5–9-instruction shape in all four
(fast-path skip check, buffer/bounds form, byte load, `code`/`range` shift-or,
1–2 state stores); the wrapper's slice-route arm adds one store for the
consumed-slice cursor. The wrapper does **not** get a better schedule: its
literal loop is the same-size body, same register renames, same chain
topology (ldrh → mul → flags → csel/cset → next-node address → ldrh ≈
9–12 cycles/bit serial chain), the same in-register rc state inside the
loop, no spills in any steady body, identical hoisting of the `0xFF01FFFF`
model-offset constant — and no per-bit bounds check anywhere on either
side. Verified on this rustc against the receipted middleware number ("17
in-loop + 2 normalize"): **confirmed, ours and wrapper alike.**

Other lanes, weighted against the receipted `decode_attr` shares
(`/tmp/o-decode-attr` + h2-asm-bit Step 1: 1,205,509 bits/decode — literal
normal 86.2%, is_match 11.0%, high-len 1.64%, rep 0.63%, matched-literal
0.39%, dist trees 0.05%, direct 0.04%):

| lane | ours | wrapper | weighted effect |
|---|---|---|---|
| is_match decision bit | 16–19 in-loop: same bit body incl. redundant 2nd `cmp`, per-bit rc `stp`, 2–3 per-op stack reloads (out len, is_match base) | 16 in-loop: same bit body incl. 2nd `cmp`, `stp` via `[x19,#32]` | ≈ 0 (±0.2% of stream) |
| matched-literal loop (0.39%) | 20 in-loop incl. per-bit `stp` | identical 20 incl. `stp` | ≈ 0 |
| len/dist bit-tree loops | same shape | same shape | ≈ 0 |
| `decode_direct_bits` | hand asm, slice-clamped padding | hand asm (`is_buffer` route) | 0.04% of bits — negligible |
| length coder boundary | `LengthCoder::decode` real call (xzippy engine) | real call, two coder instances | symmetric; ≈ 2,565 calls/stream (62 match + 2,503 rep) ≈ 0.01 ms class, negligible |
| literal sub-coder index per literal | last-byte cache (1 `mov` for `get_byte(0)`), flat probs slice: bounds `cmp` + base add + `lsl #1` address ≈ 5–7 ins + slice-check; lc=0 fix = one predictable branch | ring `get_byte(0)` (3–4 ins + bounds) + `(prev >> 8-lc) + ((pos & lp_mask) << lc)` formula + Vec-ptr load + bounds `cmp` ≈ 9–11 ins | **ours ~4–5 ins/literal cheaper** |
| per-literal-symbol tail (post-loop) | out `Vec` push (strb + saturated len/cap `csinc` pairs + grow guard) + dict ring store + `last_byte` + pos + state ≈ 26–29 ins | ring store + full-check + pos + state ≈ 17 ins; output reaches the caller's Vec by bulk flush at the read boundary | **ours ~10–12 ins/literal more**, ~130,460 literal symbols/stream |

### Weighted arithmetic

Per literal bit (lane weight 86.59%), amortizing tail/index/pull over the
measured 7.96 bits/literal (normal-lane bits per literal):

- ours ≈ 19 steady + ~7-ins pull /7 + (27 tail)/7.96 + (7 index)/7.96 ≈ **24.3 ins/bit**
- wrapper LZMA1 ≈ 19 steady + ~8-ins pull /7 + (17 tail)/7.96 + (11 index)/7.96 ≈ **23.6 ins/bit**

i.e. the issued instruction census reads ours ≈ wrapper +3% on the
literal lane (the wrapper pays more index/pull work, we pay more tail
work; the crossties nearly cancel), and the is_match lane ties inside
±0.2% of the stream. The two engines issue nearly the same work. Yet the
same bench window reads a 10.7% wall difference (Δ 0.59 ms over
671,072 decoded bytes / 1,205,509 rc bits ≈ 0.49 ns per stream bit ≈
9–12 cycles per literal symbol at this core's 2.1–2.7-GHz class). That
is the order of our per-symbol tail surplus — *if* every surplus
instruction lands on the serial chain. In the latency-bound reading most
of the loop's ~10-cycle chain churns while only ~4.75 instructions issue
per bit, so most surplus instructions hide in slack and the realized wall
delta would be far smaller. The two readings bound the same fact from
opposite extremes (whole surplus on chain = the entire gap explained;
whole surplus in issue slack = very little explained) — exactly where
instruction-count arithmetic stops being a measurement. Disambiguating
the two needs PMU-level IPC/cycle attribution, and this box blocks it
(`perf_event_paranoid = 4`) — the same falsification note h2-asm-bit
recorded.

## The deliverables

1. **The missing comparison is closed.** On this box and rustc the
   wrapper's literal loop is the same 17 + 2 shape ours is, in both of its
   visible routes (raw LZMA slice-driven and LZMA2 buffer-driven). There
   is **no schedulable difference** in the per-bit loop to adopt: no mul
   register pattern, no alloc-order artifact, no spills, no per-bit
   bounds check, no loop-invariant leakage on either side. The prior
   emit census's positive census of OUR loop is now complemented, not
   contradicted.
2. **A prior receipt's static claim needs its correction recorded.**
   h2-inline-boundary audited the wrapper's source for inline attributes
   and predicted two real call levels per literal
   (`LiteralDecoder::decode` → `LiteralSubDecoder::decode`). The emitted
   reality on rustc 1.100.1: both are fully inlined — the wrapper's only
   real calls in the decode loop are `LzDecoder::repeat` (per match copy)
   and the two `LengthCoder::decode` instances. Any future lever that
   argues *from* the boundary shape must argue from the emit, not the
   attribute audit.
3. **Weighted explanation of the ~10% gap: honest partial.** The
   instruction census cannot see the gap; the region it must live in is
   the per-symbol bookkeeping tail (our out-`Vec` push + dict/pos/state
   write path vs the wrapper's ring-only store + bulk flush) and the
   inter-op head ordering — the same region the campaign already
   measured at +0.45% (dict/out bulk, h2-dict-bulk) when adopted as ONE
   lever. The point-estimate arithmetic puts the tail surplus at the gap's
   magnitude or below, but its realized wall cost is decision-latency
   bound and not resolvable from emitted code on this box.
4. **No schedulable one-shot exists to prototype with a predicted
   delta ≥ +5%** (the campaign's implementation bar, 8+1 gates): the only
   named candidate is the dict/out write shape, held at +0.45% by its own
   receipt — below the bar, measured, and not a scheduling change.
5. **Next instrument, if anyone wants the last word:** root-fire
   `perf stat` on the two bench rows (PMU access at this box) reading IPC
   and L1/store cycles for the same windows; the ask is escalation beyond
   this study's mandate, recorded deliberately as the falsification path.

## Artifacts

Build/emit commands (from `/tmp/h2-emit-census`; `.s` files land beside
each crate's build output):

```bash
cargo build --release --bin emit_census && ./target/release/emit_census
# babel sanity: both paths decode the same 2 MiB sample byte-exact

RUSTFLAGS="--emit asm" cargo build --release --bin emit_census
# asm for lazippy (RangeDecoder + decode engine), lzma-rust2 (LZMA2 buffer route), xzippy lib

cargo build --release --benches
cargo bench --bench decode        # xzippy LZMA2 pair (control observation)
cargo bench --bench lzma1         # receipted LZMA1 A/B on this box

RUSTFLAGS="--emit asm" cargo build --release --benches --bin emit_census
# pulls the raw-LZMA wrapper route (LzmaReader<&[u8]>) instantiation too
```

Elementary sites read (paths as emitted by this run; the `.s` files are
regenerated from the same sources at each `--emit asm` pass, symbol names
stable):

- wrapper LZMA1 route (fused `LzmaDecoder::decode<RangeDecoder<&[u8]>>`
  inside `LzmaReader<&[u8]>::read`): `target/release/build/xzippy/d9f870f2f45eeb72/out/lzma1-*.s`, `.LBB156_38/.LBB156_39/.LBB156_47`.
- wrapper LZMA2 route (`LzmaDecoder::decode<RangeDecoderBuffer>`):
  `target/release/build/lzma-rust2/<hash>/out/lzma_rust2-*.s`, lines 5–800,
  steady `.LBB0_26`, preamble `.LBB0_27`, is_match `.LBB0_10`.
- ours LZMA1 (the receipted 105 MiB/s row's engine):
  `target/release/build/lazippy/<hash>/out/lazippy-*.s`,
  `Engine::decode_exact` `.LBB33_26`, normal-lane preamble `.LBB33_27`.
- ours LZMA2 (xzippy walker engine, 19.02 ms row):
  `target/release/build/xzippy/784bfe06769e1c02/out/xzippy-*.s`,
  `decode_chunk_stream` steady `.LBB48_85`, preamble `.LBB48_86`,
  is_match `.LBB48_154`, matched lane `.LBB48_122`, literal tail
  `.LBB48_126`.

The weighted shares in this census come from the recorded `decode_attr`
counting run (lazippy `examples/decode_attr.rs` with `--features
decode-attr` on the identical 671,072-byte sample), receipted in
h2-asm-bit's Step 1 (`/tmp/h2-asm-bit/NOTES.md`, counts in
`/tmp/o-decode-attr-terms.txt`); the example itself was not re-run here.

Study artifacts added on this branch (measurement-only; no production
path touched): `src/bin/emit_census.rs`, `benches/lzma1.rs`, the
`[[bench]] lzma1` block in `Cargo.toml`, and this file.

## Decision

Stop. No implementation slice. The 8-receipt ledger stands; this study
records receipt #9: the wrapper's literal loop does not differ from ours
on the same box/rustc — identical 17 + 2 emit, identical chain, no
scheduling artifact — and the residual ~10% wall gap cannot be attributed
to any single emitted-code difference of the literal loop. It accumulates
in the already-receipted per-symbol write-path family (+0.45% measured)
interleaved with run-order effects below this instrument's sight, with
the PMU-level counter run as the named falsifier.
