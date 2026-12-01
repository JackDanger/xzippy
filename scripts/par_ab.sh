#!/usr/bin/env bash
# par-encode A/B harness — perf/par-encode gate 3 (+ gate 1 census-size rows,
# gate 2 7zz interop + diff -r byte-verification, gate 5 decode-wall rows).
#
# On a QUIET box (check `ps ax | grep -E "cargo|make|7zz" | grep -v grep` first):
#
#   1. size rows (deterministic per engine config): 7zz vs 7zippy knob-off
#      vs knob-on, per bundle member and for the whole bundle;
#   2. encode wall rows: taskset -c 0-(t-1) per t in {1,4}, median of $RUNS
#      interleaved same-window runs per engine/knob pairing — ours knob-off
#      and knob-on with the knobs from src/encode/par.rs's documented
#      contract, 7zz at the census cell's exact matched settings
#      (-md=$DICT -mx=$LEVEL -mmt=$t);
#   3. decode parity rows: CRC `t` on each archive both ways, extract via
#      both engines, `diff -r` byte-verification against the bundle.
#
# Rows land in $OUT/rows.jsonl; the wall table prints on stdout. The 7zippy
# binary must be the release build of the par-encode-wired 7zippy clone.
set -u

DICT=${DICT:-1m}
LEVEL=${LEVEL:-5}
BUNDLE=${BUNDLE:-/tmp/7zippy-census-v11/work/multi-in}
ZZ=${ZZ:-/home/termag/termag/projects/7zippy/vendor/bin/7zz}
Z7ZIPPY=${Z7ZIPPY:-/tmp/h2-par-enc-7zippy/target/release/7zippy}
RUNS=${RUNS:-3}
OUT=${OUT:-/tmp/h2-par-encode/ab}
THREADS_LIST=${THREADS_LIST:-"1 4"}
PAR_CHUNK_ON=${PAR_CHUNK_ON:-4194304}   # knob-on fragment span override (bytes; census default)

mkdir -p "$OUT"
JSONL="$OUT/rows.jsonl"
: > "$JSONL"

ns() { local s e rc; s=$(date +%s%N); "$@" >/dev/null 2>&1; rc=$?; e=$(date +%s%N); printf '%s' $((e - s)); return $rc; }
bytes_of() { stat -c %s "$1" 2>/dev/null || echo 0; }
median() { printf '%s\n' "$@" | sort -n | awk '{a[NR]=$1} END{print (NR%2)?a[(NR+1)/2]:int((a[NR/2]+a[NR/2+1])/2)}'; }

# Deterministic member list (the census fan-out cell's smallest-tier shape).
mapfile -t FILES < <(find "$BUNDLE" -maxdepth 1 -type f | LC_ALL=C sort)
total_in=0
for f in "${FILES[@]}"; do total_in=$((total_in + $(bytes_of "$f"))); done
echo "[bundle] ${#FILES[@]} files, ${total_in}B in; dict=$DICT level=$LEVEL runs=$RUNS threads=$THREADS_LIST"

