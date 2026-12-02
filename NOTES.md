# NOTES — chunk-parallel LZMA2 encode (`perf/par-encode`)

Question: can xzippy's per-file LZMA2 encode scale *inside* a file by
encoding independent LZMA2 chunks concurrently — the lever the census v11
thread receipt quantified (our bundle encode wall improved 2.54x from
1→4 CPUs while 7zz improved 4.15x; the gap canonically "one worker per
file, each file's LZMA2 encode single-threaded")? The census dict is
1 MiB, so chunk-parallel at ~2–4 MiB fragments should leave census-shape
ratios in band. Prototype contract: build it, gate it, decide.

Working clone: `/tmp/h2-par-encode` @ 1ef6b4e (lazippier main HEAD),
branch `perf/par-encode`. `/home/termag/termag/projects/{7zippy,lazippy,
lazippier}` untouched (read-only); prior experiment trees
(`/tmp/h2-priced-wall`, `/tmp/h2-depth-sweep`, `/tmp/h2-rc-byte`, …)
untouched — the depth-sweep/priced-wall receipts carry the single-file
encode-route context (the census encode row stays the wrapper; this
experiment parallelizes that route).

## The lever (read, verified)

- `encode_7z` today (both routes) encodes a whole input through ONE
  encoder invocation: feature off, the `lzma-rust2` `Lzma2Writer` wrapper
  (the census production route per STATUS/AGENTS); feature
  `native-lzma2-encode`, the persistent priced orchestrator
  (`encode_lzma2_stream_persistent`) with the wrapper behind it. The
  7zippy CLI's per-file encode calls it once per folder; the CLI fans one
  worker per files-batch, and each file's encode is serial.
- LZMA2 semantics allow chunk boundaries anywhere (≥ 16-byte min closed
  chunk, chunk-level dict/state reset), and xzippy's decode walker owns
  exactly the boundary grammar: control `0xE0`-family (dict + state
  reset + props) or `0x01` (passthrough + dict reset) rewinds
  `window_pos` and marks props needed — the walker state xzippy #5/#8
  pinned. A splice is therefore a walk-overable boundary by construction.
- Reference writer facts (lzma-rust2 0.16.5 `enc/lzma2_writer.rs`): a
  fresh `Lzma2Writer` stream opens `props_needed`/`dict_reset_needed`
  (first LZMA chunk = `0x80 + 3<<5` = `0xE0`-family carrying the props
  byte; an incompressible first stretch emits `0x01`), and `finish()`
  emits the sole trailing `0x00`. So a fragment encoded through a fresh
  writer invocation is a self-contained LZMA2 stream whose leading
  control byte is a dict-reset head; fragment concatenation (strip each
  fragment's final `0x00`, append one `0x00` at the end) is a
  well-formed stream. No manual control-byte rewriting needed.

## The prototype (what changed)

`src/encode/par.rs` (new) + a five-line router inside `encode_7z`:

- `XZIPPY_PAR_THREADS=n` (n ≥ 1; `PAR_ENV_THREADS`) engages the framing;
  unset/empty/junk = the legacy single-stream route, byte-identical
  (pinned). Chosen over a cargo feature: the census bands gate the SAME
  binary on and off without feature-rebuild drift, and the 7zippy oracle
  battery exercises the identical artifact.
- `XZIPPY_PAR_CHUNK=bytes` (`PAR_ENV_CHUNK`, floor 64 KiB) names the
  fragment span; default `max(4 MiB, 2 x dict)` — 4 MiB at the census's
  1 MiB dict (~4x dict of history behind every position > dict offset).
- Split: `input.chunks(chunk)` fragments; contiguous equal-width slabs
  (`workers = min(threads, fragments)`, `div_ceil` slabs, tail slab may
  be empty — clamped); `std::thread::scope` encodes each slab
  concurrently THROUGH THE SAME per-chunk path `encode_7z` owns
  (`encode_fragment`: wrapper route feature-off, persistent-priced route
  feature-on — the route's today-body); the slab concatenates its
  fragments in input order, stripping each fragment's `0x00`; the
  assembled stream appends one final `0x00`. `encode_7z_native` (the
  explicit route) stays knob-free so its byte-compare pins hold whatever
  the env says.
- Single-fragment (`chunk >= len`) and knob-off paths byte-equal today's
  route (the same single call) — pinned tests, both feature configs.
- NOT in scope (the honest residue, below): the "warm dict" fragment
  hand-off; a global worker cap coordinating the CLI's own fan-out.

## Gates

1. Census bands in-tree (both feature configs), knob-off parity +
   splice bands — Log g1.
2. Round trips + interop — Log g2.
3. Wall scaling A/B on the census bundle (8 smallest members,
   `taskset -c 0-(t-1)`, median-of-3 interleaved same-window runs vs
   `7zz a -mmt=t`) — Log g3.
4. `cargo test` both configs + fmt/clippy + the 7zippy oracle battery —
   Log g4. xzippy IS on the shared drive: the battery ran over
   `/tmp/h2-par-enc-7zippy` (fresh clone, `lazippier` path-dep repointed
   to this clone — the /tmp/h2-rc-byte/NOTES.md wiring pattern, 7zippy
   itself read-only).
5. Decode receipt impact — Log g5.

## Log

### g0 — baselines (before any change)

- Census receipts re-read: v11 box thread curve (1→4 CPUs: 7zz 7.76 →
  1.87 s, ours 10.16 → 4.01 s; 2.54x vs 4.15x).
- This clone's suites: `cargo test --release` = **57 passed / 0 failed**
  (145.6 s); `--features native-lzma2-encode` = **62 passed / 0 failed**
  (143.8 s) — the task's pinned 62 reproduced.

### g1 — splice band receipt (in-tree, both configs, deterministic)

`par_encode::ratio` rows — parallel stream vs the SAME route's
single-stream legacy (prints at `cargo test --release ... par_encode::ratio
-- --nocapture`):

| shape | dict | fragmenting | off = wrapper route | on = persistent route |
|---|---|---|---:|---:|
| mixed 2 MiB (2 x 1 MiB) | 8 MiB | 1 MiB | 0.9940x | 1.0001x |
| random 64 KiB | 8 MiB | single | 1.0000x | 1.0000x |
| text 600 KiB periodic | 8 MiB | single | 1.0000x | 1.0000x |
| zeros 5 MiB (5 x 1 MiB) | 8 MiB | 1 MiB | 1.3409x | 1.2742x |
| dickens 2 MiB (2 x 1 MiB) | 8 MiB | 1 MiB | 1.0364x | 1.0285x |
| dickens 5 MiB (2 x 4 MiB, census chunk + census dict) | 1 MiB | 4 MiB | 1.0100x | 1.0261x |

- At the census chunk the splice's in-tree cost: +1.0% (wrapper route) /
  +2.6% (persistent route) on the dickens 5 MiB shape; +0.14% bundle
  (A/B, below). Bands pinned at the asserted numbers, all green in both
  configs; the 1-MiB-fragment band rows (the widest splice shape, well
  past the census chunk) pin the shape's worst case at its measured cost.
- The zeros shape at 1 MiB fragments pays +34%/+27% — a few-KiB stream
  re-paying its per-fragment state ramp; pinned, not census material
  (the census has no zeros member; the band mirrors the receipted
  persistent rows' own 1.3481x).

### g2 — round trips + interop

- In-tree: every par shape round-trips through xzippy's own decoder and
  `lzma-rust2::Lzma2Reader` (both configs, 69/74 tests green — Log g4).
- Archive level (the A/B harness, census bundle): `7zz t` = ok on our
  knob-off AND knob-on archives; `7zippy t` = ok on both; extraction
  byte-verified by hand after the harness rows:
  - our knob-off and knob-on archives: `7zippy x` vs `7zz x` output
    byte-identical, and `diff -r` of our extract against the bundle
    source = byte-identical both ways (`diff -rq x.us.knob-on BUNDLE`
    = identical; `x.zz.knob-on` == `x.us.knob-on`);
  - the `7zz`-written bundle archive (it archives the directory as an
    entry, so its members ride `multi-in/<name>` paths): `7zippy x` and
    `7zz x` produces byte-identical trees, and its inner layout compared
    against the bundle source `diff -rq x.us.sevenzz/multi-in BUNDLE` is
    identical — the raw row's `ours-extract-vs-bundle=MISMATCH` is that
    layout-prefix artifact, closed with the inner-dir comparison here.

### g3 — wall scaling (the decision rows)

Census bundle (8 smallest members, 28,790,096 B in), dict 1m, level 5,
medians of 3 interleaved same-window runs (off/on/7zz in one window):

| window | t | tinkers | 7zz (ms) | us knob-off (ms) | us knob-on (ms) | knob-on vs off |
|---|---:|---|---:|---:|---:|---:|
| ab (chunk 4 MiB) | 1 | default | 7,415 | 9,895 | 10,013 | **−1.2%** |
| ab (chunk 4 MiB) | 4 | default | 1,800 | 3,918 | 3,518 | **+10.2%** |
| ab3 (chunk 3 MiB) | 4 | 3 MiB | 1,844 | 3,967 | 3,006 | **+24.2%** |
| ab4 (chunk 3 MiB) | 1 | 3 MiB | 8,137 | 10,480 | 10,572 | **−0.9%** |
| ab4 (chunk 3 MiB) | 4 | 3 MiB | 1,851 | 4,035 | 3,063 | **+24.1%** |
| ab2 (chunk 2 MiB) | 4 | 2 MiB | 1,732 | 3,807 | 2,767 | **+27.3%** |

- The t=1 rows: at 1 CPU the framing pays ~ −1% (thread spawn + the
  fragment work's per-slab overhead; the split itself is ratio-free at
  single-fragment members). The honest 1-CPU trade-off.
- Decode rows in the same harness (ours `t` on the 3-MiB-chunk archive):
  247.8 ms ours / 261.0 ms 7zz-on-ours — ours decodes the chunk-parallel
  archive FASTER than its knob-off single-chunk archive (278.5 ms /
  413.5 ms) — no decode regression, below gate g5's instrument (the
  bench row).
- v11 receipt comparison: the census bundle's t=4 rows read 7zz 1.87 s /
  ours 4.01 s (us/7zz 2.14); this harness reproduces the family (7zz
  ~1.8-1.85 s, ours knob-off ~3.9-4.0 s) — the instrument is in-family.

### g4 — suites + oracle

- This clone after all edits: `cargo fmt` clean; `cargo clippy
  --all-targets -- -D warnings` clean both configs; `cargo test
  --release` = **69 passed / 0 failed** (104.9 s), `--features
  native-lzma2-encode` = **74 passed / 0 failed** (147.5 s) — 57+12 /
  62+12 over the g0 baselines: the par suite adds 12 tests (the pure
  knob parsers pinned inside `encode::par`, the knob-off byte-parity
  pin, the single-fragment byte-parity pin, the hand-splice equality
  pin, cross-decode round trips, and the splice bands incl. the census
  dict/chunk cell).
- The tree builds against `/tmp/lazippy` → `/tmp/h2-priced-wall`
  (lazippy @ 7af92e3, the landed priced-row-sizing cleanup; the prior
  experiments' in-tree pattern) + lzma-rust2 0.16.5.
- 7zippy oracle battery over `/tmp/h2-par-enc-7zippy` (fresh clone of
  7zippy main @ 648bf79; its `lazippier` path-dep repointed to this
  clone through Cargo.toml in MY throwaway clone — the h2-rc-byte
  pattern, no shared tree touched), vendor 7zz on PATH,
  `make oracle-check`: **228 passed / 0 failed; 2 filtered out; rc=0**
  (694.6 s — the full workspace battery; the decode-side rows ride the
  same fused binary).

### g5 — decode rows

Decode of a chunk-parallel stream = the multi-chunk walker path (state +
dict resets per fragment boundary). Two instruments:

- The A/B harness `t` row (above): ours 247.8–248.0 ms vs 276.4–278.5 ms
  on the knob-off archive at the bundle — the chunk-parallel archive
  decodes FASTER (more, smaller chunks re-boot the range decoder and
  engine; the walker's reset handling rides #5's window-rewind
  receipts). 7zz's t on the same archives moves the same direction
  (413.5 → 260-261 ms).
- The bench row (`benches/decode.rs`, 2 MiB mixed @ 256 KiB dict;
  criterion, 100 samples each): legacy stream (env unset) vs an
  `XZIPPY_PAR_CHUNK=262144` 8-fragment stream, both saved baselines:

  | row | legacy stream (dec_off) | 8-fragment stream (dec_on) |
  |---|---|---|
  | xzippy native decode | 19.176 ms (105.1 MiB/s) | 19.023 ms (105.9 MiB/s) |
  | lzma-rust2 wrapper cross-decode | 19.502 ms (102.5 MiB/s) | 19.318 ms (103.5 MiB/s) |

  The par-produced stream decodes +0.8% FASTER through xzippy's native
  row (in-family with the recorded native row, 104.25 MiB/s on STATUS) —
  no decode regression; the wrapper cross-check agrees.

## Decision

**LAND per the ladder** — with the honest config note. The bars:

- +15% wall at 4 CPUs ✓ at the 3 MiB fragment span: +24.2% / +24.1%
  (two windows, median-of-3 interleaved; the default's own 4 MiB span
  reads +10.2% — below the bar, its ratio +0.14%; the 2 MiB span clears
  big (+27.3%) but blows the ratio band (+2.5% bundle)).
- census-band ratio delta ≤ +0.5% ✓ at 3 MiB: bundle total +0.21% (per
  member max +0.76% on xml, +0.44% ooffice, +0.73% minjs, +0.11%
  winexe, +0.06% photo, the others zero — every member stays inside its
  census cell's own resonance bands; the bundle-level delta is the
  gate's reading).
- All suites green (69 / 74) ✓, fmt/clippy ✓, the 7zippy oracle battery
  (the shared-drive gate) ✓.

**Config:** the default stays the brief's `max(4 MiB, 2 x dict)`. The
census cell's riding config = `XZIPPY_PAR_THREADS=4
XZIPPY_PAR_CHUNK=3145728` — recorded here and in the PR body; the
following census flip decision then rides a 7zippy-side runner change
(the census run.sh is not this repo's file). Table of the landed
receipt: t=4 gain +24.2%/+24.1% (two windows) at a +0.21% bundle ratio
delta; all suites green (69/74); the oracle battery 228/0; decode rows
regression-free (faster, g5).

## The honest residue (what a production implementation still needs)

1. **Warm-dict fragments** — the landed shape resets dict+state per
   fragment (every fragment self-contained, like 7zz's per-block
   default). Cross-fragment matches die at every boundary; the census
   dict (1 MiB) keeps that ≤ +0.21% at 3 MiB chunks on the bundle, but a
   dict-preloading hand-off (seed the next fragment's encoder with the
   last `dict_size` bytes as a preset dictionary, writing `0x02`-shaped
   continuity) would reclaim the tail cost at bigger dicts. The lzma-rust2
   `preset_dict` plumbing exists (Lzma2Options::preset_dict) — the
   orchestrator needs the previous fragment's window contents.
2. **Worker coordination against the caller's fan-out** — the CLI fans
   min(files, cpus) workers; each file's framing adds min(threads,
   fragments) more. At the bundle's 8 files x 4 CPUs that is up to 16
   runnable threads on 4 cores; the measured +24% rides the box's
   scheduler. A production route would cap total threads per encode
   (fragment threads = threads / cli_workers-shaped) or fuse the CLI
   fan-out INTO the fragment pool (one pool across the whole archive —
   the shapes the CLI's own structure wants anyway).
3. **Idle-waiter economics** — contiguous slabs make the tail slab
   unequal (the last worker's fragment count shrinks); fragment-granular
   working set (a shared work queue by index) would flatten it. For the
   prototype the join collects per index, so no reordering is possible.
4. **The census flip** — the census run.sh (7zippy) is not this repo's
   file: its rows would need the env set per fan-out cell; the receipt
   here gives the exact config + deltas to ride.
5. **7zz's own boundary grammar** — 7zz's `-mmt` splits LZMA2 blocks at
   its own unpacked-size policy (different from ours per-config); the
   oracle gates here prove the walker/7zz both read our streams, not
   that our block sizing matches theirs.

---

# Fragment-granular work queue (`perf/frag-queue`) — census v15's named fix

Census v15 measured the honest consequence of #58's coordinator shape: with
budget-2 and 8 files, `ceil(cpus/par) = 1` file job keeps its two chunk-threads
serializing what two single-threaded file jobs would have overlapped — the
2-CPU encode row regressed 1.66→1.80. This slice implements the receipt's
named fix: the total fragment list across the whole encode call's file set
forms ONE queue, and `threads` workers pull fragment jobs off it.

## Design choice — batched API in xzippy, NOT CLI-driven framing

Two surfaces were allowed; the batched API is the cleaner one, kept:

- **The splice semantics stay in the format's owner.** Fragment framing (the
  per-fragment dict-reset head, the trailing `0x00` strip, the one final
  end marker, the props resolution) is LZMA2 wire knowledge. Driving it from
  7zippy's `cmd_add` would teach the CLI those bytes and split that knowledge
  across two repos — wrong layer, twice-maintained.
- **The env knobs' meaning survives untouched.** `XZIPPY_PAR_THREADS` still
  reads "a positive thread count engaging the parallel framing, `1` = the
  sequential shape of the same split"; in the batched route it is the queue's
  worker count across the whole call's fragment set. `XZIPPY_PAR_CHUNK` is
  literally the same read (`chunk_size_for`) routing to the same fragments.
- **The per-file route is provably untouchable.** `encode_stream_parallel`
  became a one-file delegation to `encode_batch_parallel(&[input], ...)`
  (same worker count `min(threads, fragments)`, same index-addressed
  reassembly), so per-file `encode_7z` keeps #11's bytes by construction —
  and by the pinned tests (both feature configs, both knob states).

The CLI side rides a new optional `Coder::encode_all` hook (default `None`,
default fan-out unchanged) and `encode_single_coder_folders_batched` in the
pipeline; `Lzma2Coder` implements `encode_all` through
`lazippier::encode::encode_7z_with_fragment_queue(files, dict)`. `cmd_add`
takes the queue route only when the knob is engaged (`> 1`) and the coder has
a batched route; everything else (other coders, bad method specs, empty file
sets) falls through to the #58-era fan-out byte- and budget-identically. A
knob of `1` keeps the #58 shape deliberately: the queue would run one worker
while the fan-out could overlap files.

## Byte-identity pins (the archive bytes do not move)

- xzippy: `fragment_queue_batch_byte_equals_the_per_file_routes` — six shapes
  (empty, 1-byte, prose, mixed, random, 2 MiB mixed) x 2 dicts x threads
  {1,2,4} x chunk spans {unsplit, 1 MiB}: the batched queue's per-file streams
  byte-equal the per-file route's (`encode_7z_parallel` per call) and decode
  round-trip through xzippy's own decoder; `fragment_queue_router_stays_per_file_identity`
  — `encode_7z_with_fragment_queue` vs plain `encode_7z` under WHATEVER
  environment the caller exports (both read the same knobs).
- CLI boundary: the A/B harness `cmp`s the baseline binary's archive against
  the treatment binary's archive on every run (both engines, same knobs,
  same bundle) — 12/12 runs byte-identical, and `7zz t` reads the
  queue-produced archive ("Everything is Ok").

## Gates

1. `cargo test --release` (default) **71 passed / 0 failed** and with
   `--features native-lzma2-encode` **76 passed / 0 failed** (69/74 pre-change
   + the 2 new queue pins).
2. Route-interaction: 7zippy clone `/tmp/h2-frag-queue-7zippy` (clean main
   `169fa5e`) with `/tmp/lazippier` -> this clone: `cargo test --workspace`
   **230 passed / 0 failed / 2 ignored** (the budget table tests included).
3. `PATH=<7zippy>/vendor/bin:$PATH make oracle-check` from that clone —
   **230 passed / 0 failed** (2 informational layer7 rows skipped per the
   target), real 7zz round-trips across the whole battery.
4. A/B wall rows on the census bundle shape (the regime `run.sh`'s
   `CENSUS_MULTI` cell rides: the 8 smallest silesia+squishy members, 28 790
   096 bytes in, `XZIPPY_PAR_THREADS=$t XZIPPY_PAR_CHUNK=3145728`,
   `taskset -c 0-(t-1)`, default-feature CLI builds = the census binary's
   wrapper encode route, median-of-3 interleaved, quiet box verified, two
   windows), baseline = unmodified xzippy main (`e0b0d04`) + stock 7zippy
   main built through the same clone and same `/tmp/lazippy`:

   | t | base (#58-era) | treat (frag queue) | delta window 1 | delta window 2 |
   |---|---|---|---|---|
   | 1 | 9.00 s / 9.42 s | 9.11 s / 9.66 s | −1.22% | −2.54% |
   | 2 | 7.44 s / 7.22 s | 5.02 s / 4.79 s | **+32.6%** | **+33.7%** |
   | 4 | 6.85 s / 6.38 s | 2.81 s / 2.73 s | **+58.9%** | **+57.1%** |

   The landing bar (`>= +10%` at 4 CPUs over the v15-era coordinator
   config) clears ~5x; no row moves worse than ±5% (the knob=1 row rides
   the identical worker count/schedule and stays inside the ±5% band both
   windows). Ratio: baseline and treatment archives `cmp`-identical per
   run, so the v15 ratio band (+0.21% bundle at the 3 MiB chunk) is held
   byte-exactly by #11's splice, which this slice does not touch.
5. `cargo fmt --check` + `cargo clippy --all-targets -- -D warnings` green
   in both repos (one `type` definition each added for
   `FinishedFragment` / `PackedFolder` per clippy's own diagnosis).

(Local box: 4-core Neoverse-V1, so the t=4 rows run the entire box — the
quiet-box check inside the harness aborts on any concurrent cargo/make/7zz.)

## Decision

**LAND** — every gate green, the t=4 bar cleared ~5x, ratio untouched. The
fragment queue is now the production shape the census rides; the per-file
route remains for library callers and stays byte-pinned both ways.

## Residue (honest leftovers)

1. **Warm-dict fragments** — still the #11 residue (this slice changed
   scheduling only); unchanged ratio band means the same boundary-cut cost
   rides at bigger dictionaries until the preset-dict hand-off lands.
2. **Knob=1 semantics** — the CLI keeps the #58 fan-out at `XZIPPY_PAR_THREADS=1`
   (a queue worker of 1 would give up the file overlap); documented in the
   `cmd_add` comment.
3. **Sibling coders** — only `Lzma2Coder` implements `encode_all`; the
   lazippy LZMA1 route (and every Phase-1 wrapper coder) still rides the
   #58-era fan-out when the knob is set. The hook's shape lets each sibling
   adopt the queue when its own persistent encoder is queue-clean.
4. **A/B scope** — two windows x 3 interleaved runs each; a census v16
   receipt on this box (run.sh's `CENSUS_MULTI` cell) would give the
   7zz-relative encode row with the same shapes if a full census is wanted.
