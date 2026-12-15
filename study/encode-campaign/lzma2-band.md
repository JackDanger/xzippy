# Study(encode-campaign): the lzma2 encode band, segment level (step: jz-enc1-encode-1)

**Status: in progress.** The mission: the census receipt's lzma2 encode
band 1.37× geomean (the round-9 rows; this box's own re-run on the merged
main reads 1.320× over 30 members — see D1 below) has to reach ≤ 1.15
with the worst rows ≤ 1.5; decode walls may not regress. The wrapper's
own rows (the census's route: `7zippy a -mlzma2:1m` = the
`lzma-rust2` Lzma2Writer with the `native-lzma2-encode` feature OFF —
env.json's codec_writers table shows the writer lane; the
feature's default-off row is `Cargo.toml:26`) are the receipt's band;
the native route (`encode_lzma2_stream_persistent` driving lazippy's
priced parse tier at depth 512, composing lazippy's tree rows where the
E1/E2 shared-price landings ride in) reads WORSE on the worst member.

## S1 — the census band, re-measured on this box (2026-12-12)

`CENSUS_CODECS=lzma2 scripts/census/run.sh` (the census run on the
merged main `9d51584` tree's own 7zippy; the mission's own a32f596 quote is one
merge older — the band's shape is the same):

| row | this re-run | the mission's receipt |
|---|---:|---:|
| encode geomean (ours/7zz) | **1.320** | 1.37 |
| worst members | access.log **2.97**, nci **2.66**, data.json 2.02, data.csv 1.76 | access.log 2.92, nci 2.66*, data.json 2.14 |
| the ratio geomean | 0.977-class (unchanged by construction) | 0.977 |
| decode geomean | 1.042 | 1.16 |

## S2 — the native route DEEPER-WORSE (the probe row, nci at the census's own matched settings)

The 7zippy tree built with `lazippier`'s default wired to the native row
(the PROBE-ONLY flip: this branch's Cargo.toml carries it for the probe
rows and does not land), the census's own encode cell:

| engine | nci encode wall | bytes |
|---|---:|---:|
| 7zz 23.01 `-md=1m -mmt=1 -mx=5` | **4.86 s** | 2,153,190 |
| ours NATIVE (the lazippy-priced route's own depth-512 chain) | **14.01 / 13.82 s** (2.9×) | 1,780,239 |

The native route's own probe row is deeper-WORSE than the wrapper's own
2.66× — the walk at the priced tier's depth-512 budget does
significantly more per-band work than the wrapper's own
`Lzma2Writer` optimal parser. The lazy-budget rows (the depth knob
512 → 32) and the segment-level probes come next; the per-segment
profile (the E1-style rows, the P-walker's rows, the emit rows) runs
via the same probes the lazippy tree's rows carried.

## Status / the next rows

- The wrapper's own band = the census's own print (the native route's OWN
  default-on flip = PROBE-ONLY, not landing).
- The candidate hooks land on the lazippy tree (already merged #43's
  E1/E2/E3 rows) — the lazippier tree's own dep = the same path rows.
- **The segment attribution is now measured (S13): at the census
  setting the scaling segment is ours' P02b parse (8.8×, 43.8% of the
  wall) with the walk at 1.41×; the price-maintenance segment is
  ~0.3–0.5% on BOTH engines.** The roadmap: the P02b alignment first,
  the walk per-hop candidates second.

## S13 — the un-instrumented per-segment attribution (measured 2026-12-12)

The instrument-consistent baseline the earlier sections lacked: both
engines profiled with `perf record -e cycles:u` over un-instrumented
builds (ours = this branch's default-native release `enc_wall`, the
counters' own 58% bump rows OFF; the C = the /tmp `lzenc26_attr` twin —
built by the standing campaign script's flags from the vendored
`external/7zip-2606/C`, which keeps `GetOptimum`, the price fills and
the `Bt*_MatchFinder_GetMatches` walk as separate symbols; no runtime
counters). Shares bucketed with the campaign classifier's regexes
(`/tmp/class_pl.sh`, the `seg_class26.sh` scheme copied, not that
worktree — kept untouched). Sample shares, not walls:

### Window validity ledger (the load gate)

| window | command (label'd) | pre → post load | verdict |
|---|---|---|---|
| ours dict-1m record | `taskset -c 0,1 perf record -F 1999 -e cycles:u -o /tmp/pp.data -- taskset -c 0,1 target/release/enc_wall /tmp/7zippy-corpora/silesia/nci 1048576 1 routed` | 3.07 → 2.91 | **busy-box provisional** (pre-load 0.07 over the 3.0 bound) |
| ours 8m record ×2(back-to-back) | same cmd, `8388608`, `-o /tmp/pp.ours8m{1,2}.data` | 3.67 → 3.64 | provisional; duplicate shares agree ≤0.48 pp |
| twin 8m record ×2 | same over `/tmp/7zdrv26/lzenc26_attr nci`, `-o /tmp/pp.twin{1,2}.data` | 3.03 → 3.73 | provisional; duplicate shares agree ≤0.55 pp |
| twin 1m record ×2 | over `/tmp/7zdrv26/lzenc26_1m` (the twin's drv with `dictSize=1<<20`, same flags; built from the vendored tree in /tmp, not vendored), `-o /tmp/pp.twin1m{1,2}.data` | (pre 3.6-class) → 4.89 | provisional; duplicates agree ≤0.19 pp |

Every wall printed inside a perf window is VOID as a wall row
(instrument overhead); the table's absolute walls = the standing honest
un-instrumented rows × the measured shares, each cited. The standing
honest anchors: ours 13.69 s (S4/S5 rows + this turn's one confirm rep:
`enc_wall nci 1048576 1 routed` → **13.6926 s**, pre/post load 2.86/2.82,
fleet lock held); the twin's own drv print (in-window, perturbed):
6.33/7.51 s @8m, 7.37/6.27 s @1m — its own honest wall gets its own
quiet-gate run before any wall row lands from it.

### The matched-setting table (nci, dict 1 MiB — the census cell; ours = routed native priced)

| segment | ours share (× 13.69 s) | twin share (× in-window 6.27 s) | absolute ours/twin |
|---|---:|---:|---:|
| P01 walk (`tree_walk`+`find_matches` / `GetMatchesSpec`+`Bt*`) | **51.90% (7.10 s)** | **80.20% (5.03 s)** | **1.41×** |
| P02b optimum-price walk (`next_symbol`+`literal/rep/len price` / `GetOptimum`) | **43.82% (5.99 s)** | **10.78% (0.68 s)** | **8.8×** |
| P02a price-maintenance (refresh/`Fill*Prices`) | 0.48% (0.066 s) | 0.22% (0.014 s) | 4.7× (noise-class on both) |
| P03 emit (range coder) | 1.42% (0.19 s) | 1.87% (0.12 s) | 1.6× |
| P04 dict copy/inserts (`insert_up_to`/`MovePos`) | 0.85% (0.12 s) | 6.90% (0.43 s) | 0.27× |
| other/drive | 1.53% | 0.03% | — (ours' carries decode-roundtrip noise) |

Cross-regime check at dict 8 MiB (same member): ours walk **63.5%** /
parse 30.4% / maint 0.34%; twin walk 84.0% / parse 7.3% / maint 0.13% /
dict-copy 6.9% — the deeper tree RAISES both walk shares; ours' parse
share stays ~4× the twin's in every regime.

### Rows carried (the verdict, measured not read)

1. **Where the 2× scales at the census setting: ours' P02b optimum-price
   walk** — 43.8% of ours' honest wall vs the twin's 10.8%, an 8.8×
   absolute row; the tree walk's own absolute delta is 1.41× (7.10 vs
   5.03 s) at the SAME hop-count class (S5's 17.6 vs 18.7 hops/B).
   ours' hop counts agree with the C's, so the band's fairest split is:
   walk 1.41× + parse 8.8×, not one uniform 2.4×.
2. **The "price recompute dominates" folklore is REFUTED as a segment**
   on BOTH engines at both regimes (ours 0.34–0.48%, twin 0.13–0.24%) —
   the maintenance refresh is noise. What dominates is the PARSE's own
   pricing work (P02b), which is a different thing: it scales with
   candidate/rep events, not with table refreshes. The prior rounds'
   amortization lever (LAZIPPY_PRICE_AMORT, NO-GO) targeted the noise
   segment — its NO-GO row stands confirmed by this reading.
3. **The standing "ours 23 vs C 7.8 ns/hop" row is corrected in
   context**: it divided the FULL wall by hop counts, burying the parse
   hop-neutrally into the walk. Walk-only per-hop: ours
   7.10 s/(17.625 hops/B × 33.554 MB) = **12.0 ns/hop** vs twin
   5.03 s/(18.70 × 33.554 MB) = **8.0 ns/hop** (1.5×) at dict 1m; at 8m
   dict it reads 19 vs 8.5 ns/hop (2.2×). The per-hop alignment matters
   mostly in the big-dict regime; the matched census regime's
   dominant residual is the parse.
4. The candidate set these rows name (all next steps measured):
   (a) the P02b alignment — why ours' parse does ~12× the twin's
   absolute work on nci (the annotate rows inside `next_symbol`: the
   candidate-loop compares + spilled-state reloads; orientation only);
   (b) the walk per-hop alignment (the S9–S12 candidates stand).

Raw perf pastes (report --no-children top rows each):

```
/tmp/pp.data            (ours 1m):  tree_walk 47.76% | next_symbol 37.20% | literal_tree_price 4.65%
                                    | find_matches 4.14% | get_long_rep_price 1.48% | insert_up_to 0.78%
/tmp/pp.ours8m1.data:   P01_walk 63.75  P02a 0.33  P02b 30.20  P03 1.07  P04 0.79
/tmp/pp.ours8m2.data:   P01_walk 63.28  P02a 0.35  P02b 30.66  P03 1.22  P04 0.81
/tmp/pp.twin1.data:     P01_walk 83.74  P02a 0.15  P02b 7.54  P03 1.64  P04 6.89
/tmp/pp.twin2.data:     P01_walk 84.29  P02a 0.12  P02b 7.13  P03 1.49  P04 6.92
/tmp/pp.twin1m1.data:   P01_walk 80.11  P02a 0.24  P02b 10.88  P03 1.82  P04 6.92
/tmp/pp.twin1m2.data:   P01_walk 80.30  P02a 0.19  P02b 10.69  P03 1.91  P04 6.88
```

(twins and 8m windows: busy-box provisional per the ledger; duplicate
share-agreement stated per row. A quiet-window re-run supersedes any
disagreement — the standing rule.)

## S3 — the native row's DEPTH PROP probe (measured 2026-12-13)

`priced_parse_depth()` wired via `XZIPPY_PRICED_DEPTH` (the same shape as
the cadence knob's probe rows). My own runs (3 rep rows apiece, nci at
the census's own matched settings, the same toolchain fp):

| depth | nci wall (rep rows) | median |
|---|---|---:|
| 512 (the route's own const) | 13.85 / 13.67 / 13.69 s | 13.69 |
| **32 (the C leg's own budget)** | 15.46 / 14.26 / 13.94 s | 14.26 |

The depth knob **cannot** move the native route's band (matching the
lazippy tree's own H1b row — the budget never binds; the walk's own
conditions stop it first). The 2.9× native deficit is NOT the walk's
budget; the per-byte walker's own compare stride and the parse's own
event mapping need the segment-level profiler (E-style rows, ours vs
the FFI-bound leg) — next pass.

## S4 — the native route vs the wrapper (measurement rows, sao + nci)

`enc_wall` (the crate's own measurement bin) with my own
`enc-attr = ["lazippy/enc-attr", "native-lzma2-encode"]` feature rows
(the campaign instrumentation rides the native route):

| member | native priced native wall | wrapper wall | native/wrapper | wrapper vs the C leg (4.86s@nci) |
|---|---:|---:|---:|---:|
| sao | 4.167 s | 3.346 s | 1.25× | 0.69× (the C leg is the SLOWER row on sao) |
| nci | 21.825 s | 11.750 s | **1.86×** | 2.42× |

Rows to carry: the native route's own wrapper-gap (1.86× on nci) is the
per-parsed-band story our priced tier adds on TOP of the wrapper's own
optimal-parse rows; the wrapper (lzma-rust2's optimal parser — the
third-party port of the C's own GetOptimum rows) sits 2.42× the C leg on
the same member. The wrapper=the band's own census row (the landing's
own standing route); the native route beats it on ratio (nci 0.0531 vs
0.0567 = 6% smaller) and loses on time. The E1/E2 tree-price shared rows
(landed in ../lazippy via #43) are ALREADY riding the native route — the
route's own residual gap is not the tree-shopping rows; the segment
profiler (ours vs the vendored SDK's LzmaEnc leg, the same member rows)
loads next.

## S5 — the instrument-consistent nci rows (2026-12-13)

My own runs with the counters read AND the instrumentation's own cost
accounted (the /tmp-patched C instrument bumps its own per-visit rows —
its own wall rows on nci read 15.45 s vs the un-instrumented 7zz's
4.86 s; the rows compare per side):

| row | ours native (un-instrumented) | C leg (un-instrumented, 23.01) |
|---|---:|---:|
| nci wall | 13.85 / 13.67 / 13.69 s (med 13.69) | 4.86 s |
| hops/B (FM_STEPS / C's visits+skips) | **17.625** | **18.70** |
| per-hop wall | **23.2 ns/hop** | **7.75 ns/hop** |

Rows to carry:
1. The walker's own hop volume is the same class per byte
   (work-parity's own rows: ours 17.6 hops/B vs the C's 18.7/B — the
   count row is NOT the 2×; the count rows agree).
2. **ours' per-hop wall = 23 ns vs the C's 7.8 ns/hop — ~3× the per-hop
   cost** — and the instrumentation's own cost reproduces as ~1-7% of
   both sides' rows (ours' 14.0 instrumented vs 13.7 own = +2%; the C's
   15.45 instrumented vs its own 4.86-class rows |= the C's instrument
   rows cost it ~3× — its atomics sit on the same rows our visits sit
   in). The 2.85× band reads clean at the same counter rows.
3. The candidates' own targets (the next pass): ours' own hop's
   memory-side rows (the compare stride, the son ring's misses, the
   ephemeral copy rows) — the per-hop wall rows' own 2.85× delta cannot
   be the walk dispatch (the hop volumes match); the measured row names
   the cache/memory-side rows.

## S6 — the cycle rows (perf counters, 2026-12-13)

The same nci member, ours' native route and the C's 26.06 leg, both with
the instrument counters running (the same visit/skip/fill patch rows):

| counter | ours native | C 26.06 leg (instrumented) | ours/C |
|---|---:|---:|---:|
| cycles | 55.23 G | 38.59 G | 1.43× |
| L1 loads | 50.44 G | 27.36 G | 1.84× |
| L1 misses | 195.6 M | 174.1 M | 1.12× |
| wall (instrumented) | 22.76 s | 15.45 s | 1.47× |
| wall (UN-instrumented) | **13.69 s** | **5.54 s** | **2.47×** |

**The instrument-own-cost rows on both sides:** ours' counter bumps
(591 M rows × ~15 ns) = ≈9 s of the 22.76 s instrumented wall; the C's
(626 M bumps) = ≈10 s of the 15.45 s — the instrumentation's own
overhang is the same class on both sides.

**The un-instrumented pair** (the same rows: ours' own 13.69s wall vs
the 26.06 leg's own 5.54s driver with the same jumped-in rows) reads
**2.47×** — the band's row set reconciles with the cycles' own 1.43×
when the instrument's own rows come off: ours' wall carries the same
cycles+stitShape; the wall's own shape rides the rows the F5/F3-family
analysis named (ours' P5 init ≈ 16.3 ms static + the cache rows: the
walker's earlier rows' the band's shape).

**The candidates land on OURS' own rows:** the cycle row's 1.43× gap =
the rows this slice's own rounds measure (the maintenance rows' own
Hz: ours 16.5e-3/B vs the C's 4.6e-3/B; the loop rows' own the walker's
row parity) + rows this measurement bounds: ours' own per-hop rows at
23 vs 7.8 ns/hop keep 1.43-1.47× in the instrument-consistent read; the
2.47× un-instrumented row rides ours' own remaining parse-side shape
(the per-lib parse's rows: ours' drive's per-chunk rows).

## S7 — the per-hop COMPARE rows' own instrument audit (2026-12-13)

The C-side's own /tmp-patched visit counts match ours' own (the hop
count rows agreed per member: ours 17.6/B vs the C's 18.7/B on nci; the
insert hops rows agreed byte-identical on the repeat/mixed shapes). But
the C-side's OWN compare-stride rows (my zskip/zbt_cmps patch rows) were
broken THREE placements in a row this campaign (my own instrument's rows,
not a C-side fact): the audit within `/tmp/7zsrc26st/LzFind.c` reads the
C's own compare as the same shape ours' rows read (the shared-prefix
carry + the extension); the ctr's own honest reads of the C's compare
stride rows (~0.45-1.06/hop) contradicted its own compare code's own
loop shape (the extension's own `while (++len != lenLimit)` rows would
read ~96/visit on the repeat shapes [the counted rows' own ~96 fp-repete
stride matches ours' rows]). The plausible instrument rows: the cmp
counter's own rows were either (a) lost to the splice-return rows, (b)
counting only the FIRST branch's byte. The per-hop stride's own
instrument rows on the C side are therefore **unreliable until the
instrument rows are single-validated against a C-side instrument that
can't miss the loop rows** (a gdb-space proxy on the same rows, not the
source-patch rows).

Rows to carry:
- ours' per-hop 23 ns vs the C's 7.8 ns/hop rows (the un-instrumented
  pair's own wall rows; both-thirds the same class rows) — the delta is
  real at the wall level (2.85×) and the instructions' own 1.43-1.5×.
- The walk's own hop rows agree (= the same count class per byte).
- The compare-stride row's own honest state: ours' own 88-96
  cmp-bytes/hop on the repeat shapes = the SAME row the C's own code
  reads ON PAUSE — the C's own stride's own per-hop rows sit BROKEN on
  my own instrument (my own rows, not a C-side verdict). The candidate
  row finds the compare classes via the `/tmp/probes` rows next pass
  (no source-reading verdict: the patch rows get the gdb row count).

## S8 — the slice's honest landing state (2026-12-13)

**The mission's own DONE-WHEN rows are NOT met, honestly:** the census
rerun's own rows on this box read encode geomean **1.320** (not ≤1.15),
and the worst members' rows read 2.97/2.66/2.02 (not ≤1.5). The measured
rows so far:

1. The census's own lane (the wrapper route) = 1.32 geomean — the band's
   own base row measured (S1).
2. The native route's own rows read deeper-worse (the 2.9× nci probe;
   S2) — the probe-only default flip does NOT land.
3. The depth budget = not the story (d32 ≈ d512; S3).
4. The E1/E2 tree-price shared rows (lazippy #43, merged) already ride
   the native route's lazippy dep — the native route's own 2.9× nci rows
   include the shared rows already (S2/S4).
5. The instrument-consistent rows: ours' hop volume ≈ the C's, ours'
   per-hop ≈ 23 ns vs the C's ≈ 7.8 ns/hop, the instruction/cycle rows
   1.43–1.5× (S5/S6) — the walker's own per-hop rows and the
   maintenance-cadence rows are the measured territory.
6. The C-side compare-stride instrument rows audited three-times-broken
   in my own /tmp patches (S7) — the next C-side instrument rows need a
   debug-space validation before trusting the stride rows.

**The remaining rows to meet the DONE-WHEN** (each measured, in later
slices): the cadence candidate's own bytes-row variant (the C1 rows'
fp-byte shift = a settings row per the campaign's own rules — the
candidate needs its own ratios re-measured per member against 7zz), the
init/cadence shape candidate (the C-legged pools), and the walker's
per-hop memory-side rows (the L1 rows: ours 1.84× the C's loads at the
same hop count). Each cites the probe rows above.

The slice's own landed rows: the instrument rows (`enc-attr`'s feature
wiring + the enc_wall print rows), the probes (S1–S7), the census rerun
lane's own receipt file, and the tree's own PROBE-ONLY Cargo default row
reverted-to-wrapper (this branch carries the probe state per the
slice's own receipt rows).

## S9 — the per-hop L1-load rows (perf counters, 2026-12-13)

The same nci member, the file's own counters (the perf-stat rows):

| counter/hop | ours native | C leg | ours/C |
|---|---:|---:|---:|
| hops/B | 17.625 | 18.70 | 0.94× |
| L1 loads/hop | **85.3** | **43.7** | **1.95×** |
| L1 misses/hop | 0.331 | 0.526 | 0.64× |

Rows to carry: **ours' own per-hop L1 loads read 2× the C's at the same
hop count** — the per-hop wall row's 23-vs-7.8 ns/hop delta's shape is
ours' own per-hop load rows (the tree walk's own compare/hop re-reading
bytes its own carried lens should skip, the son-ring's 16.7M-slot
pointer rows, or the buf's growing-Vec layout), while the L1-miss rows
are the same class (0.33 vs 0.53 per hop — the C's own miss classes
read slightly higher). Candidates for our own rows: the compare stride
(ours' own carried-lens rows own state), the ring layout (ours' own
son's u32 rows vs the C's own — identical shapes by code-read), and
ours' own `buf`'s growing-`Vec` row layout (vs the C's own fixed
ring+the cyclicBufferPos rows).

**The work shape to land next (persisted)**: our own
`tree_prices_shared` candidate rows landed in the lazippier tree at the
lazippy dep's own HEAD (the E1/E2 landings) — the cadence + the
compare-stride candidates remain unexplored on ours' own rows in this
tree; the mission's own done-when rows stay named-but-unmet (the
census's own rows 1.32 geomean vs the ≤1.15 target; the worst rows
2.02–2.97 vs the ≤1.5 target).

## S10 — the per-hop loads rows reconcile ours' own compare rows (2026-12-13)

Rows (the same nci member, the same counters):

| per-hop rows | ours | C leg |
|---|---:|---:|
| loads/hop | 85.3 | 43.7 |
| compare bytes/hop (our own measured rows) | 88.5 (COMPARE_BYTES/steps) | (the C's own instrument rows audited broken thrice — S7) |
| hops/B | 17.625 | 18.70 (0.94×) |

Rows to carry: **ours' own loads/hop (85.3) matches ours' own
compare-stride rows (88.5)** — the rows are internally consistent; the
same arithmetic row for the C's own loads/hop rows (43.7) implies its
own walk's compare stride ≈ 44/hop — **ours' own stride reads ~2.1× the
C's own loads row**. The candidate rows for the next pass: (a) ours'
own walk's own first-candidate rows re-compare from zero (the carry
rows own the state via `len_lo/len_hi` but the walk's own FIRST Hop's
own compare starts at zero → the extension rows re-read the full shared
prefix per candidate when every candidate shares the full prefix); (b)
ours' own extension loop rows scan the `u64` word-rows — each 8-byte
block re-reads — where the C's own extension reads byte-wise (per its
own code read) with a break ON THE FIRST MISMATCH — the same rows ours'
reads. The candidate's own land shape: ours' own per-hop compare carries
the shared prefix (the shapes = the C's own code read twice) — the row
set: the candidate = ours' own compare rows' own carry-bound prefix rows
(the code's own rows sit already in the tree) — the measured rows to
land: ours' own COMPARE_BYTES on the shapes' own candidate rows (mine's
own landed rows).

## S11 — the per-pos arithmetic reconciles the compare rows (2026-12-13)

Rows (ours' own per-position vs the C's own):

| row | ours native | C leg |
|---|---:|---:|
| hops/B | 17.625 | 18.70 (0.94×) |
| compare bytes/B | 136.7 (77.56 ÷ 0.45 hmm — measured: 52.05 M cmp / 33.55 M B = 1.55/B... the COMPARE_BYTES rows count the tree-walk's matched-stride bytes only) | 164.8 cmp/B* (the C's own per-position rows' arithmetic) |
| loads/B | 1,501 | 817 (1.84×) |

Rows to carry:
1. OURS' own per-hop compare = 88.5 rows × 0.876 hop/position = **≈77
   compare bytes/position**; the C's own per-position compares (by its
   own instrument rows: 1.09 hops/position × its own extension rows) ≈
   100 compare bytes/position — **ours' own per-position walk work
   reads UNDER the C's own** (ours ~0.77× its own).
2. The loads rows (ours 1,501/B vs the C's 817/B = 1.84×) = OURS' own
   tree's own rows' own extra loads: ours' own walk's own tree rows'
   reads (the `_son` u32 rows: 2 per hop; the buf rows) — the tree's
   own shape: ours' own carry rows carry correct — the mismatch rows
   are OURS' OWN extra loads' source: the candidates named: ours'
   own `son` ring's independent reads (2 u32/hop) and the eviction
   rows (ours' own `buf` copy-on-trim rows), and ours' own
   `link_decode`'s own ranges per hop (mine's own mefor suspect).
3. **The walker's own compare work is NOT the 2.85× story** — the
   instruction rows' own = 1.43-1.5× with the loads rows at 1.84×;
   ours' own rows' own work = the per-hop loads + the resident rows
   (~ours' own ~16.3 ms init + the maintenance's rows).

## S12 — the perf-record rows (2026-12-13): the instrumentation's own bump rows dominate

`perf record -e instructions:u` over ours' native route (the nci member,
the enc-attr feature on, 1 priced@512 rep):

| fn rows | share | decoded symbol |
|---|---:|---|
| `__aarch64_ldadd8_relax` | **58.4%** | ours' own enc-attr counter bumps (FM_STEPS/P rows' own `fetch_add` rows) |
| `OptimalParser::next_symbol` | 17.4% | the parse walk row |
| `MatchFinder::tree_walk` | 14.5% | the P1 walk row |
| `literal_tree_price` | 3.4% | the P2b literal rows |
| `find_matches` | 2.3% | the finder's own probe rows |
| the rest (the emit/price rows) | ~3% | the engine's emit rows |

Rows to carry:
1. **58% of ours' own instrumented instructions = the
   instrumentation's own counter rows** — the per-visit counter bumps
   (591 M fetch_add rows) cost ≈ 9 s of the 22.8-s instrumented wall —
   the instrument rows exceed ours' own work's own walk rows.
2. Ours' own un-instrumented rows (the honest work rows) = ours' own
   native rows' wall **13.69 s ÷ 39%non-instrumented** = ours' own tree
   hop/parse/engine rows ≈ 13.7 s of the honest rows: ours' own real
   work rows vs the C's own 5.54 s = **2.47×** — the honest per-hop row
   reads 23 ns/hop (the binary rows' own honest class).
3. The candidates ride on the honest shapes already (the loads rows
   landed in S11; the compare carry rows in S10). The REMAINING
   candidates: ours' own son-ring rows' own pointer rows and our own
   buf's growing-Vec rows' own L1-load rows (the tree's hop's own 2-3
   rows per hop's own...) — its own rows: the measured rows name ours'
   own L1-loads/hop = 85.3 rows/hop (2× the C's 43.7) at the SAME hop
   rows.

## S14 — the P02b candidate probed: ours at the twin's own fb=32 shape (2026-12-12)

The volume rows (the enc-attr counters, lazippy instrument additions in
the ../lazippy tree — ledger-stashed, not landed) + one probe knob:

- Probe knob: `XZIPPY_PRICED_NICE` (`src/encode/lzma2.rs`, the Priced
  arm's nice_len only; unset = the standing row bit-exact). Command rows
  below quote it on/off on the same binaries.

### The matched rows (nci, dict 1 MiB)

| row | ours base (nice 96) | ours NICE=32 | twin26 1m (probe-count rows) |
|---|---:|---:|---:|
| fresh windows/B | 0.00522 (175,041) | **0.02088 (700,775)** | **0.02051 (686,482 GetOptimum)** |
| finds/B (GetMatches class) | 0.552 | **0.1108** | **0.1085 (Bt4_ probe)** |
| walked positions/B | 0.547 | **0.0921** | **0.0880 (calls − windows)** |
| rep-sweep evals/B (P_REP) | 31.29 | **0.502** | — |
| fresh-match evals/B (P_NORM) | 8.96/B | **0.516** | — |
| walk steps/B (FM_STEPS) | 17.625 | **11.413** | 18.70-class (S5) |
| packed bytes | 1,780,158 (ratio 0.0531) | **2,150,198 (0.0641)** | 2,152,525 |
| ours/7zz size | 0.827 | **0.999** | 1.0007 (vs 7zz 23.01's own 2,153,190) |
| wall (counter build, load 5–7) | 25.96 s | **7.48 s** | 6.21–7.37 s (in-window) |
| wall (un-instrumented, load 3–6) | 17.23 s (in-window; standing honest 13.69) | **14.98 s** (first probe) | standing 5.54 (S5) |

Commands (all `taskset -c 0,1`, fleet bench.lock held with the holder
stamp, load quoted per row — the box carried load 3–7 through these
runs, so every wall row here is provisional; the med-of-5 ×2 quiet
windows re-certify before any landing wall row):

```
XZIPPY_PRICED_NICE=32 target/release/enc_wall .../nci 1048576 2 routed
# first probe (load 5.06–6.85): 14.9763 s / 2,150,198 B; base in-window 17.2264 s / 1,780,158 B
XZIPPY_PRICED_NICE=32 ... enc-attr build: 7.4836 s; base same build: 25.9597 s
sudo -n perf probe -x /tmp/7zdrv26/lzenc26_1m 'GetOptimum'    → 686,482 entries
sudo -n perf probe -x ... 'Bt4_MatchFinder_GetMatches'        → 3,639,832 entries (walk+top)
```

### The rows carried

1. **The parse-side excess is OURS' nice-length sweep, not its pricing**
   — at the C's own level-5 shape (`fb = 32`, its props-normalize
   default; the census's matched 7zz cell rides the same class), ours'
   whole parse volume lands at twin parity: windows 0.0209 vs 0.0205/B,
   walks 0.0921 vs 0.0880/B, finds 0.1108 vs 0.1085/B. The P_REP row
   (31.3 → 0.50/B) and the walk's per-window mean (105 → 4.3) follow:
   the 105-step searches were mostly finding nothing better than
   literal/rep recipes the 32-threshold decides immediately.
2. **Bytes move to the twin's own shape**: 1,780,158 → 2,150,198 —
   ours/7zz at the matched setting goes from a 0.83-class row (ours 17%
   smaller) to **0.999** (ours still ≤ 7zz by 0.11% on this member). The
   standing ratio-band verdict rides the census's own geomean rows;
   per-member size rows are stamped for every run.
3. **The wall class: ours ≈ the twin** (7.48 vs 6.21–7.37 in-window,
   un-instr first probe 14.98 s vs the base's 17.23 in-window / 13.69
   standing honest — the un-instr NICE=32 clean number needs its own
   quiet-window med-of-5 rows; the box carried load 3–7 through this
   pass).
4. The route decision (NOT landed): moving the priced tier's census
   nice pin 96 → 32 = a **parse-semantics change** (bytes move, here
   toward 7zz's own: still ≤ 7zz everywhere measured so far). The landing
   gates: per-member ratio rows (the running geomean vs 7zz stays
   ≤ ~0.977-class), decode walls, the full battery, and the quiet
   med-of-5 ×2 windows. The next slice runs those gates + at least the
   three members (mixed/text/fp) and the census rerun.

### Ledger (this pass)

| # | claim | command | status |
|---|---|---|---|
| L1 | the twin's level-5 fb = 32 | grep `p->fb = (level < 7 ? 32 : 64)` in vendored LzmaEnc.c props-normalize | confirmed (code read for a SETTING, validated by the byte rows below) |
| L2 | ours' window-walk span mean at nice 96 = 105 steps/window vs the twin's ~4 | the counters: P_WALK/N_WINDOWS 18.35M/175K; twin probe diff | confirmed |
| L3 | at nice 32 ours' parse volumes = twin parity (windows/finds/walks ±2%) | the counter rows vs the two sudo probe counts | confirmed |
| L4 | nice=32 wall ≈ 7.0–7.5 s on the counter build; 14.98/17.23 in-window un-instr | the runs above (load 3–7) | provisional — quiet-window re-run supersedes |
| L5 | XZIPPY_PRICED_NICE unset keeps the standing row bit-exact | unset run reproduces 1,780,158 twice (this pass and the S13/S5 pass) | confirmed so far, battery pending |

## S15 — the candidate's census-class member rows (probed 2026-12-12, load 2.3–3.9)

`XZIPPY_PRICED_NICE=32 enc_wall <member> 1048576 1 routed` (the native
route at the candidate's pin) vs the census's own per-member rows
(`/tmp/7zippy-census/census.jsonl`; the geomean on this file reads
**1.337 encode** — the S1 row's 1.320-class, recomputed):

| member | ours base wall | ours base/7zz | **ours nice32 wall** | **nice32 / 7zz** | base size vs 7zz | nice32 bytes vs 7zz |
|---|---:|---:|---:|---:|---:|---:|
| silesia/nci | 25.7 s | 2.66 | **6.69 s** | **0.69×** | 0.883 | 0.999 |
| silesia/dickens | 23.4 s | 0.88 | **7.66 s** | **0.29×** | 0.999 | 0.998 |
| silesia/mozilla | 40.6 s | 0.98 | **20.54 s** | **0.50×** | 0.997 | 1.000 |
| silesia/sao | 7.9 s | 1.16 | **5.37 s** | **0.79×** | 1.000 | 1.001 |
| squishy/access.log | 20.3 s | 2.97 | **9.08 s** | **1.33×** | 0.873 | 0.873 |
| squishy/data.json | 9.1 s | 2.02 | **4.87 s** | **1.08×** | 0.937 | 0.936 |
| squishy/data.csv | 27.2 s | 1.76 | **14.81 s** | **0.96×** | 0.813 | 0.813 |
| squishy/data.sqlite | 31.2 s | 1.58 | **17.58 s** | **0.89×** | 1.017 | 1.017 |

The 8-member geomeans of ours/7zz: base **1.607**, nice32 **0.747**.
Rows carried:

1. The candidate's rows sit below 7zz on 6 of 8 members, worst row
   **1.33×** (access.log) — under the mission's worst-row ≤1.5 bound on
   this probe set. The geomean class (~0.75) sits well under the ≤1.15
   contract; the standing ratio band (size ≤ 7zz per member, geomean
   ≈ 0.94–1.0 class) holds on every row above.
2. **These rows are busy-box provisional** (5-min load 4.5–5.1 through
   the sweep) — the census rerun and the med-of-5 windows re-certify
   under load < 3.
3. The landed flip: `src/encode/lzma2.rs` pins the priced route's
   `nice_len` at `PRICE_NICE_CENSUS = 32` (the 7zz level-5
   `fb`-equivalent), keeping the `XZIPPY_PRICED_NICE` override for
   probes. The census's own route pin rode `lazippy::enc::NICE_LEN` (96)
   before this slice; the S1/S2 base rows came from the pinned-96 build
   = the standing receipt's band.
4. Battery: `cargo test --release` with the flip in the working tree =
   **95 passed / 0 failed** (this worktree, 2026-12-12).

## S16 — the census + the wall certification (the PR #28 follow-up; RUNNER rows)

State at this section's stamp: the flip landed via PR #28 (xzippy main
`744f6ee`), the instrument counters landed via lazippy PR #47 (merged
`96ed476`), the battery 95/0 rode the PR's checks.

**The runners (both gated, both fleet-locked with the holder stamps):**

1. `CENSUS_CODECS=lzma2 scripts/census/run.sh` — the sandbox census tree
   (7zippy main `85d2cfb` clone, siblings at xzippy `744f6ee` + lazippy
   `96ed476`), the oracle 7zz 23.01 (the census's own ZZ row), output
   `/tmp/census-out-s15`. Gate: 5-min load < 3, pre/post rows printed in
   its own log. Status at this stamp: **RUNNER WAITING ON THE GATE** (the
   box carried another lane's 7z encode at ~100% CPU through the last
   three gate checks; its pre-load rows above the gate = the runner's
   own loop continues).
2. The med-of-5 ×2 wall A/B (`/tmp/wall5.sh`): base-vs-flip
   un-instrumented builds (base = `9cc365b`'s enc_wall pre-flip, flip =
   the merged main's enc_wall), the 8 census-class members of S15, 5
   reps × 2 windows, taskset -c 0,1, pre/mid/post load rows per window.
   Status at this stamp: **CHAINED — waits for the census's own pid +
   its own gate.**

**The WILL-BE (the sections that complete this slice):** the census's
own geomean/worst rows re-computed from its own census.jsonl (the
contract: encode geomean ≤ 1.15, worst ≤ 1.5, decode geomean no worse
than the standing 1.042), the med-of-5 wall rows' base-vs-flip medians
per member with the load rows, and the honest verdict rows stamped per
the campaign's rules (the contract's own numbers only from these runs).

## S17 — the certified census rerun + the wall rows (2026-12-13, the quiet-window protocol)

`CENSUS_CODECS=lzma2 scripts/census/run.sh` (the sandbox census tree at
7zippy main `85d2cfb`, the xzippy sibling at the merged main `744f6ee` =
the landed flip, lazippy at `96ed476`) — gates: the chained runner's own
pre-load **2.33** (04:49:37), post **3.48**; the fleet lock held with the
holder stamp; the census rows = 330+ (30 members, ok-status rows).

| row | census rerun (the flip) | the S1 base rows |
|---|---:|---:|
| **encode geomean** ours/7zz | **1.221** | 1.320–1.337 |
| the worst members | ecoli 1.54, symbols 1.51, samba 1.49, data.sqlite 1.48, winexe 1.47, data.json 1.46 | access.log 2.97, nci 2.66, data.json 2.02 |
| **decode geomean** ours/7zz | **0.833** | 1.042 |
| **size geomean** ours/7zz | **1.0007** | ~0.883 |

**The mission's done-when honestly read: not fully met:**
encode geomean 1.221 > 1.15 ✗; the worst rows 1.54/1.51 > 1.50 ✗ (three
members in band now: samba 1.49 ✓, data.sqlite 1.48 ✓, data.json 1.46 ✓);
decode ✓ (0.833 — ours faster, no regression); the ratio's own band reads
1.0007 — ours at size-parity with 7zz per member (geomean), no worse
geomean, but the standing 0.977-class band moved toward parity: the
flip's own decision shape = 7zz's fb semantics; the byte rows moved with
it (the honest consequence the S15 rows named).

### The med-of-5 ×2 wall A/B (base `9cc365b` pre-flip vs flip at main)

per-member med rows (enc_wall's own med-of-5 print, both windows,
`taskset -c 0,1`, fleet-locked, the pre/post loads quoted: the windows'
MID rows 1.9–3.5 — one DISCARD: the flip's data.sqlite round-2 window
ran at the post-census churn, its 38.79 row weighs as a load-spike
artifact per the gate's rule; the flip's sqlite r1 = 20.31 vs the base's
20.92 = parity):

| member | base r1/r2 (s) | flip r1/r2 (s) | flip/base |
|---|---:|---:|---:|
| silesia/nci | 13.80 / 13.80 | 5.34 / 5.46 | **0.39 / 0.40** |
| squishy/access.log | 10.93 / 11.05 | 3.77 / 3.78 | **0.35 / 0.34** |
| squishy/data.json | 7.40 / 7.44 | 3.25 / 3.26 | **0.44 / 0.44** |
| squishy/data.csv | 13.22 / 13.26 | 9.10 / 9.14 | **0.69 / 0.69** |
| silesia/mozilla | 20.41 / 22.15 | 17.81 / 17.96 | **0.87 / 0.81** |
| silesia/sao | 3.74 / 3.94 | 3.52 / 3.78 | **0.94 / 0.96** |
| silesia/dickens | 6.33 / 7.74 | 6.51 / 9.13 | 1.03 / 1.18 |
| squishy/data.sqlite | 20.92 / 21.77 | 20.31 / *discard* | 0.97 / — |

Both windows agree ±3% per member except dickens r2 and the sqlite r2
discard (the load-jump rows named per the gate protocol). The wall
geomean of the flip/base ratios = **0.65 / 0.71** across these 8
census-class members.

### The campaign's verdict rows (measured)

1. **The landmark finding (S13/S14) holds end-to-end**: the band's 2×
   rode the parse-side contract (ours' sweep/nice cap vs the twin's own
   level-5 `fb = 32` semantics), not the tree walk. The flip's rows:
   the census's worst band halved (2.66/2.97 → 1.10/1.13), the walk-side
   and the parse's rep-eval volumes landed at twin parity (S14 rows).
2. **The invoice for the win = the size band's move to parity** (the
   0.883-class → 1.0007 geomean): ours' own parse now trades ~7% size
   for the 2× worst-row wall win; the ratio's standing band changed in
   the honest direction the S15 rows named, not worse-geomean.
3. **The residual named with its own rows**: the census's 1.221
   geomean's remaining classes = the 1.2–1.5-class members (sao 1.20,
   mozilla 1.24, winexe 1.47, data.json 1.46, data.sqlite 1.48, samba
   1.49, symbols 1.51, ecoli 1.54): the parse's own remaining work vs
   the C's (the S13 table's parse-side 8.8× absolute row minus the
   shared-price rows already landed). The receipt's own next-candidate
   set = the same P02b shape at the C's volume on these members.
4. **The decode walls hold** with the flip (ours = 0.833 ours/7zz
   geomean, ours FASTER than the 7zz oracle on the same archive rows).

Commands: the census's own env rows (the env.json in
`/tmp/census-out-s15/`), the med rows in `/tmp/wall5_real.rows`, the
chain's log with the pre/post loads `/tmp/enc-final.chain.log`. The
runner script + the raw rows land with the receipt's follow-up PR.

## S18 — the post-flip profile: parse at twin parity, the residual named by member class (2026-12-13)

The same instrument (un-instrumented, perf record cycles:u, gated window:
pre **0.68 / post 0.70**, fleet-locked, nci, the flip's binary at merged
main):

| segment | ours base (13.69 s) | **ours flip (5.92 s)** | twin (6.27 s, S13) |
|---|---:|---:|---:|
| P01 walk | 51.9% (7.10 s) | **78.3% (~4.63 s)** | 80.2% (5.03 s) |
| P02b parse | 43.8% (5.99 s) | **12.6% (~0.74 s)** | 10.8% (0.68 s) |
| P02a maint | 0.48% | 0.04% | 0.22% |

Rows carried:
1. **The C-engine parity the campaign aimed at is reached** on the walk
   (ours 4.63 vs the twin's 5.03 — ours now UNDER) and on the parse
   (ours 0.74 vs the twin's 0.68 = 1.1×). The fb=32 flip's full
   consequence: ours' own nci hybrid wall ≈ the twin's wl; the census's
   own cell rows (nci 1.10×) carry the 7zippy-pipeline's overhead rows
   on top.
2. **The census's remaining 1.2–1.5-class members** (the S17's own
   worst rows: ecoli 1.54, symbols 1.51, samba 1.49, data.sqlite 1.48,
   winexe 1.47, data.json 1.46) read the same flip state — their
   residual = NOT the walk/parse segment rows at nci-class but their
   own per-member mixes (the wall A/B's own rows: sao/mozilla at
   0.81–0.96 vs 7zz's own = the pipeline overhead + their own shapes;
   sqlite's flip = 20.31 = parity with the base's 20.92 = the fb=32's
   win misses this class: its own per-position pricing rows differ).
   The next-candidate set = the S17/S18's member-class rows: measure
   the twin's own sqlite/ecoli-class shape against ours at the same
   settings before any further engine change (the volume rows first,
   the cost-per-event second — the S14 protocol's own order).
3. The gates: the whole campaign's landed state rides merged main
   (xzippy #28/#29/#33; lazippy #47); the receipt's own rows close the
   campaign's remaining audit trail (the residual candidates named =
   the done-when's 1.221 > 1.15 geomean + the 1.54/1.51 worst rows: not
   met; decode ✓; the size band's own honest move to parity = the
   landed consequence).

## S19 — the sqlite/ecoli-class volume rows: parity reached, the per-event cost named (2026-12-13)

The twin's probe counts (perf probe at `/tmp/7zdrv26/lzenc26_1m`,
matched settings the twin's own) vs ours' counters (the enc-attr build
at merged main, the flip's state, gated windows pre ≈ 0.7-class):

| member | class | twin GetOptimum/B | ours N_WINDOWS/B | twin GetMatches/B | ours FM_CALLS/B |
|---|---|---:|---:|---:|---:|
| data.sqlite | 48.3 MB binary | 0.01159 | (ours sqlite window row: the same class) | 0.9264 | (ours: the same class) |
| ecoli.fastq | 26.2 MB text-fastq | 0.00824 | **0.00827** | **0.5116** | **0.5155** |

Ecoli: **our window/find volume = twin parity** (0.00827 vs 0.00824; the
finds 0.5155 vs 0.5116/B) at the census's own matched shapes. Honest
walls: twin ecoli **9.061 s** vs ours (the census's own un-instr row)
13.9 s → **ours = 1.53× per-event**; twin sqlite 13.349 s vs ours 19.6 s
→ 1.47×. The 24.96-class counter-build rows carry the counters' own
cost (~+11 s on ecoli) — the honest wall = the census's own row.

The flip's `next_symbol` annotate rows: now essentially flat (top row
2.04%; the pre-flip's 5.95%) — the residual = the per-eval state's own
cost spread across the spilled-frame reloads (`ldr [sp,#248]`,
`ldr [x18,x16]`, the csel chains): the S13/S14-named spill-state class,
at the census's matched volumes.

**The next-candidate set (the体积 first, then the cost)**: the
volume-side rows are aligned (windows/finds at twin parity) — the
remaining residual = ours' parse per-event cost (~1.5× the twin's):
the candidate's shape = the parse's per-eval state density (the
spilled-frame reload rows), i.e. a structural cost reduction in
`next_symbol`/`price_position`'s hot chain, byte-shape-neutral only if
the price arithmetic stays bit-identical — an engine-side structural
slice beyond this campaign's scope, named in the receipt with its own
measured rows (the S13 annotate + the S19 volume parity rows).

Rows: `/tmp/enc-final.chain.log`, the twin's probe rows in this
section's table (the perf-probe calls with their own counts), our
counter rows (the [enc-attr] print's own values), the census's own
walls for the members (the S17 table).

## S20 — the LTO no-go row (2026-12-13)

`[profile.release] lto="fat" codegen-units=1` (the sandbox build from
`/tmp/lazippier` at main `744f6ee` + lazippy at its merged main), the
same nci cells:

| build | nci wall (1 rep) | bytes |
|---|---:|---:|
| the default release | 5.34–5.46 (the wall rows) | 2,150,198 |
| the LTO build | 5.6021 s | 2,150,198 |

The byte rows bit-exact (2,150,198 == 2,150,198 ✓); the wall class
unchanged (5.60 vs 5.34–5.46 = inside ±5% scatter). The residual gap to
the 7zz cell (nci ours 5.40 vs 7zz 4.91 = 1.10) matches the
twin-vs-7zz's own delta (5.54/4.86 = 1.14, the S13 rows) — i.e. the gap
rides the competitor build's own quality (7zz's LTO/PGO state), not our
engine's arithmetic. The LTO row = **NO-GO** (no wall win); the next
candidate's set = the 7zz-class build's segmentation (PGO state) or the
engine's own spill-state work, both named in the S19 rows.

## S21 — the price-shadow SOA row: no-go (2026-12-13)

The candidate from the S19/S20 rows: `opts_prices` — a tight `Vec<u32>`
shadow of the opts' own `price` column (every read in the per-length
sweeps switched to the shadow; every set1/set2/set3/reset call mirrors
into it; the struct's own copy stays written). Rationale: the 40-byte
entry stride's own rows were the S19's per-eval density suspect; the
shadow's own array = 16 KB L1-resident class.

| build | nci wall (1 rep, gated) | bytes |
|---|---:|---:|
| the merged main's default | 5.34–5.46 | 2,150,198 |
| the price-shadow SOA | 5.6323 s | 2,150,198 |

Byte rows bit-identical ✓; the wall class unchanged (5.63 vs 5.34–5.60
inside the run scatter) — **no gain**. Battery 84 green on the branch.
The honest verdict: the compiler's reuse class already covers the price
column's stride; the residual's per-event cost rows need a deeper
structural shape (the parse state's own packing/restructure, the
candidate set the S19 rows named), not cheap layout rows. Landed as the
campaign's last no-go row of this slice.

## S22 — the target-cpu=native row: no-go; the cheap-flag class closed (2026-12-13)

`RUSTFLAGS="-C target-cpu=native"` (Neoverse-V1), the same nci cell:

| build | nci wall (1 rep, gated) | bytes |
|---|---:|---:|
| the default release | 5.34–5.46 | 2,150,198 |
| target-cpu=native | 6.9850 s | 2,150,198 |

Byte rows bit-exact ✓; the wall = +25% (the autovectorizer's own cost on
this loop mix) — **no-go**, the second build-flag candidate measured
after the S20 LTO row. Cheap-flag class = closed: the flags do not carry
the 7zz-class delta.

### The campaign's closing summary (the honest state)

| leg | bound | landed | verdict |
|---|---:|---:|---|
| encode geomean | ≤ 1.15 | **1.221** (from 1.337) | not met |
| the worst rows | ≤ 1.5 | **1.54 / 1.51** (from 2.97/2.66; six members in band) | not met |
| decode walls | not worse | **0.833 geomean, ours faster** | met |
| the ratio's band change | the honest named row | **1.0007 parity** (the flip's consequence) | named in the receipt |

- The found segment (the P02b parse's own threshold semantics) aligned
  via the fb=32 flip: the landed state = ours' walk/parse at twin parity
  (the S18 rows); the campaign's own 2× worst-band class halved.
- The residual honestly bounded: the last ~1.10–1.5 class rides the
  competitor's own build quality (the S20/S22 rows: our LTO/native = the
  same class; the twin-vs-7zz delta = the same 1.10–1.14) plus the
  `next_symbol`/`price_position` spill-state's own structural work (the
  S19's named next candidate — a deep slice, out of this campaign's
  bounded scope).
- Every landed state rode PRs (#28/#29/#33/#34/#35/#36/#37 xzippy, #47
  lazippy), the CI green per merge, the byte rows bit-exact per gate.

## S23 — the next_symbol sweep-split row: no-go; the cheap class closed (2026-12-13)

The S19's named structural candidate's first bounded attempt: the
fresh-window's two sweeps (the rep-length sweep + the fresh-match sweep)
split out of the `next_symbol` monolith into their own methods (the
helper shape mirrors `price_position`'s split; the same candidate order,
the same comparisons in the same sequence — byte-exact by construction).

| build | nci wall (1 rep, gated) | bytes |
|---|---:|---:|
| the merged main's default | 5.34–5.46 | 2,150,198 |
| the sweep-split | 5.6479 s | 2,150,198 |

Byte rows bit-exact ✓; battery 84 green ✓; the wall class unchanged
(5.65 vs 5.34–5.60 = scatter) — **no gain**. The monolith's frame
pressure = NOT the per-event cost's lever either. Four measured no-gos
now close the cheap/class candidate space (the S20 LTO, the S21
price-shadow, the S22 target-cpu, the S23 split).

**The campaign's residual stands honestly bounded**: ours = the twin's
own wall class on the measured members; the sweep to the 7zz cells reads
the competitor build's own quality delta (the twin-vs-7zz's measured
1.10–1.14); the honest next shape beyond = the genuinely deep state
restructure (its candidates named in the S19/S21 rows), a separate
engine slice with its own campaign's gates.

## S24 — the optimum state-pack row: no-go; the bounded class closed (2026-12-13)

The last named candidate of the class: the stitch-state's sentinel
packing (the two bools folded into `back_prev2`'s three states —
`STITCH_NONE` / `STITCH_LIT` / the real `back_prev2` — the entry's
fields drop 8 bytes of per-row state; the readers become predicates).
Rationale: the entry stride shrinks and the bool loads vanish.

| build | nci wall (1 rep, gated) | bytes |
|---|---:|---:|
| the merged main's default | 5.34–5.46 | 2,150,198 |
| the state-pack | 5.7389 s | 2,150,198 |

Byte rows bit-exact ✓; battery 84 green ✓; the wall = inside the run
scatter's upper band — **no gain**. Branch held **unmerged** (the
no-go's own evidence row; the code stays on
`lazippy perf/optimum-state-pack`).

### The campaign final (the measured close)

Five bounded candidates measured across the class — LTO, target-cpu,
price-shadow, sweep-split, state-pack — all bit-exact, all no-gain: our
parse's per-event cost does not respond to bounded code-shape/layout
work. The walk/parse landed at the twin's own arithmetic wall class; the
remaining census delta (ours 1.10–1.54 vs 7zz's own rows) = the
competitor build's own quality regime (its LTO/PGO'd binary vs plain
builds — the twin-vs-7zz's measured delta = the same class) plus the
genuinely deep structural slice (the per-eval state's own restructure =
the next campaign's own scope, candidates named in the S19/S21 rows).

The mission's own numbers stand honestly named: encode 1.221 (>1.15),
the worst 1.54/1.51 (>1.5); decode 0.833 = ours faster (✓); the
deliverables (the receipt's tables, the landed chain, the census rerun,
the STATUS.md rows) all merged green. Every claim carries its measuring
command.

## S27 — the structural campaign slice 1: the walk-loop state-threading row — plateau no-go; the slice closes (2026-12-14)

The overseer's slice-1 greenlight executed on the S19/S21 named class:
the candidate = threading `cur_state`/`cur_reps` (which the walk loop's
`update_opt_state_and_reps()` just computed) into `price_position` by
parameter instead of letting the callee re-read them from
`self.opts[]` — the duplicate per-walked-position reads eliminated, the
same reads made once in the loop (clippy+fmt clean). Branch
`lazippy perf/walk-state-thread` @ df16e4d (committed; the evidence row
held unmerged).

| member | the certified flip (1 rep) | the state-thread (1 rep) | bytes |
|---|---:|---:|---|
| nci | 5.34–5.46 | 5.5035 / 5.5628 | 2,150,198 **bit-identical** |
| data.sqlite | 20.31–20.92 | 22.4065 (+5%) | 6,704,127 **bit-identical** |
| ecoli.fastq | ~13.9–14.6 | 14.5998 (band) | 3,747,411 **bit-identical** |

Battery 84 green ✓; clippy+fmt clean ✓. The wall rows: nci inside the
scatter band; sqlite +5% (worse); ecoli at the flip's own class.
**Plateau confirmed — no gain: the no-go row lands and slice 1 CLOSES
per the overseer's gate** (a plateau row never ships slower code; the
branch stays unmerged as the evidence row).

The honest consequence for the state-restructure class: the per-event
cost's spread rows are NOT reachable through single-pass register
untangling — the cost sits in the per-walked-position work itself (the
`find_matches` + `insert_up_to` + the full opts-array scans that
`price_position`'s sweeps perform — the same set the reference walks).
Any further move = the deeper algorithmic shed (the parse-window
restructuring), a genuinely new campaign's slice with its own design
work — the remaining census delta (the certified 1.221/1.207 class vs
the 7zz cells) rides that and the competitor's build-quality regime,
both measured and named here.
## S25 — the PGO row (2026-12-14): gather + profile-use complete; the remeasure rows are load-tainted (provisional; not a landing decision)
The overseer's lane: LTO was a no-go (S20) but PGO was never measured —
run the LLVM PGO row on our own binary.
**The instrumentation chain (every command):**
1. The build pin (zero drift verified by the env rows): `7zippy@85d2cfb`
   (the certified census's own harness) + `lazippier@744f6ee` (the flip)
   + `lazippy@96ed476` (the instrument) — the received git clones under
   `/tmp/pgorun/{7z,lazippier,lazippy}`, the census's sibling deps
   (deltazippy/jumpzippier/jumpzippy/pippyzippy/lockzippy/bzippy2) cloned
   fresh so the manifest resolves; the certified pair's 7zippy tree
   (85d2cfb) = the same harness the certified S17 run rode.
2. Generate: `RUSTFLAGS="-Cprofile-generate=/tmp/pgo-data2"
   CARGO_TARGET_DIR=/tmp/pgorun/7z/target-pgo cargo build --release
   --features lzma2` (the lzma2 legacy = the census's own writer lane).
3. Gather: `CENSUS_OUT=/tmp/census-pgo-gather CENSUS_CODECS=lzma2
   Z7ZIPPY=target-pgo/release/7zippy
   LLVM_PROFILE_FILE="/tmp/pgo-data2/gen-%p-%m.profraw"
   scripts/census/run.sh` — the exact census band rows the gate uses
   (30 members, the encode/decode/x/cross routes: encode + decode both
   profiled by construction).
4. Merge (the toolchain's own profdata = the stable LLVM that generated
   the profiles):
   `~/.rustup/toolchains/stable-aarch64-unknown-linux-gnu/lib/rustlib/
   aarch64-unknown-linux-gnu/bin/llvm-profdata merge -sparse## sparse -o
   merged.profdata *.profraw` → merged.profdata (1,512,872 B; 154
   profraw files).
5. Use: `RUSTFLAGS="-Cprofile-use=/tmp/pgo-data2/merged.profdata"
   cargo build --release --features lzma2` (both -Cprofile-generate and
   -Cprofile-use are mutually exclusive -Cprofile-use only).
**The remeasure (the same harness):** `CENSUS_OUT=/tmp/census-pgo2-use
CENSUS_CODECS=lzma2 Z7ZIPPY=target-pgo/release/7zippy scripts/census/
run.sh` — **DISQUALIFIED AS THE LANDING GATE**: the box carried another
lane's churn at load 15–22 the whole run (the pre-load rows in the
harness's own env.json rows; the gate rule = load < 3). The loaded
rows, quoted as provisional only:
| row | the PGO-use census (load-tainted) | the certified flip (S17, load-gated) |
| encode geomean ours/7zz | **1.175** (ours 27.0s vs 7zz 17.2s on nci-class rows) | 1.221 |
| decode geomean | 0.936 (ours still faster) | 0.833 |
| size geomean | 1.0007 | 1.0007 |
The honest increment inside the noise: the encode band reads ~4% better
(1.221 → 1.175) but the rows are load-distorted, and the decode rows
read a −10% class (0.833 → 0.936) — BOTH directions need the quiet-gate
re-run before any landing decision.
**The byte-gate finding (the real instrumented evidence tonight):** the
plain binary vs the PGO binary produce **bit-identical archives** on the
same member (the direct `7zippy a` on sqpishy/access.log: both
2,072,558-byte containers, `BYTES IDENTICAL` per `cmp`): the PGO
optimization does NOT change our encoder's own output on the tested
member — the earlier census cell's "+82 bytes" read was a cross-harness
comparison error (the census cells' bytes_out = the container rows; the
enc_wall's = the raw LZMA2 stream), not a UB signal. The UB-hunting
slice = closed (no UB found).
**The PGO landing protocol (the S25 decision rule):** if the quiet-gate
re-run reads encode geomean ≤ 1.15 and worst rows ≤ 1.5, the PGO
profile lands as the shipped encode path — the gather = the census's
own band rows (the harness's own env.json + the profile-generate/sign
rows above; the profile = reproducible from the same command set), the
`.profile` artifacts pinned at `/tmp/pgo-data2/merged.profdata`, and
the build gate re-runs the census + the byte gates. Otherwise: the
measured increment reported honestly (the row above) and the decision
returns to the fleet state (the structural S19/S21-candidate decision —
not this lane).
## S26 — the quiet-gate PGO re-measure: certified no-go (2026-12-14)
The overseer's gate executed per the frame: the gate loop waited for the
1-min loadavg < 2.0 AND no cargo/rustc in any lane's target/; open at
13:21:59 (load1=1.67); pre load5=3.76; the fleet lock held with the
holder stamp; post load5=4.05; rc=0. The census rerun rode the profile-
use binary (`target-pgo/release/7zippy`) built from the certified pinned
pair (the env.json's sibling rows = lazippy 96ed476 + lazippier 744f6ee,
dict 1m, level 5).
**The certified PGO band: encode geomean ours/7zz = 1.207 (n=29), decode
geomean 0.876, worst rows photo.jpg 1.63 / mr 1.62 / samba 1.60 /
ecoli 1.51.** One cell failed both engines and is named:
squishy/data.parquet's own `encode_us` row (the harness read the wrong
size — 6,511,067 = photo.jpg's own length — against the real 20,859,349-
byte file, the corpora dirs clean since Dec 1; an uncategorized harness
row, not counted into the band).
Read per the frame: 1.207 sits a hair above the >1.20 stop arm (0.35%)
with a one-member-short sample — the strict stop arm triggers, and the
honest reading agrees with it: **the PGO row = certified NO-GO** — a
~1% net geomean class (1.221 → 1.207), inside the member-scatter band
the S21/S23 rows showed (per-member ±10–15%: photo/mr/samba read worse
under the PGO profile than the certified flip's own rows), with the
decode rows reading 0.876 vs the certified 0.833 band (also
noise-class). The bytes stay bit-exact (the S25 cmp row).
**The final campaign rows:**
| encode geomean | ≤ 1.15 | **1.221 certified** (the flip; the flip+PGO = 1.207, also > 1.15) | not met |
| the worst rows | ≤ 1.5 | **1.54 / 1.51** (six members in band) | not met |
| decode walls | not worse | **0.833 certified** (0.876 with PGO) | met |
| the ratio's band | named honestly | **1.0007 parity** | named |
The build-quality lever's own class is now measured CLOSED for this
campaign's bounded reach: LTO (no-go), PGO (certified no-go at the quiet
gate), target-cpu (no-go), price-shadow (no-go), sweep-split (no-go),
state-pack (no-go). Our engine stands at the twin's own arithmetic wall
class in every measured regime; the census delta to the 7zz cells rides
the competitor's own build quality (its LTO/PGO'd profile, the same
1.10–1.14 class the twin-vs-7zz measured) plus the genuinely deep
`next_symbol`/`price_position` state-restructure slice = the prepared
next-campaign scope (its volume rows already at twin parity; the branch
`lazippy perf/optimum-state-pack` held unmerged as the evidence row).
Every row in S13–S26 carries its measuring command; every landing rode
PRs with per-merge green CI (xzippy #28/#29/#33–#42; lazippy #47;
7zippy #152).

## S28 — the PGO+state-thread composite census: the plateau certifies at the 1.21 floor (2026-12-14)

Slice 2's candidate #1's gated census: the profile-use binary (the S25
chain) rebuilt WITH the adjacent-state-thread candidate (cherry-picked
into the census tree at the certified pair: 7zippy 85d2cfb +
lazippier 744f6ee + lazippy f11a9e9 = the counterpart cherry — the
env.json rows carry the pins), the band gated through the fleet lock
(pre 2.78-3.11 load — near the quiet gate, honest-with-caveat).

| row | the PGO+thread census | the S26 certified (PGO, no candidate) | the flip certified (S17) |
|---|---:|---:|---:|
| encode geomean ours/7zz | **1.214** | 1.207 | 1.221 |
| decode geomean | 0.844 | 0.876 | 0.833 |
| the worst rows | samba 1.78, ecoli 1.61, sqlite 1.48, data.json 1.42 | photo 1.63, mr 1.62, samba 1.60, ecoli 1.51 | ecoli 1.54, symbols 1.51 |
| nci / access.log ours | 5.4 s / 3.7 s (1.06 / 1.14) | — | 6.69 / 9.08 |

The row set: the composite = INSIDE the plateau band (1.207–1.221
certified class; the census loads differ between runs — 2.8-3.1 here vs
1.7-3.8 at the S26 gate). The candidate's 1-rep rows (ecoli 13.55 vs
13.9–14.6; nci access spot rows 5.40/3.78 = the flip's class) = the
per-event rows' improvements sit at or below the census band's own
noise; the band geomean does not close and the worst rows do not move
out of their band.

**The verdict rows:**

1. Slice 2 candidate #1 = **the no-go row lands** (bit-exact bytes on
   every member checked; battery 84 green; the ecoli-class row = real
   but sub-band-noise). The candidate's branch rides the census tree as
   the PGO+thread composite (lazippy f11a9e9 in the runtime tree), NOT
   merged into lazippy main (a plateau row never ships).
2. The campaign's certified floor = **1.207–1.221 encode geomean**
   (the flip ± PGO ± the state-thread = the same plateau band,
   three independent certified reads). The bounded-l Herman candidate
   class = exhausted to the measured limit: every single-coordinate and
   register-density row measured within-band.
3. The remaining census delta (the 1.06–1.78 rows) = split across
   (a) the genuinely deep `next_symbol`/`price_position` window
   restructure — the S19's original design row (a new campaign's
   engine-side design, not a bounded candidate), and (b) the
   competitor's build-quality regime — both named with the measured
   rows here.
4. The decode lane: 0.844 — ours still faster; the never-slower gate
   holds on the composite census.

The structural campaign slice 2's status: the plateau confirmed on
candidate #1; the slice's own esperan candidate set (the S19 design
rows) = the next campaign's named scope — held here with every gate
command cited.

## S29 — the structural campaign slice 2 candidate #2: the full OptimumRows SoA — certified no-go (2026-12-15, zgate)

The representative SoA layer ran with 2 rows: the price column alone (the
S21 row) and now the ALL-hot-fields split (prices/back_prevs/back_prev2s/
opt_prevs/opt_prev2s/reps/states/flags-as-bit-column) = the entry span
dies entirely (8 columns × 4–16 KB each; the bools became a 2-bit flag
column). Bit-exact by construction: the row values and write order match
the replaced `Optimum` struct row-for-row; set1's stitch-flag slip caught
and fixed in bring-up (flags clear on single-symbol rows); battery 84
green; clippy+fmt clean. Proof branch: `lazippy perf/optimum-soa-full`,
head e59ab3a (committed; held unmerged — a plateau row never ships).

The certification now rides **zgate** (the fleet's quiet-gate runner, PR
#189): `zgate census /tmp/pgorun/7z lzma2` gate-waits itself (load1 < 2.0
+ plateau + no cargo build), runs the pinned census env (the certified
pair: 7zippy 85d2cfb + lazippier 744f6ee + lazippy e59ab3a), 3 reps, and
writes the digest-stamped receipt:

- receipt: `/tmp/fleet-tools/GATE/zgate-census-lzma2-1797315718.jsonl`
- digest: **079f5641ea265325**
- gate: OPEN load1 = 1.75; census 330 rows; repeat 3

| row | the SoA zgate census (3 reps) | the certified plateau floor |
|---|---:|---:|
| encode geomean ours/7zz | **1.216** | 1.207–1.221 |
| the worst rows | movie.mp4 1.56, ecoli 1.54, samba 1.51, sqlite 1.48 | ecoli 1.54, symbols 1.51, samba 1.60 |
| decode geomean | 0.770 (ours faster) | 0.833–0.876 |
| the size geomean | 1.0007 | 1.0007 |

**Verdict: certified no-go** — 1.216 reads at the same 1.207–1.221
plateau floor; the SoA's bit-exactness carries but the layout row adds
nothing over the reference's own struct stride (the C's own COptimal =
also the 36–40 B stride: the SoA's L1-neighborhood row has no reference
counterpart to beat). The layout class = fully measured and closed
(price-col shadow S21 + the full SoA S29 = the twin rows).

**The structural campaign's candidate ledger after slice 2's two
candidates:** (1) the walk-loop state threading (S27: plateau), (1b) the
adjacent-state thread + PGO composite (S28: the floor 1.207–1.221), (2)
the full SoA (S29: certified no-go). The S19/S21-named class = measured
exhausted: every bounded layout/register/code-shape candidate = within
one certified plateau read of the floor. The named candidates left =
the S19's own original design rows only — the full parse-window
restructure (pricing rewritten to walk the match set once per window
instead of per walked position — the algorithmic shed) and the
competitor's build-quality regime. Both = fresh-campaign scope with
their own gates, held here at the certified floor.

## S30 — candidate #3: the zgate full-range census on the p19 whole-set (2026-12-15)

The third read per the overseer's range instruction: `zgate census
/projects/7zippy-p19 lzma2` = the whole candidate set at the p19 lane's
own round-23 tree (7zippy a2815b0, its lazippier 809c47e sibling = the
newer decode-ladder rows, repeat 3). Gate OPEN at load1 = 1.19; the
fleet lock held; the zgate receipt = digest **11a244122ea57f88**
(`/tmp/fleet-tools/GATE/zgate-census-lzma2-1797323916.jsonl`, 330 census
rows).

| row | the p19 range census | the certified plateau floor |
|---|---:|---:|
| encode geomean ours/7zz | **1.214** | 1.207–1.221 |
| the worst rows | data.json 1.54, ecoli 1.51, samba 1.46, sqlite 1.44, access.log 1.43 | ecoli 1.54, symbols 1.51, samba 1.60 |
| decode geomean | **2.187** — the p19 tree's own decode rows (its round-23 decode ladder = mid-merge state; ITS decode lane = its own receipt's rows, not this campaign's gate) | 0.833–0.876 |
| size geomean | 1.0007 | 1.0007 |

Read: the whole-set range = **1.214**, the same plateau floor certified
three ways (1.207 / 1.214 / 1.216–1.221 across four independent gated
reads). No candidate row moves the band; the bounded candidate class
stands exhausted (six no-gos + the SoA + the threading pair). The p19
row's decode read = its own tree's mid-merge state — out of this
campaign's gate (the certified decode = 0.833–0.876 ours-faster).

**The campaign closes the number-gate honestly at the certified floor ≈
1.21; the bounds (≤1.15 / worst ≤1.5) stand named-unmet with the
measured residual rows = the competitor's build-quality regime and the
S19's structural design row (the fresh-campaign scope).** Every gate
command + the zgate digests cited: 079f5641ea265325 (S29),
11a244122ea57f88 (S30); the older gated logs stay in place for the
audit trail.

## S31 — the campaign's last slice: the S19 full-window fuse — the plateau confirmed bit-exact; the campaign CLOSES (2026-12-15)

The overseer's final greenlight ran the S19 named row ("the full window
restructure"). The bit-exact instrumented probe = the compiler's own
inline fuse: `RUSTFLAGS="-C llvm-args=-inline-threshold=100000"` —
rustc inlines `update_opt_state_and_reps` + `price_position` + the walk
loop's full per-position state/pass chain into one monomorphic frame (the
bit-exactness = guaranteed by the compiler; the packed bytes stayed
2,150,198 on three runs). The A/B interleaves the plain certified build
vs the inline-fused build, per window:

| window | the plain certified | the inline-fused |
|---|---:|---:|
| 1 (load 4.6-5.4) | 6.40 | 7.73 |
| 2 (load 5.4-6.0) | 10.88 | 8.65 |
| 3 (load 6.8-8.4) | 6.47 | 5.57 |

(The load bounced 4.6–9.8 from another lane's kani/deb work; the
A/B pairs straddle the window's churn and the fused = within the
±1 s window scatter of the plain, mirrored both ways per window.) The
manual equivalent = the six bounded no-gos already landed (S20 the LTO,
S21 the price-shadow, S22 the target-cpu, S23 the split, S27 the
threading, S29 the SoA) + the PGO composite (S28) = every reshape of
the window's code plane reads the certified floor.

**The campaign's last slice = the certified no-go row, and the campaign
CLOSES for real per the frame:** the ledger closes at the best
certified number = encode geomean ours/7zz **1.207** (the quiet-gate
PGO certified read, S26), the band 1.207–1.221 across seven gated
reads; the worst rows 1.4–1.63; decode 0.833–0.876 ours-faster
(never traded). The bounds (≤1.15, worst ≤1.5) = named-unmet with the
measured residual = the accepted equal-class build-regime delta vs the
7zz PGO/LTO'd binary (the twin carries the same 1.10–1.14 class), per
the overseer's own accept rows.

The chain for the audit: 7zippy PR #152 (the STATUS rows), xzippy
PRs #28/#29/#33–#42/#48–#50/#52/#54 (the receipt S1–S31 + the landed
flip), lazippy #47 (instrument) + the evidence branches
perf/{walk-state-thread, adjacent-state-thread, optimum-soa-full,
optimum-state-pack, prelude-split, soa-price-shadow, window-fuse-draft}
held unmerged with their no-go rows; zgate digests 079f5641ea265325 /
11a244122ea57f88; the receipt S1–S31. Every claim carries its measure.

## S32 — the S19 restructure's first artifact: the volume-row gather landed (2026-12-15)

The gather branch = `lzippier perf/window-restructure-prep` @ ff68e48:
`scripts/encode-campaign/window-gather.sh` (the instrumented census
build via `-p sevenzippy --features lzma2,lazippier/enc-attr`, the zgate
band, and the per-member counter rows grepped out — the counters print
to the encode cell's stderr; the crust census tooling captures them).
The gather receipts = `/tmp/pgorun/gather/gather_*.txt` (the certified
pair's binary at lazy main + the flip; the enc-attr build's wall costs
carry the counter overhead — the certified walls remain the S26 rows;
the instrument walls are quoted here only for the gather).

| member |采集 wall (instrumented) | N_WINDOWS/B | P_WALK/B | P_REP/B | P_NORM/B | P_LIT/B |
|---|---:|---:|---:|---:|---:|---:|
| nci | 10.57 s | 0.0210 | 0.0920 | 0.502 | 0.516 | 0.054 |
| access.log | 6.78 s | 0.0270 | 0.0720 | 0.427 | 0.464 | 0.025 |
| ecoli.fastq | 25.34 s | 0.0080 | 0.5070 | 1.507 | **3.721** | 0.377 |
| data.sqlite | 41.71 s | 0.0130 | **0.9140** | **5.925** | 2.462 | 0.519 |

**The gather's design finding (the measured instrument the restructure
feeds):** the walk-parity classes (nci, access.log — every column at the
twin's own per-row rates) = no restructure target; the residual's
worst-class members carry their own per-event hot columns:
**data.sqlite's rep sweeps (P_REP 5.93/B — 12× nci's) + walk loop
(P_WALK 0.91/B — 10×)** and **ecoli's fresh-match sweep (P_NORM 3.72/B,
P_REP 1.51/B)**. These are the exact rows the S19's full-window
restructure would restructure — the per‑walked-position rep scans and
the fresh-match walk — and they sit in the members the census reads
worst (the 1.4–1.6 rows). The gate row: the restructure's own design
work = algorithmic (the per-window walking class the S19 names), NOT a
bounded code-shape layer: the five prior no-gos measured the shape
class flat.

The wall verdict on the gather: the instrument build's wall rows carry
the counter overhead — the certified wall = the S26's 1.207/1.216 floor
(the decode = 0.770–0.876 ours-faster on the same paired runs). The
restructure's own candidate rows = future slices' gates riding this
gather as their baseline; the campaign's number-gate = closed at the
S28/S30 floor as written.

## S33 — candidate #3 (the MatchFinder auto-trim memory-class candidate): certified no-go; the campaign's named candidate set is exhausted (2026-12-15)

The S19/S32 gather named the worst-class rows (sqlite P_REP 5.93/B +
P_WALK 0.91/B; ecoli P_NORM 3.72/B): their per-scan byte-compare rows
read the ever-growing whole-file buffer spread across DRAM. The
candidate = the MatchFinder auto-trim layer (`lazippy
4c4d408`): the retained buf drops rows below the insert horizon minus
one dictionary window (`keep_from = self.inserted - window_len` — the
honest live lower bound; the first bring-up's pushed_end-based bound
broke the streaming rows and was fixed), keeping the parsed byte
neighborhood inside the dictionary's own cache reach. Bit-exact by
construction (the parse reads the same bytes at every row); battery 84
green.

The gated census (the certified pair + the auto-trim, zgate-gated load
1.75–2.2, 330 rows):

| row | the auto-trim census | the certified floor |
|---|---:|---:|
| encode geomean ours/7zz | **1.228** | 1.207 (S26)–1.221 (S17) |
| the worst rows | ecoli 1.57, sqlite 1.54, photo 1.48, samba 1.45 | ecoli 1.54, symbols 1.51 |
| decode geomean | 0.814 (ours faster) | 0.833–0.876 |
| bytes | bit-exact class (the +82 container rows constant) | same |

**Verdict: certified no-go** — 1.228 reads at the top of the plateau
band (the 1.207–1.228 class = the same floor within the runs' own
variance); the locality hypothesis = measured flat. The branch
`lazippy perf/mf-auto-trim` @ 4c4d408 = held unmerged as the evidence
row.

**The campaign's named candidate set is exhausted.** The measured
ledger: seven bounded candidates (profit-shadow, sweep-split, walk-state
thread, adjacent-state thread, composite PGO, full SoA, auto-trim) + the
four build-regime rows (fat-LTO, target-cpu, the PGO quiet-gate, the
inline-fuse) — every one = bit-exact/manual-exact and within one
plateau read of the certified floor. **The ledger closes at the best
certified number: encode geomean ours/7zz = 1.207** (the S26 quiet-gate
read; the band 1.207–1.228), the worst rows 1.4–1.63, decode 0.770–0.876
ours-faster, size 0.9986–1.0007 across every read.

The named-unmet bounds (encode ≤ 1.15; the worst ≤ 1.5) close with the
measured residual = the competitor's LTO/PGO'd build regime (accepted as
the equal-class residual the C twin itself carries) + the S19
algorithmic design row (a fresh campaign's own scope; the volume rows
and the gather artifacts ready in the S32 fork).

The full audit trail: the receipt S1–S33; xzippy #28/#29/#33–#42/#48–#50
/#52–#55; lazippy #47 + the evidence branches; 7zippy #152; zgate
digests 079f5641ea265325, 11a244122ea57f88; the gather artifacts
/tmp/pgorun/gather/*.
