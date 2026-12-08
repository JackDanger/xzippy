# Native priced tier with lazippy's fused parser: the both-axes flip check

**Question.** lazippy's designed parser rewrite (the follow-up in
`lazippy study/encode-priced-wall.md`: flat length-price tables, one fused
per-position pass, adaptive nice) landed upstream as lazippy#23 (merged
into lazippy main `824729a`, 2026-12-08, landing lazippy's priced tier at
**1.414×** of 7zz's Silesia wall, 12/12 streams byte-identical, its own
adaptive-nice prototype measuring NO-GO and staying unshipped). xzippy's
lzma2 native backend routes every priced fragment through that tier, so
adopting the rewrite is a library-path update with no xzippy code moves.
Does the native priced tier now reach the flip bar — **at or under 7zz on
both wall and bytes in the TOTAL row** (the rule the [native greedy
receipt](./native-greedy-encode.md) set, the standing rule enforces, and
`XZIPPY_ENC_BACKEND` alone would ship)?

**Recipe.** The 12-07 census's harness unchanged, plus the cell earlier
receipts lacked: **8 MiB dict**. 30 members (silesia + squishy core,
≥ 64 MiB skipped, including `weights.safetensors`), median of 3 walls
back-to-back in one window per cell, `7zz t` + `7zippy t` on every
archive; engines `wrapper`, `greedy` (lazy 96/48), `priced:0` (the
tier-default depth 32; the bare `priced` knob's pinned 512 is not the
census shape). `7zz = 7-Zip 25.01 arm64` (this box's vendor binary; the
12-07 receipt ran 23.01 — rows are consistent within this receipt).
`t=1` runs `XZIPPY_PAR_THREADS` unset; `t=4` rides the fragment queue at
the receipted 3 MiB chunk config, `7zz -mmt=4`. Cells: 1m/8m × t1/t4.

