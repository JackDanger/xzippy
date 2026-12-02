#!/usr/bin/env bash
# warm-dict A/B + interop harness — perf/warm-dict-fragments.
#
# Bundle: /tmp/h2-warm-dict-work/multi-in (the v15 receipt's 8 smallest
# silesia+squishy members, 28,790,096 B). 7zippy CLI = the release build of
# the 7zippy clone whose lazippier path-dep rides the patched xzippy clone.
#
# Wires:
#   off  = knobs unset            (single-stream route, the census shape)
#   cold = THREADS=4 CHUNK=3 MiB   (the #11 chunk-parallel splice)
#   warm = cold + WARM=1           (the warm-dict fragment hand-off)
#
# Rows: (1) bundle size rows per wire incl. 7zz at matched settings;
#       (2) encode wall medians (3 interleaved same-window runs, taskset);
#       (3) decode interop: 7zz t/x + ours t/x on the warm archive (the
#           seed extends past what a cold walker knows — 7zz must decode
#           the continuity heads), CRC + extract + recursive cmp.
set -u

BUNDLE=${BUNDLE:-/tmp/h2-warm-dict-work/multi-in}
DICT=${DICT:-1m}
LEVEL=${LEVEL:-5}
ZZ=${ZZ:-/home/termag/termag/projects/7zippy/vendor/bin/7zz}
Z7ZIPPY=${Z7ZIPPY:-/tmp/h2-warm-dict-7zippy/target/release/7zippy}
RUNS=${RUNS:-3}
OUT=${OUT:-/tmp/h2-warm-dict-work/ab}
CHUNK=${CHUNK:-3145728}
THREADS_LIST=${THREADS_LIST:-"1 4"}

mkdir -p "$OUT"
ns() { local s e rc; s=$(date +%s%N); "$@" >/dev/null 2>&1; rc=$?; e=$(date +%s%N); printf '%s' $((e - s)); return $rc; }
bytes_of() { stat -c %s "$1" 2>/dev/null || echo 0; }
median() { printf '%s\n' "$@" | sort -n | awk '{a[NR]=$1} END{print (NR%2)?a[(NR+1)/2]:int((a[NR/2]+a[NR/2+1])/2)}'; }

mapfile -t FILES < <(find "$BUNDLE" -maxdepth 1 -type f | LC_ALL=C sort)
total_in=0
for f in "${FILES[@]}"; do total_in=$((total_in + $(bytes_of "$f"))); done
echo "[bundle] ${#FILES[@]} files, ${total_in}B in; dict=$DICT level=$LEVEL chunk=$CHUNK"

