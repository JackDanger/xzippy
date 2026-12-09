#!/usr/bin/env python3
"""The decode-fanout empty-row bench: single-folder decode wall of
xzippy's one-worker `decode_chunk_stream` decode vs `7zz t -mmt={1,2,4}`
over the SAME corpus (streams cut by `scripts/ffi_streams.py` from
`7zz a -txz -mx5 -mmt=1` archives).

usage: fanout_bench.py <l2_dir> <xz_dir> <out_csv> [--windows 2] [--rounds 3]
                       [--ours-reps 3] [--skip-shape-demo]

Fleet rules (standing): the wall runs under the fleet lock
/tmp/jz-fleet/bench.lock; each leg is taskset-pinned (ours and `7zz -mmt=1`
to one core, `7zz -mmt=2/4` to that width); legs interleave per round — one
round = [mmt1, mmt2, mmt4, ours] per stream — medians per window, both
windows printed. The quiet-box rule: if any concurrent cargo/make/rustc/7zz
appears while a window is running, that window's rows are discarded (an
already-completed window stays checkpointed in the CSV; a re-run only
re-measures the missing windows).

The shape-demo cell records where 7zz's container-chunk decode scaling
actually comes from: archives whose blocks the WRITER split (`xz -T2
--block-size=1M`), decoded at every width (the two biggest members + the
biggest synthetic shape).
"""
import argparse
import csv
import os
import statistics
import subprocess
import time

ZZ = os.environ.get("ZZ", "/home/termag/termag/projects/7zippy/vendor/bin/7zz")
LOCK = "/tmp/jz-fleet/bench.lock"
LOCKNOTE = "/tmp/jz-fleet/bench.lock/owner.txt"
MT2_DIR = "/tmp/xz-fanout-xz-mt2"


def release_lock():
    try:
        os.remove(LOCKNOTE)
    except FileNotFoundError:
        pass
    try:
        os.rmdir(LOCK)
    except OSError:
        pass


def quiet_box():
    """True iff no concurrent fleet cargo/rustc/7zz/make is running."""
    for pat in ("cargo", "make", "rustc", "7zz"):
        r = subprocess.run(["pgrep", "-x", pat], capture_output=True, text=True)
        if r.stdout.split():
            return False
    return True


def wait_quiet_and_locked():
    """Block until the box is quiet AND we hold the fleet lock."""
    while True:
        if not quiet_box():
            time.sleep(60)
            continue
        try:
            os.mkdir(LOCK)
        except FileExistsError:
            time.sleep(60)
            continue
        with open(LOCKNOTE, "w") as f:
            f.write(f"fanout_bench pid={os.getpid()} at {time.ctime()}\n")
        return


def run_7zz(xz, mmt):
    pin = "0" if mmt == 1 else f"0-{mmt - 1}"
    cmd = ["taskset", "-c", pin, ZZ, "t", xz, f"-mmt={mmt}"]
    t0 = time.monotonic()
    r = subprocess.run(cmd, capture_output=True, text=True)
    ms = (time.monotonic() - t0) * 1e3
    if r.returncode != 0 or "Everything is Ok" not in r.stdout:
        raise SystemExit(f"7zz t failed on {xz}: {r.stdout[-400:]} {r.stderr[-400:]}")
    return ms


def run_ours(reps, l2):
    r = subprocess.run(
        ["taskset", "-c", "0", "target/release/fanout_wall", str(reps), l2],
        capture_output=True, text=True)
    if r.returncode != 0:
        raise SystemExit(f"fanout_wall failed on {l2}: {r.stderr}")
    out = [l.split("\t") for l in r.stdout.strip().split("\n") if l]
    return [float(row[3]) for row in out if len(row) >= 4 and row[2] != "median"]


def load_csv(path):
    rows = []
    if os.path.exists(path):
        with open(path) as f:
            rd = csv.reader(f)
            next(rd, None)
            for (w, m, leg, ms) in rd:
                if w and m and leg and ms:
                    rows.append((int(w), m, leg, float(ms)))
    return rows


def checkpoint_csv(path, rows):
    tmp = path + ".tmp"
    with open(tmp, "w", newline="") as f:
        wr = csv.writer(f)
        wr.writerow(["window", "member", "leg", "ms"])
        wr.writerows(rows)
    os.replace(tmp, path)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("l2_dir")
    ap.add_argument("xz_dir")
    ap.add_argument("out_csv")
    ap.add_argument("--windows", type=int, default=2)
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--ours-reps", type=int, default=3)
    ap.add_argument("--skip-shape-demo", action="store_true",
                    help="skip the writer-split block demo rows")
    a = ap.parse_args()

    members = sorted(f[:-3] for f in os.listdir(a.l2_dir) if f.endswith(".l2"))
    print(f"streams: {members}", flush=True)
    if not os.path.exists("target/release/fanout_wall"):
        subprocess.run(["cargo", "build", "--release", "--bin", "fanout_wall"], check=True)

    demo = {"photo.jpg", "x-ray", "shape-lit"}
    rows = load_csv(a.out_csv)  # completed windows only (see checkpoint rule)
    recorded = {w for (w, _, _, _) in rows}

    wait_quiet_and_locked()
    try:
        for w in range(1, a.windows + 1):
            if w in recorded:
                print(f"window {w} already recorded, skipping", flush=True)
                continue
            if not quiet_box():
                raise SystemExit(f"box noisy at window {w} start")
            print(f"window {w} start {time.ctime()}", flush=True)
            window_rows = []
            for rd in range(a.rounds):
                for m in members:
                    if not quiet_box():
                        raise SystemExit(
                            f"box noisy in window {w} (round {rd}, {m}); window {w} discarded")
                    xz = os.path.join(a.xz_dir, m + ".xz")
                    l2 = os.path.join(a.l2_dir, m + ".l2")
                    for t in (1, 2, 4):
                        ms = run_7zz(xz, t)
                        window_rows.append((w, m, f"7zz-t{t}", ms))
                        time.sleep(0.05)
                    ours = run_ours(a.ours_reps, l2)
                    for i, ms in enumerate(ours):
                        window_rows.append((w, m, f"ours-r{i}", ms))
                    if not a.skip_shape_demo and m in demo:
                        xz2 = os.path.join(MT2_DIR, m + ".xz")
                        if os.path.exists(xz2):
                            for t in (1, 2, 4):
                                window_rows.append((w, m, f"7zzmt2-t{t}", run_7zz(xz2, t)))
                print(f"  round {rd} done {time.ctime()}", flush=True)
            rows.extend(window_rows)
            checkpoint_csv(a.out_csv, rows)
    finally:
        release_lock()

    # medians per (window, member, leg)
    med: dict[tuple, list] = {}
    for (w, m, leg, ms) in rows:
        med.setdefault((w, m, leg), []).append(ms)

    print("\n| stream | win | 7zz t1 | 7zz t2 | 7zz t4 | ours 1w | ours/t1 |")
    print("|---|---|---:|---:|---:|---:|---:|")
    for m in members:
        for w in range(1, a.windows + 1):
            t1 = statistics.median(med[(w, m, "7zz-t1")])
            t2 = statistics.median(med[(w, m, "7zz-t2")])
            t4 = statistics.median(med[(w, m, "7zz-t4")])
            ours = statistics.median(
                v for (ww, mm, lg), vals in med.items()
                if ww == w and mm == m and lg.startswith("ours")
                for v in vals)
            print(f"| {m} | {w} | {t1:.0f} | {t2:.0f} | {t4:.0f} | {ours:.0f} | {ours / t1:.3f} |")


main()
