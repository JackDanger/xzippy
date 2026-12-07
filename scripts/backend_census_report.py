#!/usr/bin/env python3
"""Render backend_census.sh JSONL rows as the receipt's markdown table.

Usage: backend_census_report.py <rows.jsonl>
Per member: each engine's median wall and output bytes as ratios vs the
7zz row at the same thread count; a TOTAL row sums walls and bytes.
"""
import json
import sys
from collections import OrderedDict

rows = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
by = OrderedDict()
engines = []
for r in rows:
    by.setdefault((r["member"], r["threads"]), {})[r["engine"]] = r
    if r["engine"] not in engines:
        engines.append(r["engine"])
others = [e for e in engines if e != "7zz"]

hdr = "| member | t | 7zz wall s | 7zz bytes | " + " | ".join(
    f"{e} wall× / size×" for e in others) + " | decode (7zz t / ours t) |"
print(hdr)
print("|" + "---|" * (hdr.count("|") - 1))
tot = {}
fails = 0
for (mem, t), cells in by.items():
    z = cells.get("7zz")
    if not z or z["wall_med_s"] == "FAIL":
        continue
    zw, zb = float(z["wall_med_s"]), z["bytes_out"]
    complete = all(e in cells and cells[e]["wall_med_s"] != "FAIL" for e in others)
    if complete:
        tot.setdefault("7zz", [0.0, 0])
        tot["7zz"][0] += zw
        tot["7zz"][1] += zb
    out = [f"| {mem} | {t} | {zw:.2f} | {zb} |"]
    oks = []
    for e in others:
        c = cells.get(e)
        if not c or c["wall_med_s"] == "FAIL":
            out.append(" FAIL |")
            fails += 1
            continue
        w, b = float(c["wall_med_s"]), c["bytes_out"]
        if complete:
            tot.setdefault(e, [0.0, 0])
            tot[e][0] += w
            tot[e][1] += b
        out.append(f" {w / zw:.2f} / {b / zb:.3f} |")
        oks.append(c["t_7zz"] == "ok" and c["t_ours"] == "ok")
    out.append(" all ok |" if all(oks) else " **FAIL** |")
    print("".join(out))
zw, zb = tot["7zz"]
line = [f"| **TOTAL** (complete members) | | {zw:.1f} | {zb} |"]
for e in others:
    if e in tot:
        line.append(f" **{tot[e][0] / zw:.2f} / {tot[e][1] / zb:.3f}** |")
    else:
        line.append(" – |")
line.append(f" {fails} fail |")
print("".join(line))
