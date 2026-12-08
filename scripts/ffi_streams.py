#!/usr/bin/env python3
"""Build the raw LZMA2 streams the ffi-anchor bench and oracle test read.

usage: ffi_streams.py <out_dir> [member files...]

Each input is compressed by 7zz (`a -txz -mx5 -mmt=1`, the census lane's
settings) and the LZMA2 block payload is cut out of the .xz container into
`<out_dir>/<name>.l2`:  [props byte][u64 LE unpacked size][raw LZMA2 chunks].
Env KEEP_SHAPES=<dir> also keeps the synthetic inputs there. With no member files only the synthetic section shapes are built. Env ZZ
names the 7zz binary (default `7zz`).
"""
import os, random, struct, subprocess, sys, tempfile

ZZ = os.environ.get("ZZ", "7zz")
N = 8 << 20


def vli(b, i):
    v = s = 0
    while True:
        c = b[i]; i += 1
        v |= (c & 0x7F) << s; s += 7
        if c < 0x80:
            return v, i


def xz_to_l2(xz, size):
    assert xz[:6] == b"\xfd7zXZ\x00", "not xz"
    i = 12
    hsize = (xz[i] + 1) * 4
    flags = xz[i + 1]
    j = i + 2
    if flags & 0x40:
        _, j = vli(xz, j)
    if flags & 0x80:
        _, j = vli(xz, j)
    nfilt = (flags & 3) + 1
    assert nfilt == 1, "expected LZMA2 only"
    fid, j = vli(xz, j)
    assert fid == 0x21, hex(fid)
    psz, j = vli(xz, j)
    assert psz == 1
    prop = xz[j]
    data = xz[i + hsize:]
    return bytes([prop]) + struct.pack("<Q", size) + data


def compress(path, size, out):
    with tempfile.TemporaryDirectory() as td:
        x = os.path.join(td, "o.xz")
        subprocess.run([ZZ, "a", "-txz", "-mx5", "-mmt=1", x, path],
                       check=True, stdout=subprocess.DEVNULL)
        with open(x, "rb") as f:
            l2 = xz_to_l2(f.read(), size)
    with open(out, "wb") as f:
        f.write(l2)


def shapes(rng):
    # lit: i.i.d. skewed bytes (~6 bits/byte): literal-dominated, normal-literal walk.
    w = [1.0 / (k + 8) for k in range(256)]
    perm = list(range(256)); rng.shuffle(perm)
    yield "lit", bytes(perm[i] for i in rng.choices(range(256), w, k=N))
    # match: random tokens from a 4096-word vocabulary: short matches, spread distances.
    vocab = [bytes(rng.randrange(97, 123) for _ in range(rng.randrange(3, 12))) for _ in range(4096)]
    out = bytearray()
    while len(out) < N:
        out += rng.choice(vocab); out += b" "
    yield "match", bytes(out[:N])
    # rep: fixed 48-byte records, a few varying fields: rep0 + matched literals.
    out = bytearray()
    k = 0
    while len(out) < N:
        out += b"id=%08d;t=%05d;v=%c%c%c;flag=%d;end\n" % (k, rng.randrange(100000), rng.randrange(65, 91), rng.randrange(65, 91), rng.randrange(65, 91), rng.randrange(2))
        k += 1
    yield "rep", bytes(out[:N])
    # long: a 256 KiB random block repeated with sparse mutations: long copies.
    blk = bytearray(rng.randbytes(256 << 10))
    out = bytearray()
    while len(out) < N:
        for _ in range(16):
            blk[rng.randrange(len(blk))] = rng.randrange(256)
        out += blk
    yield "long", bytes(out[:N])


def main():
    out_dir = sys.argv[1]
    os.makedirs(out_dir, exist_ok=True)
    rng = random.Random(0x7A1F)
    keep = os.environ.get("KEEP_SHAPES")
    with tempfile.TemporaryDirectory() as td:
        for name, data in shapes(rng):
            p = os.path.join(keep or td, "shape-" + name)
            with open(p, "wb") as f:
                f.write(data)
            compress(p, len(data), os.path.join(out_dir, "shape-" + name + ".l2"))
            print("shape-" + name)
    for m in sys.argv[2:]:
        name = os.path.basename(m)
        compress(m, os.path.getsize(m), os.path.join(out_dir, name + ".l2"))
        print(name)


main()