enc_off()  { rm -f "$1"; env -u XZIPPY_PAR_THREADS -u XZIPPY_PAR_CHUNK -u XZIPPY_PAR_WARM "$Z7ZIPPY" a -mlzma2:$DICT "$1" "$BUNDLE"/* >/dev/null; }
enc_cold() { rm -f "$1"; env -u XZIPPY_PAR_WARM XZIPPY_PAR_THREADS=4 XZIPPY_PAR_CHUNK=$CHUNK "$Z7ZIPPY" a -mlzma2:$DICT "$1" "$BUNDLE"/* >/dev/null; }
enc_warm() { rm -f "$1"; env XZIPPY_PAR_THREADS=4 XZIPPY_PAR_CHUNK=$CHUNK XZIPPY_PAR_WARM=1 "$Z7ZIPPY" a -mlzma2:$DICT "$1" "$BUNDLE"/* >/dev/null; }
enc_7zz()  { rm -f "$1"; "$ZZ" a -t7z -m0=lzma2 -md=$DICT -mmt=$2 -mx=$LEVEL "$1" "$BUNDLE" >/dev/null; }

echo "── 1. bundle size rows ──"
rm -f "$OUT/s.off.7z" "$OUT/s.cold.7z" "$OUT/s.warm.7z" "$OUT/s.7zz.7z"
enc_off "$OUT/s.off.7z"; enc_cold "$OUT/s.cold.7z"; enc_warm "$OUT/s.warm.7z"; enc_7zz "$OUT/s.7zz.7z" 1
off=$(bytes_of "$OUT/s.off.7z"); cold=$(bytes_of "$OUT/s.cold.7z"); warm=$(bytes_of "$OUT/s.warm.7z"); z=$(bytes_of "$OUT/s.7zz.7z")
awk "BEGIN{printf \"  sizes: single(off)=%d cold=%d warm=%d 7zz=%d | splice %.4f (off->cold), warm %+.4f vs off, %+.4f vs cold\n\", $off, $cold, $warm, $z, $cold/$off, $warm/$off-1, $warm/$cold-1}"

echo "── 2. encode wall rows (median of $RUNS interleaved; taskset) ──"
for t in $THREADS_LIST; do
    mask="0-$((t-1))"; off_w=(); cold_w=(); warm_w=(); z_w=()
    for i in $(seq 1 "$RUNS"); do
        o=$(ns taskset -c "$mask" env -u XZIPPY_PAR_THREADS -u XZIPPY_PAR_CHUNK -u XZIPPY_PAR_WARM "$Z7ZIPPY" a -mlzma2:$DICT "$OUT/w.off.7z" "$BUNDLE"/*); off_w+=("$o")
        c=$(ns taskset -c "$mask" env -u XZIPPY_PAR_WARM XZIPPY_PAR_THREADS=4 XZIPPY_PAR_CHUNK=$CHUNK "$Z7ZIPPY" a -mlzma2:$DICT "$OUT/w.cold.7z" "$BUNDLE"/*); cold_w+=("$c")
        w=$(ns taskset -c "$mask" env XZIPPY_PAR_THREADS=4 XZIPPY_PAR_CHUNK=$CHUNK XZIPPY_PAR_WARM=1 "$Z7ZIPPY" a -mlzma2:$DICT "$OUT/w.warm.7z" "$BUNDLE"/*); warm_w+=("$w")
        z=$(ns taskset -c "$mask" "$ZZ" a -t7z -m0=lzma2 -md=$DICT -mmt=$t -mx=$LEVEL "$OUT/w.7zz.7z" "$BUNDLE"); z_w+=("$z")
    done
    awk "BEGIN{printf \"  t=$t medians(ms): 7zz %.0f  off %.0f  cold %.0f (vs off %+.1f%%)  warm %.0f (vs off %+.1f%%, vs cold %+.1f%%)\n\", \
        $(median "${z_w[@]}")/1e6, $(median "${off_w[@]}")/1e6, $(median "${cold_w[@]}")/1e6, (1-$(median "${cold_w[@]}")/$(median "${off_w[@]}"))*100, \
        $(median "${warm_w[@]}")/1e6, (1-$(median "${warm_w[@]}")/$(median "${off_w[@]}"))*100, (1-$(median "${warm_w[@]}")/$(median "${cold_w[@]}"))*100}"
done

echo "── 3. decode interop (the warm archive is the gate) ──"
for pair in "s.off.7z off" "s.cold.7z cold" "s.warm.7z warm" "s.7zz.7z sevenzz"; do
    set -- $pair; arch="$OUT/$1"; eng=$2
    tus=$(ns "$Z7ZIPPY" t "$arch"); rus=$?; \
    tz7=$(ns "$ZZ" t "$arch"); rz7=$?
    rm -rf "$OUT/x.us.$eng" "$OUT/x.zz.$eng"
    "$Z7ZIPPY" x -o"$OUT/x.us.$eng" "$arch" >/dev/null 2>&1; rxus=$?
    "$ZZ" x -o"$OUT/x.zz.$eng" "$arch" >/dev/null 2>&1; rxz7=$?
    same=n/a
    [ -d "$OUT/x.us.$eng" ] && [ -d "$OUT/x.zz.$eng" ] && { diff -r "$OUT/x.us.$eng" "$OUT/x.zz.$eng" >/dev/null 2>&1 && same=identical || same=MISMATCH; }
    src=n/a
    # the 7zz archive wraps the directory; compare its inner tree only
    [ "$eng" = sevenzz ] && src="inner-below"
    if [ "$eng" != sevenzz ]; then
        src=$(diff -r "$OUT/x.zz.$eng" "$BUNDLE" >/dev/null 2>&1 && echo "extract==source" || echo "extract-vs-$BUNDLE=MISMATCH")
    fi
    echo "  [$eng] t(ours)=$tus ${tus}ns rc$rus | t(7zz)=$tz7 ${tz7}ns rc$rz7 | x(ours)=$rxus x(7zz)=$rxz7 | ours-vs-7zz-extract=$same $src"
done
echo "rows under $OUT"