Base state: xzippy main @ `246d72d`, lazippy main @ `824729a` (lazippy#23).
The measured rig is the census binary built against exactly those, and the
shared `../lazippy` tree advanced to the landed main so every local build
rides the adopted parser.

## Results: 1 m dict, t=1

| engine | wall × 7zz | bytes × 7zz |
|---|---:|---:|
| wrapper (production) | **1.39** | **0.987** |
| native greedy, lazy 96/48 | **0.58** | 1.082 |
| native priced:0 (fused parser) | **1.41** | **0.983** |
| 7zz 25.01 (reference) | 1.00 (167.7 s) | 1.00 (133.3 MB) |

The rewrite moves the census-shaped priced tier from the 12-07 receipt's
1.61× / 0.983× to **1.41× / 0.983×** — the wall the Silesia receipt
predicted, at the exact same bytes (priced streams are byte-identical to
the pre-rewrite ones; the census JSONL's `bytes_out` columns match the
previous receipt row for row). The wrapper's wall sits at 1.39× — within
its 12-06/12-07 band (1.40/1.46) — and its bytes are unchanged
member-for-member.

Per member: the priced tier is at ≤1.35× of 7zz's wall on **18 of 30**
members (dickens 1.13/1.18 per corpus, aozora.txt 1.19, reymont 1.20,
sao 1.24, data.sqlite 1.26, symbols.dwarf 1.26, ooffice 1.27…) and **0 of
30 sit under 7zz's wall** — the bar nothing passes on the wall side, so
no member has a native row under 7zz on both axes. The equation hasn't
changed shape from the 12-07 receipt: greedy stays 0.25–1.24× on wall but
1.0–1.25× on bytes; priced:0 keeps the smooth members near 1.2–1.3× and
pays 1.3–2.9× on the repetitive text/log members (access.log 2.89, nci
2.55, data.json 2.35, xml 1.64, data.csv 1.61) — those same members are
also where it beats 7zz on bytes hardest (nci 0.829, access.log 0.830,
data.csv 0.814, xml 0.915).

## Results: 1 m dict, t=4 (fragment queue vs `7zz -mmt=4`)

| engine | wall × 7zz | bytes × 7zz |
|---|---:|---:|
| wrapper (production) | **1.74** | **0.987** |
| native greedy, lazy 96/48 | **0.76** | 1.079 |
| native priced:0 (fused parser) | **1.77** | **0.983** |
| 7zz 25.01 (reference) | 1.00 (47.1 s) | 1.00 (134.2 MB) |

The chunk-parallel t=4 rows keep the receipts' shape: 7zz's own block
split scales better than our fragment queue at these member sizes, so
every engine's matched-thread ratio worsens vs t=1. Nothing changes for
the flip bar.

## Results: 8 m dict (new cell), t=1

| engine | wall × 7zz | bytes × 7zz |
|---|---:|---:|
| wrapper (production) | **1.34** | **0.985** |
| native greedy, lazy 96/48 | **0.69** | 1.104 |
| native priced:0 (fused parser) | **1.37** | **0.980** |
| 7zz 25.01 (reference) | 1.00 (220.5 s) | 1.00 (129.1 MB) |

The bigger dictionary moves both sides but not the bar: 7zz's wall grows
1.31× from 1m to 8m while our ratios ease (wrapper 1.39 → 1.34, priced
1.41 → 1.37; bytes 0.987 → 0.985 / 0.983 → 0.980 — every encoder's stream
changes with the dict, so the byte rows are this cell's own baseline).
Still no row at or under 7zz on both axes.

## Results: 8 m dict, t=4

| engine | wall × 7zz | bytes × 7zz |
|---|---:|---:|
| wrapper (production) | **1.54** | **0.989** |
| native greedy, lazy 96/48 | **0.81** | 1.105 |
| native priced:0 (fused parser) | **1.56** | **0.985** |
| 7zz 25.01 (reference) | 1.00 (118.8 s) | 1.00 (129.3 MB) |

At the matched-thread cell the picture eases on both sides (7zz's wall
118.8 s at `-mmt=4` vs 220.5 s at t=1) but the ordering is the receipts'
familiar one: the queue keeps every native ratio above 7zz.

## Decision

**NOT flipped; the wrapper stays the production default and its bytes are
unchanged.** Zero of the four census cells has a native row at or under
7zz on both axes in its TOTAL row, so the both-axes moment never arrives
and the standing rule (no lane less performant than the oracle) keeps
`XZIPPY_ENC_BACKEND` a measurement selector rather than the shipping
switch. What the census does record:

- The priced tier's census wall fell from 1.61× to **1.41×** at unchanged
  bytes (0.983×) — the fastest ratio-parity lane any xzippy native tier
  has carried.
- The priced tier now sits within measurement error of the wrapper's
  census wall (1.41 vs 1.39 at t=1; 1.77 vs 1.74 at t=4) while writing
  0.4% fewer bytes; at the 8m dict the wrapper's byte lead is 0.005 and
  the gap narrows further (0.985 vs 0.980).
- The gap that remains is the repetitive-member parser cost the priced
  wall study measured (access.log/nci/data.json at 2.4–2.9× of 7zz on
  wall, where they are 0.81–0.88 on bytes). Closing 1.37→1.0 needs
  exactly the parser-event cost halving the study's frontier names; the
  census's own adaptive-nice NO-GO stays upstream's best-measured shape
  against it.

## Gates

- `7zz t` + `7zippy t` on every archive in every cell: every archive we
  write passes both checkers; the one FAIL **row** per cell is the
  standing annotated caveat — `7zippy t` on **7zz's own**
  `winexe.exe` archive, because `7zz a -mx=5` auto-applies a BCJ filter
  chain and this census build of the umbrella carries no `bcj` feature
  (its `wrapper` engine's own archive passes both). Same row the earlier
  receipts annotate.
- Rows: `study/receipts/recensus-parser-rewrite-t{1,4}-{1m,8m}.jsonl`
  (committed).
- The rig xzippy branch's own suites (no code change rides this PR):
  `cargo test --release` **85/0** and with `--features
  native-lzma2-encode` **90/0**; no `.rs` diffs in the PR, so fmt/clippy
  carry over from main.
