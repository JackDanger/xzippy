#!/usr/bin/env bash
# backend_census.sh — encode-backend walls vs 7zz over the census members.
#
# Receipt: study/native-greedy-encode.md. For each member (silesia + squishy,
# capped at CENSUS_MAX_MB like 7zippy's census runner), median-of-N walls of
#   7zz a -t7z -m0=lzma2 -md=<dict> -mmt=<t> -mx=5
#   7zippy a -mlzma2:<dict>   with XZIPPY_ENC_BACKEND=<backend> per engine
# and, for every archive, `7zz t` plus `7zippy t` (both CRC-check the decode).
#
# Env: Z7ZIPPY (umbrella binary, built against this xzippy checkout),
#      CORPORA (/tmp/7zippy-corpora), REPS (3), DICT (1m), THREADS (1|4),
#      ENGINES ("wrapper greedy greedy:32:8"), CENSUS_MAX_MB (64),
#      MEMBERS (optional explicit file list), OUT (jsonl path).
set -uo pipefail

Z7ZIPPY=${Z7ZIPPY:?set Z7ZIPPY to the 7zippy binary}
CORPORA=${CORPORA:-/tmp/7zippy-corpora}
REPS=${REPS:-3}
DICT=${DICT:-1m}
THREADS=${THREADS:-1}
ENGINES=${ENGINES:-"wrapper greedy greedy:32:8"}
MAX_MB=${CENSUS_MAX_MB:-64}
OUT=${OUT:-/tmp/xzw/backend_census.jsonl}
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

if [ -n "${MEMBERS:-}" ]; then
    files=$MEMBERS
else
    files=$(for f in "$CORPORA"/silesia/* "$CORPORA"/squishy/*; do
        [ -f "$f" ] || continue
        [ "$(stat -c%s "$f")" -lt $((MAX_MB << 20)) ] && echo "$f"
    done)
fi

wall() {   # run "$@" once, print wall seconds; non-zero exit -> FAIL
    local s e
    s=$(date +%s%N)
    "$@" >/dev/null 2>&1 || { echo FAIL; return 1; }
    e=$(date +%s%N)
    echo "scale=4; ($e - $s) / 1000000000" | bc
}

median() { tr ' ' '\n' | grep -v '^$' | sort -g | awk '{a[NR]=$1} END {print a[int((NR+1)/2)]}'; }

for f in $files; do
    mem=$(basename "$(dirname "$f")")/$(basename "$f")
    sz=$(stat -c%s "$f")
    for engine in 7zz $ENGINES; do
        arc="$WORK/a.7z"
        ws=""
        for _ in $(seq 1 "$REPS"); do
            rm -f "$arc"
            if [ "$engine" = 7zz ]; then
                w=$(wall 7zz a -t7z -m0=lzma2 -md="$DICT" -mmt="$THREADS" -mx=5 "$arc" "$f")
            elif [ "$THREADS" -gt 1 ]; then
                w=$(XZIPPY_ENC_BACKEND=$engine XZIPPY_PAR_THREADS=$THREADS \
                    wall "$Z7ZIPPY" a -mlzma2:"$DICT" "$arc" "$f")
            else
                w=$(XZIPPY_ENC_BACKEND=$engine wall "$Z7ZIPPY" a -mlzma2:"$DICT" "$arc" "$f")
            fi
            ws="$ws $w"
        done
        out=$(stat -c%s "$arc" 2>/dev/null || echo 0)
        t7=ok; 7zz t "$arc" >/dev/null 2>&1 || t7=FAIL
        tu=ok; "$Z7ZIPPY" t "$arc" >/dev/null 2>&1 || tu=FAIL
        med=$(echo "$ws" | median)
        case "$ws" in *FAIL*) med=FAIL ;; esac
        printf '{"member":"%s","engine":"%s","threads":%s,"dict":"%s","bytes_in":%s,"bytes_out":%s,"wall_med_s":"%s","walls":"%s","t_7zz":"%s","t_ours":"%s"}\n' \
            "$mem" "$engine" "$THREADS" "$DICT" "$sz" "$out" "$med" "${ws# }" "$t7" "$tu" | tee -a "$OUT"
    done
done
