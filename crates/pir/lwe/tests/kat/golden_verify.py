#!/usr/bin/env python3
"""Independent re-computation of the golden digests (no Rust, no rand_chacha).

rand_chacha's ChaCha20Rng::from_seed(seed) with next_u32() is the RFC 8439 ChaCha20 keystream
(key = seed, nonce = 0, block counter 0, little-endian words). H = A^T D mod 2^32.
Usage: python3 -I golden_verify.py   (needs numpy only)

Vendored from the research repository (`agents/kpir/prep/s1-golden-digest/verify.py`) and extended
with the centered FrodoPIR set (this crate's default, D116). Prints the `D`, `A`, `H` digests pinned
in `src/engine_tests/golden.rs`: the four LanePIR sets (`primary_set_*`, `tiny_set_*`) and the
centered FrodoPIR primary set (`default_frodo_centering_keeps_the_query_and_the_row`). The query,
answer and sampler known-answer values are not recomputed here.
"""
import hashlib, struct, numpy as np

SEED = bytes(range(32))
KAPPA = 9

def _qr(x, a, b, c, d):
    M = 0xFFFFFFFF
    rotl = lambda v, k: ((v << k) | (v >> (32 - k))) & M
    x[a] = (x[a] + x[b]) & M; x[d] = rotl(x[d] ^ x[a], 16)
    x[c] = (x[c] + x[d]) & M; x[b] = rotl(x[b] ^ x[c], 12)
    x[a] = (x[a] + x[b]) & M; x[d] = rotl(x[d] ^ x[a], 8)
    x[c] = (x[c] + x[d]) & M; x[b] = rotl(x[b] ^ x[c], 7)

def chacha20_block(key_words, counter):
    init = [0x61707865, 0x3320646E, 0x79622D32, 0x6B206574] + key_words + [counter & 0xFFFFFFFF, counter >> 32, 0, 0]
    x = list(init)
    for _ in range(10):
        _qr(x, 0, 4, 8, 12); _qr(x, 1, 5, 9, 13); _qr(x, 2, 6, 10, 14); _qr(x, 3, 7, 11, 15)
        _qr(x, 0, 5, 10, 15); _qr(x, 1, 6, 11, 12); _qr(x, 2, 7, 8, 13); _qr(x, 3, 4, 9, 14)
    return [(a + b) & 0xFFFFFFFF for a, b in zip(x, init)]

def keystream_words(seed, n_words):
    key = list(struct.unpack("<8I", seed))
    out = []
    for blk in range((n_words + 15) // 16):
        out.extend(chacha20_block(key, blk))
    return np.array(out[:n_words], dtype=np.uint64)

def db_cell(i, j, p):
    M = (1 << 64) - 1
    v = (i * 2654435761 + j * 40503 + ((i * j) * 97 & M)) & M
    return (v ^ (v >> 7)) % p

def digest(a):
    return hashlib.sha256(np.asarray(a, dtype="<u4").tobytes()).hexdigest()

def run(name, rho, lanes, w, n, centered):
    omega, p = lanes * w, 1 << KAPPA
    D = np.array([[db_cell(i, j, p) for j in range(omega)] for i in range(rho)], dtype=np.uint64)
    if centered:
        D = np.where(D >= p // 2, (D - p) & 0xFFFFFFFF, D)  # two's complement u32
    A = keystream_words(SEED, rho * n).reshape(rho, n)
    H = (A.T @ D) & 0xFFFFFFFF
    print(f"{name}: D {digest(D)}\n  A {digest(A)}\n  H {digest(H)}")

run("frodo  primary", 256, 8, 8, 1566, False)
run("simple primary", 256, 8, 8, 1275, True)
run("frodo  tiny", 64, 2, 8, 64, False)
run("simple tiny", 64, 2, 8, 64, True)
run("frodo  primary, centered (D116)", 256, 8, 8, 1566, True)
