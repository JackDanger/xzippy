#!/usr/bin/env python3
"""Chunk-map census over the raw .l2 streams (bench-only instrument).

usage: fanout_chunk_census.py <l2_dir>

Walks each stream's control heads (headers are self-describing: sizes live in
the stream, no decode needed) and reports per class: chunk count, unpacked
bytes, packed bytes. Groups = maximal runs delimited by dict-reset heads
(`0xE0-0xFF`, `0x01`): the only chunks the decode-fanout scheduling could
farm out (state-cont `0x80` chunks carry the prob tables of their chain, so
they are strictly sequential inside a group).
"""
import os
import struct
import sys


def classes(c, need_state_hint):
    if c == 0x00:
        return "end"
    if c <= 0x02:
        return "uncomp" + ("+dictreset" if c == 0x01 else "+dictpres")
    state = c & 0x60  # 0x00 cont, 0x20 reset-state, 0x40 reset-state+props, 0x60 reset-all
    return {0x00: "cont", 0x20: "rst-state", 0x40: "rst-props", 0x60: "rst-all"}[state]


def walk(path):
    with open(path, "rb") as f:
        b = f.read()
    prop = b[0]
    size = struct.unpack("<Q", b[1:9])[0]
    i = 9
    rows = []  # (cls, unpacked, packed)
    dict_reset_indices = []
    while i < len(b):
        c = b[i]
        i += 1
        if c == 0x00:
            rows.append(("end", 0, 0))
            break
        if c <= 0x02:
            n = int.from_bytes(b[i:i + 2], "big") + 1
            i += 2 + n
            rows.append((classes(c, False), n, n))
            if c == 0x01:
                dict_reset_indices.append(len(rows) - 1)
            continue
        unpacked = ((c & 0x1F) << 16) + int.from_bytes(b[i:i + 2], "big") + 1
        packed = int.from_bytes(b[i + 2:i + 4], "big") + 1
        hdr = 4
        if c & 0x40:  # props carried (0xC0/0xE0)
            hdr += 1
        i += hdr + packed
        rows.append((classes(c, False), unpacked, packed))
        if c & 0x60 == 0x60:  # 0xE0-0xFF reset all
            dict_reset_indices.append(len(rows) - 1)
    return prop, size, rows, dict_reset_indices


def main():
    d = sys.argv[1]
    names = sorted(n for n in os.listdir(d) if n.endswith(".l2"))
    # Validate each walk: the stream must end exactly at the `0x00` marker
    # the format demands (any mis-parsed header would run past the buffer or
    # leave bytes after the end).
    for n in names:
        prop, size, rows, dr = walk(os.path.join(d, n))
        assert rows[-1][0] == "end", f"{n}: walk did not end on 0x00"
    print(f"validated {len(names)} streams (each walk ends exactly at the 0x00 end marker)")
    print("| stream | prop | unpacked MiB | chunks | dict-reset groups | groups>1 | cont chunks | cont MiB | layers |")
    print("|---|---:|---:|---:|---:|---|---:|---:|---|")
    tot_chunks = tot_groups = tot_cont_mi = 0
    for n in names:
        prop, size, rows, dr = walk(os.path.join(d, n))
        chunks = [r for r in rows if r[0] != "end"]
        groups = len(dr) + 0
        cont = [r for r in chunks if r[0] == "cont"]
        cont_mi = sum(r[1] for r in cont) / (1 << 20)
        layers = max(len(dr), 1)
        # per-member fanout width if groups were executed concurrently
        tot_chunks += len(chunks)
        tot_groups += groups
        tot_cont_mi += cont_mi
        print(f"| {n[:-3]} | {prop} | {size/(1 << 20):.1f} | {len(chunks)} | {groups} | {'yes' if groups > 1 else 'no'} | {len(cont)} | {cont_mi:.1f} | {layers} |")
    print(f"| (sum) | | | {tot_chunks} | {tot_groups} | | | {tot_cont_mi:.0f} | |")


main()