# Ours archives the member FILES one folder each (the census fan-out cell's
# `"$MULTI_IN"/*` shape); 7zz archives the directory at the census's own
# `-md $DICT -mmt t -mx level` form.
enc_off()  { rm -f "$1"; env -u XZIPPY_PAR_THREADS -u XZIPPY_PAR_CHUNK "$Z7ZIPPY" a -mlzma2:$DICT "$1" "$BUNDLE"/* >/dev/null; }
enc_on()   { rm -f "$1"; env XZIPPY_PAR_THREADS=4 XZIPPY_PAR_CHUNK=$PAR_CHUNK_ON "$Z7ZIPPY" a -mlzma2:$DICT "$1" "$BUNDLE"/* >/dev/null; }
enc_7zz()  { rm -f "$1"; "$ZZ" a -t7z -m0=lzma2 -md=$DICT -mmt=$2 -mx=$LEVEL "$1" "$BUNDLE" >/dev/null; }

# ── 1. bundle size row + per-member size rows (deterministic; one shot) ──────
echo "── per-member size rows (bytes; ratio_off vs 7zz, splice_delta on vs off) ──"
us_sum=0; z_sum=0
for f in "${FILES[@]}"; do
    name=$(basename "$f"); sz_in=$(bytes_of "$f")
    rm -f "$OUT/a.off.7z" "$OUT/a.on.7z" "$OUT/a.7zz.7z"
    env -u XZIPPY_PAR_THREADS -u XZIPPY_PAR_CHUNK "$Z7ZIPPY" a -mlzma2:$DICT "$OUT/a.off.7z" "$f" >/dev/null
    env XZIPPY_PAR_THREADS=4 XZIPPY_PAR_CHUNK=$PAR_CHUNK_ON "$Z7ZIPPY" a -mlzma2:$DICT "$OUT/a.on.7z" "$f" >/dev/null
    "$ZZ" a -t7z -m0=lzma2 -md=$DICT -mmt=1 -mx=$LEVEL "$OUT/a.7zz.7z" "$f" >/dev/null
    b_off=$(bytes_of "$OUT/a.off.7z"); b_on=$(bytes_of "$OUT/a.on.7z"); b_z=$(bytes_of "$OUT/a.7zz.7z")
    r_off=$(awk "BEGIN{printf \"%.4f\", $b_off / ($b_z > 0 ? $b_z : 1)}")
    delta=$(awk "BEGIN{printf \"%.4f\", $b_on / ($b_off > 0 ? $b_off : 1)}")
    us_sum=$((us_sum + b_off)); z_sum=$((z_sum + b_z))
    echo "  [size] $name in=$sz_in 7zz=$b_z us_off=$b_off us_on=$b_on ratio_off=$r_off splice_delta=$delta"
    printf '{"kind":"size_us","corpus":"%s","level":%s,"bytes_in":%s,"bytes_7zz":%s,"bytes_us_off":%s,"bytes_us_on":%s,"ratio_off":%s,"splice_delta":%s}\n' \
        "$name" "$LEVEL" "$sz_in" "$b_z" "$b_off" "$b_on" "$r_off" "$delta" >> "$JSONL"
done
z_ratio_overall=$(awk "BEGIN{printf \"%.4f\", $us_sum / ($z_sum > 0 ? $z_sum : 1)}")
echo "  [size] BUNDLE in=$total_in 7zz=$z_sum us_off=$us_sum overall_ratio_off=$z_ratio_overall"
printf '{"kind":"size_bundle","bytes_in":%s,"bytes_7zz":%s,"bytes_us_off":%s,"overall_ratio_off":%s}\n' \
    "$total_in" "$z_sum" "$us_sum" "$z_ratio_overall" >> "$JSONL"

# ── 2. encode wall rows: median-of-$RUNS, off/on interleaved per CPU count ───
echo "── encode wall rows (median of $RUNS interleaved runs) ──"
rm -f "$OUT/w.off.7z" "$OUT/w.on.7z" "$OUT/w.7zz.7z"
for t in $THREADS_LIST; do
    mask="0-$((t-1))"; off_w=(); on_w=(); z_w=()
    for i in $(seq 1 "$RUNS"); do
        o=$(ns taskset -c "$mask" env -u XZIPPY_PAR_THREADS -u XZIPPY_PAR_CHUNK "$Z7ZIPPY" a -mlzma2:$DICT "$OUT/w.off.7z" "$BUNDLE"/*)
        st=ok; [ "$o" != "" ] || st=ENCFAIL
        off_w+=("$o")
        printf '{"kind":"wall_us_off","cpus":%s,"run":%s,"ns":%s,"status":"%s"}\n' "$t" "$i" "$o" "$st" >> "$JSONL"
        n=$(ns env XZIPPY_PAR_THREADS=4 XZIPPY_PAR_CHUNK=$PAR_CHUNK_ON taskset -c "$mask" "$Z7ZIPPY" a -mlzma2:$DICT "$OUT/w.on.7z" "$BUNDLE"/*)
        st=ok; [ "$n" != "" ] || st=ENCFAIL
        on_w+=("$n")
        printf '{"kind":"wall_us_on","cpus":%s,"run":%s,"ns":%s,"status":"%s"}\n' "$t" "$i" "$n" "$st" >> "$JSONL"
        z=$(ns taskset -c "$mask" "$ZZ" a -t7z -m0=lzma2 -md=$DICT -mmt=$t -mx=$LEVEL "$OUT/w.7zz.7z" "$BUNDLE")
        st=ok; [ "$z" != "" ] || st=ENCFAIL
        z_w+=("$z")
        printf '{"kind":"wall_7zz","cpus":%s,"run":%s,"ns":%s,"status":"%s"}\n' "$t" "$i" "$z" "$st" >> "$JSONL"
    done
    m_off=$(median "${off_w[@]}"); m_on=$(median "${on_w[@]}"); m_z=$(median "${z_w[@]}")
    gain=$(awk "BEGIN{printf \"%.4f\", 1 - $m_on/$m_off}")
    echo "  [t=$t] medians (ms): 7zz=$(awk "BEGIN{print $m_z/1000000}") us_off=$(awk "BEGIN{print $m_off/1000000}") us_on=$(awk "BEGIN{print $m_on/1000000}") | knob-on vs knob-off gain: $gain"
    printf '{"kind":"wall_medians","cpus":%s,"ns_7zz":%s,"ns_us_off":%s,"ns_us_on":%s,"on_vs_off_gain":%s}\n' \
        "$t" "$m_z" "$m_off" "$m_on" "$gain" >> "$JSONL"
done

# ── 3. decode parity rows (CRC t both ways + extract + diff -r) ───────────────
echo "── decode parity rows ──"
for pair in "w.off.7z knob-off" "w.on.7z knob-on" "w.7zz.7z sevenzz"; do
    set -- $pair; name=$1; eng=$2; arch="$OUT/$name"
    tus=$(ns taskset -c 0-3 "$Z7ZIPPY" t "$arch") && st_tus=ok || st_tus=FAIL
    tz7=$(ns taskset -c 0-3 "$ZZ" t "$arch") && st_tz7=ok || st_tz7=FAIL
    rm -rf "$OUT/x.us.$eng" "$OUT/x.zz.$eng"
    taskset -c 0-3 "$Z7ZIPPY" x -o"$OUT/x.us.$eng" "$arch" >/dev/null 2>&1 && st_x_us=ok || st_x_us=FAIL
    taskset -c 0-3 "$ZZ" x -o"$OUT/x.zz.$eng" "$arch" >/dev/null 2>&1 && st_x_zz=ok || st_x_zz=FAIL
    d_bundles="n/a"
    [ -d "$OUT/x.us.$eng" ] && d_bundles=$(LC_ALL=C diff -r "$OUT/x.us.$eng" "$BUNDLE" >/dev/null 2>&1 && echo identical || echo MISMATCH)
    echo "  [decode] $eng: t(us)=$st_tus ${tus}ns t(7zz)=$st_tz7 ${tz7}ns x(us)=$st_x_us x(7zz)=$st_x_zz ours-extract-vs-bundle=$d_bundles"
    printf '{"kind":"decode_parity","archive":"%s","ns_us_t":%s,"us_t_status":"%s","ns_7zz_t":%s,"7zz_t_status":"%s","x_us_status":"%s","x_7zz_status":"%s","x_us_vs_bundle":"%s"}\n' \
        "$name" "$tus" "$st_tus" "$tz7" "$st_tz7" "$st_x_us" "$st_x_zz" "$d_bundles" >> "$JSONL"
done

echo "rows -> $JSONL"
