#!/usr/bin/env python3
"""Independent reference for keyword-pir-hash and PayloadCodec.

Built on Python's hashlib.shake_128, not on the Rust `shake` crate, so a
passing Rust KAT shows agreement with the documented encoding.

Encoding (every hashed input):

    SHAKE128( "keyword-pir/v1"            14 B literal tag
              || le64(len(domain)) || domain   domain = UTF-8 string label
              || seed                     32 B
              || le64(index)              8 B ("tweak")
              || le64(len(key)) || key )  key = arbitrary bytes

Seed::derive(label) = first 32 B of the stream with
    domain = "seed", seed = parent, index = 0, key = UTF-8(label).
Seed::derive_indexed(label, i) = first 32 B of the stream with
    domain = "seed/indexed", seed = parent, index = i, key = UTF-8(label)
    (D77: derive(l) never equals derive_indexed(l, 0)).
master_from_u64(x) = stream with domain = "seed", seed = [0; 32], index = x,
    key = b"keyword-pir/master-u64".
fingerprint(seed, key, f) = (next_u64 of domain "fingerprint") & (2^f - 1).
below(n) = Lemire multiply-shift with rejection over LE u64 words.

Usage (from the repo root; writes kats.json here, ../kat.rs and
crates/core/core/tests/codec_kat.rs, then formats the two Rust files with
`rustfmt --edition 2024`, so the committed files are exactly the output):
    python3 -I crates/core/hash/tests/kat/reference.py
`kat/check.sh` regenerates and fails on any diff. Hand-written tests do not
belong in the generated files (see crates/core/core/tests/codec_fp64.rs).
"""
import hashlib, json, os, subprocess, sys

TAG = b"keyword-pir/v1"
M64 = (1 << 64) - 1
STREAM = 4096
HERE = os.path.dirname(os.path.abspath(__file__))


def le64(x):
    assert 0 <= x <= M64
    return x.to_bytes(8, "little")


class Xof:
    def __init__(self, domain, seed, index, key):
        assert len(seed) == 32
        d = domain.encode("utf-8")
        h = hashlib.shake_128()
        h.update(TAG + le64(len(d)) + d + seed + le64(index) + le64(len(key)) + key)
        self.buf = h.digest(STREAM)
        self.pos = 0

    def read(self, n):
        out = self.buf[self.pos:self.pos + n]
        assert len(out) == n
        self.pos += n
        return out

    def next_u64(self):
        return int.from_bytes(self.read(8), "little")

    def below(self, n):
        assert n >= 1
        m = self.next_u64() * n
        low = m & M64
        draws = 1
        if low < n:
            t = (2**64 - n) % n
            while low < t:
                m = self.next_u64() * n
                low = m & M64
                draws += 1
        self.last_draws = draws
        return m >> 64


def derive_indexed(master, label, index):
    return Xof("seed/indexed", master, index, label.encode("utf-8")).read(32)


def derive(master, label):
    return Xof("seed", master, 0, label.encode("utf-8")).read(32)


def master_from_u64(x):
    return Xof("seed", bytes(32), x, b"keyword-pir/master-u64").read(32)


def fingerprint(seed, key, bits):
    assert 1 <= bits <= 64
    return Xof("fingerprint", seed, 0, key).next_u64() & ((1 << bits) - 1)


# ----------------------------------------------------------------- codec
def codec_w(f, vb, k):
    return -(-(f + 8 * vb) // k)


def codec_encode(f, vb, k, fp, value):
    assert len(value) == vb
    bits = (fp & ((1 << f) - 1)) | (int.from_bytes(value, "little") << f)
    mask = (1 << k) - 1
    return [(bits >> (j * k)) & mask for j in range(codec_w(f, vb, k))]


def codec_decode(f, vb, k, cells):
    mask = (1 << k) - 1
    bits = 0
    for j, c in enumerate(cells):  # cells past the slice are zero (zero-extension)
        bits |= (c & mask) << (j * k)
    fp = bits & ((1 << f) - 1)
    value = ((bits >> f) & ((1 << (8 * vb)) - 1)).to_bytes(vb, "little")
    return fp, value


def fnv1a64(data):
    h = 0xCBF29CE484222325
    for b in data:
        h = ((h ^ b) * 0x100000001B3) & M64
    return h


# ---------------------------------------------------------------- vectors
SEED_SEQ = bytes(range(32))
LONG_KEY = bytes(i % 251 for i in range(200))  # 200 B: crosses the 168 B rate
LONG_DOMAIN = "x" * 150 + "/long-domain"

XOF_CASES = [
    ("basic", "bff/positions", SEED_SEQ, 0, b"key", 48),
    ("empty_domain", "", SEED_SEQ, 0, b"key", 48),
    ("empty_key", "bff/positions", SEED_SEQ, 0, b"", 48),
    ("empty_domain_and_key", "", bytes(32), 0, b"", 48),
    ("index_max", "ribbon/band", SEED_SEQ, M64, b"key", 48),
    ("index_one", "ribbon/band", SEED_SEQ, 1, b"key", 48),
    ("key_le64", "bff/positions", SEED_SEQ, 0, le64(7), 48),
    ("long_key_crosses_rate", "bff/positions", SEED_SEQ, 3, LONG_KEY, 48),
    ("long_domain", LONG_DOMAIN, SEED_SEQ, 0, b"k", 48),
    ("utf8_domain", "café/ü", SEED_SEQ, 0, b"k", 48),
    ("long_output_crosses_block", "ribbon/band", SEED_SEQ, 0, b"key", 400),
    ("all_ff_seed", "seed", b"\xff" * 32, 0, b"label", 32),
]

_SEED_B = b"b" + bytes(range(1, 32))  # starts with the byte that moves between domain and seed
BOUNDARY_PAIRS = [
    # distinct tuples whose naive concatenation (no length prefix on the domain) would collide
    (("ab", SEED_SEQ, 0, b"c"), ("a", SEED_SEQ, 0, b"bc")),
    # control only: the keys differ in their bytes, so this pair cannot detect a framing bug
    (("a", SEED_SEQ, 0, b"bc"), ("a", SEED_SEQ, 0, b"b")),
    # a one-byte shift across domain, seed, index and key length: the concatenation without the domain
    # length prefix is identical (the key length prefix is the last fixed-width field, so only the
    # domain prefix matters for injectivity)
    (("a", _SEED_B, 0, b"\x00"), ("ab", _SEED_B[1:] + b"\x00", 1 << 56, b"")),
]

DERIVE_LABELS = ["lwe/matrix", "ribbon/free-rows", ""]
DERIVE_INDEXED = [("part", 0), ("part", 1), ("part", M64), ("bff/attempt", 7)]
MASTER_XS = [0, 1, M64]
FP_KEYS = [b"", b"k", le64(12345), LONG_KEY]
FP_BITS = [1, 9, 32, 63, 64]
RANGES = [1, 2, 3, 7, 1000, 1130496, 2**32, 2**63 + 1, M64]
RANGE_KEYS = [b"", b"a", le64(1)]


def find_rejection():
    n = 2**63 + 1
    t = (2**64 - n) % n
    for i in range(10000):
        key = b"rej-%d" % i
        x = Xof("test/range", SEED_SEQ, 0, key)
        w = x.next_u64()
        if (w * n) & M64 < t:
            x = Xof("test/range", SEED_SEQ, 0, key)
            v = x.below(n)
            return key, n, v, x.last_draws, x.next_u64()
    raise SystemExit("no rejection found")


def build():
    j = {"tag": TAG.decode(), "seed_seq_hex": SEED_SEQ.hex()}
    j["shake_raw"] = [
        {"msg_hex": m.hex(), "out_len": n, "out_hex": hashlib.shake_128(m).hexdigest(n)}
        for m, n in [(b"", 32), (b"abc", 32), (b"abc", 200)]
    ]
    j["xof"] = []
    for name, dom, seed, idx, key, n in XOF_CASES:
        out = Xof(dom, seed, idx, key).read(n)
        j["xof"].append(dict(name=name, domain=dom, seed_hex=seed.hex(), index=idx,
                             key_hex=key.hex(), out_len=n, out_hex=out.hex()))
    j["boundary_pairs"] = [[dict(domain=a[0], seed_hex=a[1].hex(), index=a[2], key_hex=a[3].hex()),
                            dict(domain=b[0], seed_hex=b[1].hex(), index=b[2], key_hex=b[3].hex())]
                           for a, b in BOUNDARY_PAIRS]
    j["master_from_u64"] = [dict(x=x, hex=master_from_u64(x).hex()) for x in MASTER_XS]
    m1 = master_from_u64(1)
    j["derive"] = [dict(master_hex=m1.hex(), label=l, child_hex=derive(m1, l).hex()) for l in DERIVE_LABELS]
    j["derive_indexed"] = [dict(master_hex=m1.hex(), label=l, index=i,
                                child_hex=derive_indexed(m1, l, i).hex()) for l, i in DERIVE_INDEXED]
    chained = derive_indexed(derive(m1, "part"), "lane", 5)
    j["derive_chain"] = dict(master_hex=m1.hex(), path=["part", ["lane", 5]], hex=chained.hex())
    j["fingerprint"] = [dict(seed_hex=SEED_SEQ.hex(), key_hex=k.hex(), bits=b,
                             value=fingerprint(SEED_SEQ, k, b)) for k in FP_KEYS for b in FP_BITS]
    j["hash_u64"] = [dict(domain=d, seed_hex=SEED_SEQ.hex(), index=i, key_hex=k.hex(),
                          value=Xof(d, SEED_SEQ, i, k).next_u64())
                     for d, i, k in [("test/u64", 0, b""), ("test/u64", M64, b"a"), ("", 0, le64(1))]]
    j["hash_below"] = []
    for n in RANGES:
        for k in RANGE_KEYS:
            x = Xof("test/range", SEED_SEQ, 0, k)
            v = x.below(n)
            j["hash_below"].append(dict(domain="test/range", seed_hex=SEED_SEQ.hex(), index=0,
                                        key_hex=k.hex(), n=n, value=v, draws=x.last_draws,
                                        next_u64_after=x.next_u64()))
    key, n, v, draws, nxt = find_rejection()
    j["below_rejection"] = dict(domain="test/range", seed_hex=SEED_SEQ.hex(), index=0,
                                key_hex=key.hex(), n=n, value=v, draws=draws, next_u64_after=nxt)
    # informational, for the bff / ribbon ports (not part of the hash crate)
    seg_len, seg_count, arity = 8192, 136, 3
    pos = []
    for k in [b"", b"key", le64(42)]:
        x = Xof("bff/positions", SEED_SEQ, 0, k)
        h0 = x.below(seg_count * seg_len)
        start = h0 // seg_len
        slots = [h0] + [(start + jj) * seg_len + (x.next_u64() & 0xFFFFFFFF & (seg_len - 1))
                        for jj in range(1, arity)]
        pos.append(dict(key_hex=k.hex(), slots=slots))
    j["bff_positions_info"] = dict(domain="bff/positions", seed_hex=SEED_SEQ.hex(), index=0,
                                   segment_len=seg_len, segment_count=seg_count, arity=arity, cases=pos)
    band = []
    for k in [b"", b"key", le64(42)]:
        x = Xof("ribbon/band", SEED_SEQ, 0, k)
        coeffs = bytearray(x.read(32)); coeffs[0] |= 1
        ident = x.next_u64()
        rho, beta = 10000, 128
        band.append(dict(key_hex=k.hex(), rho=rho, beta=beta, coeffs_hex=bytes(coeffs).hex(),
                         id=ident, start=x.below(rho - beta + 1)))
    j["ribbon_band_info"] = dict(domain="ribbon/band", seed_hex=SEED_SEQ.hex(), index=0, cases=band)
    return j


# ------------------------------------------------------- codec vectors
CODEC_SMALL = [  # (f, vb, kappa)
    (64, 8, 8), (64, 8, 9), (64, 8, 16), (32, 5, 8), (32, 5, 9), (32, 5, 16),
    (1, 1, 8), (17, 3, 16), (64, 0, 9), (37, 11, 7), (63, 2, 9), (9, 1, 9),
]
FP_PATTERNS = [0x0123456789ABCDEF, M64, 0]
CODEC_BIG = [(64, 256, 9), (64, 1024, 9), (64, 1024, 8), (64, 1024, 16)]


def val_pattern(vb, kind):
    if kind == "seq":
        return bytes((i * 7 + 3) & 255 for i in range(vb))
    if kind == "ff":
        return b"\xff" * vb
    return bytes(vb)


def build_codec():
    c = {"small": [], "big": [], "short": []}
    for f, vb, k in CODEC_SMALL:
        for fp in FP_PATTERNS:
            for kind in ["seq", "ff"]:
                v = val_pattern(vb, kind)
                cells = codec_encode(f, vb, k, fp, v)
                c["small"].append(dict(f=f, vb=vb, kappa=k, w=len(cells), fp=fp, value_hex=v.hex(), cells=cells))
    for f, vb, k in CODEC_BIG:
        v = val_pattern(vb, "seq")
        fp = 0xDEADBEEFCAFEF00D
        cells = codec_encode(f, vb, k, fp, v)
        data = b"".join(x.to_bytes(2, "little") for x in cells)
        c["big"].append(dict(f=f, vb=vb, kappa=k, w=len(cells), fp=fp, fnv1a64=fnv1a64(data),
                             first=cells[:4], last=cells[-4:]))
    f, vb, k = 37, 11, 7
    v = bytes([0xA5] * vb); fp = 0x123456789ABCDEF0
    cells = codec_encode(f, vb, k, fp, v)
    for keep in [0, 1, len(cells) - 1, len(cells)]:
        dfp, dv = codec_decode(f, vb, k, cells[:keep])
        c["short"].append(dict(f=f, vb=vb, kappa=k, fp=fp, value_hex=v.hex(), keep=keep,
                               dec_fp=dfp, dec_value_hex=dv.hex()))
    wire = []
    for f, vb, k in [(64, 256, 9), (32, 5, 16), (1, 0, 1)]:
        w = codec_w(f, vb, k)
        wire.append(dict(f=f, vb=vb, kappa=k, w=w,
                         hex=b"".join(x.to_bytes(4, "little") for x in (f, vb, k, w)).hex()))
    c["wire"] = wire
    return c


# --------------------------------------------------------------- rust emit
def rs_str(s):
    out = []
    for ch in s:
        o = ord(ch)
        if ch == '"' or ch == "\\":
            out.append("\\" + ch)
        elif 32 <= o < 127:
            out.append(ch)
        else:
            out.append("\\u{%x}" % o)
    return '"' + "".join(out) + '"'


def u64(x):
    return "0x%016x" % x


def header(what):
    return f"""// @generated by crates/core/hash/tests/kat/reference.py; DO NOT EDIT BY HAND.
// {what}
// Regenerate (from the repo root): python3 -I crates/core/hash/tests/kat/reference.py
"""


HEADER_HASH = header("Independent Python reference (hashlib.shake_128).")
HEADER_CODEC = header("Independent Python reference of the codec bit layout (pure integer arithmetic).")


def emit_hash_rs(j):
    L = [HEADER_HASH]
    L.append("""//! Known-answer tests for `keyword-pir-hash` (tag `keyword-pir/v1`).
//!
//! Encoding: SHAKE128( "keyword-pir/v1" || le64(len(domain)) || domain || seed(32)
//! || le64(index) || le64(len(key)) || key ). API:
//! `Xof::{new, new_reserved}(&str, &[u8; 32], u64, &[u8])`, `Xof::{read, next_u64, below}`,
//! `derive_seed`, `derive_seed_indexed`, `master_from_u64`, `fingerprint`,
//! `hash_u64`, `hash_below`, `HashError`, `PROTOCOL_TAG`.
//! The raw primitive checks use `shake`, a normal dependency of the crate.

use keyword_pir_hash::{
    HashError, PROTOCOL_TAG, RESERVED_DOMAINS, Xof, derive_seed, derive_seed_indexed, fingerprint,
    hash_below, hash_u64, master_from_u64,
};
use shake::{ExtendableOutput, Shake128, Update, XofReader};

fn unhex(s: &str) -> Vec<u8> {
    assert!(s.len() % 2 == 0);
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

fn seed(s: &str) -> [u8; 32] {
    unhex(s).try_into().expect("32 bytes")
}

fn shake(msg: &[u8], n: usize) -> Vec<u8> {
    let mut h = Shake128::default();
    h.update(msg);
    let mut out = vec![0u8; n];
    h.finalize_xof().read(&mut out);
    out
}

fn stream(domain: &str, seed: &[u8; 32], index: u64, key: &[u8], n: usize) -> Vec<u8> {
    // the reserved domains ("seed", ...) are opened on purpose here
    let mut x = if RESERVED_DOMAINS.contains(&domain) {
        Xof::new_reserved(domain, seed, index, key)
    } else {
        Xof::new(domain, seed, index, key)
    };
    let mut out = vec![0u8; n];
    x.read(&mut out);
    out
}

struct XofCase {
    name: &'static str,
    domain: &'static str,
    seed: &'static str,
    index: u64,
    key: &'static str,
    out: &'static str,
}
""")
    L.append("const SEED_SEQ: &str = %s;\n" % rs_str(j["seed_seq_hex"]))
    L.append("const SHAKE_RAW: &[(&str, &str)] = &[")
    for r in j["shake_raw"]:
        L.append("(%s, %s)," % (rs_str(r["msg_hex"]), rs_str(r["out_hex"])))
    L.append("];\n")
    L.append("const XOF_CASES: &[XofCase] = &[")
    for c in j["xof"]:
        L.append("XofCase { name: %s, domain: %s, seed: %s, index: %s, key: %s, out: %s }," % (
            rs_str(c["name"]), rs_str(c["domain"]), rs_str(c["seed_hex"]), u64(c["index"]),
            rs_str(c["key_hex"]), rs_str(c["out_hex"])))
    L.append("];\n")
    L.append("const MASTER_FROM_U64: &[(u64, &str)] = &[")
    for r in j["master_from_u64"]:
        L.append("(%s, %s)," % (u64(r["x"]), rs_str(r["hex"])))
    L.append("];\n")
    L.append("/// `master_from_u64(1)`: the parent of every derive vector below.")
    L.append("const MASTER_1: &str = %s;\n" % rs_str(j["derive"][0]["master_hex"]))
    L.append("const DERIVE: &[(&str, &str)] = &[")
    for r in j["derive"]:
        L.append("(%s, %s)," % (rs_str(r["label"]), rs_str(r["child_hex"])))
    L.append("];\n")
    L.append("const DERIVE_INDEXED: &[(&str, u64, &str)] = &[")
    for r in j["derive_indexed"]:
        L.append("(%s, %s, %s)," % (rs_str(r["label"]), u64(r["index"]), rs_str(r["child_hex"])))
    L.append("];\n")
    L.append("/// `master_1.derive(\"part\").derive_indexed(\"lane\", 5)`.")
    L.append("const DERIVE_CHAIN: &str = %s;\n" % rs_str(j["derive_chain"]["hex"]))
    L.append("/// (key, bits, fingerprint)")
    L.append("const FINGERPRINTS: &[(&str, u32, u64)] = &[")
    for r in j["fingerprint"]:
        L.append("(%s, %d, %s)," % (rs_str(r["key_hex"]), r["bits"], u64(r["value"])))
    L.append("];\n")
    L.append("/// (domain, index, key, first u64 of the stream)")
    L.append("const HASH_U64: &[(&str, u64, &str, u64)] = &[")
    for r in j["hash_u64"]:
        L.append("(%s, %s, %s, %s)," % (rs_str(r["domain"]), u64(r["index"]), rs_str(r["key_hex"]), u64(r["value"])))
    L.append("];\n")
    L.append("struct BelowCase {\n    key: &'static str,\n    n: u64,\n    value: u64,\n    draws: u32,\n    next_after: u64,\n}\n")
    L.append("/// domain `test/range`, seed `SEED_SEQ`, index 0")
    L.append("const BELOW: &[BelowCase] = &[")
    for r in j["hash_below"]:
        L.append("BelowCase { key: %s, n: %s, value: %s, draws: %d, next_after: %s }," % (
            rs_str(r["key_hex"]), u64(r["n"]), u64(r["value"]), r["draws"], u64(r["next_u64_after"])))
    L.append("];\n")
    r = j["below_rejection"]
    L.append("/// First draw is rejected (n = 2^63 + 1): pins the Lemire rejection rule.")
    L.append("const BELOW_REJECTION: BelowCase = BelowCase { key: %s, n: %s, value: %s, draws: %d, next_after: %s };\n" % (
        rs_str(r["key_hex"]), u64(r["n"]), u64(r["value"]), r["draws"], u64(r["next_u64_after"])))
    L.append("/// `(domain, seed_hex, index, key_hex)`.\ntype Tuple = (&'static str, &'static str, u64, &'static str);\n")
    L.append("const BOUNDARY: &[(Tuple, Tuple)] = &[")
    for a, b in j["boundary_pairs"]:
        f = lambda d: "(%s, %s, %s, %s)" % (rs_str(d["domain"]), rs_str(d["seed_hex"]), u64(d["index"]), rs_str(d["key_hex"]))
        L.append("(%s, %s)," % (f(a), f(b)))
    L.append("];\n")
    L.append("""#[test]
fn protocol_tag_is_pinned() {
    assert_eq!(PROTOCOL_TAG, b"keyword-pir/v1");
}

#[test]
fn shake128_primitive_kats() {
    for (msg, out) in SHAKE_RAW {
        let want = unhex(out);
        assert_eq!(shake(&unhex(msg), want.len()), want);
    }
}

#[test]
fn xof_vectors() {
    for c in XOF_CASES {
        let want = unhex(c.out);
        let got = stream(c.domain, &seed(c.seed), c.index, &unhex(c.key), want.len());
        assert_eq!(got, want, "case {}", c.name);
    }
}

/// The documented byte layout, built by hand from the raw primitive.
#[test]
fn xof_matches_documented_layout() {
    for c in XOF_CASES {
        let key = unhex(c.key);
        let mut msg = Vec::new();
        msg.extend_from_slice(b"keyword-pir/v1");
        msg.extend_from_slice(&(c.domain.len() as u64).to_le_bytes());
        msg.extend_from_slice(c.domain.as_bytes());
        msg.extend_from_slice(&unhex(c.seed));
        msg.extend_from_slice(&c.index.to_le_bytes());
        msg.extend_from_slice(&(key.len() as u64).to_le_bytes());
        msg.extend_from_slice(&key);
        let want = unhex(c.out);
        assert_eq!(shake(&msg, want.len()), want, "case {}", c.name);
    }
}

/// Reading in pieces equals reading at once.
#[test]
fn xof_reads_are_a_stream() {
    let s = seed(SEED_SEQ);
    let whole = stream("ribbon/band", &s, 0, b"key", 400);
    let mut x = Xof::new("ribbon/band", &s, 0, b"key");
    let mut parts = Vec::new();
    for n in [1usize, 7, 160, 1, 231] {
        let mut b = vec![0u8; n];
        x.read(&mut b);
        parts.extend_from_slice(&b);
    }
    assert_eq!(parts, whole);
}

#[test]
fn field_boundaries_are_unambiguous() {
    let outs: Vec<_> = BOUNDARY
        .iter()
        .map(|(a, b)| {
            let sa = stream(a.0, &seed(a.1), a.2, &unhex(a.3), 32);
            let sb = stream(b.0, &seed(b.1), b.2, &unhex(b.3), 32);
            (sa, sb)
        })
        .collect();
    for (sa, sb) in outs {
        assert_ne!(sa, sb);
    }
}

#[test]
fn master_from_u64_vectors() {
    for (x, want) in MASTER_FROM_U64 {
        assert_eq!(master_from_u64(*x), seed(want), "x = {x}");
    }
}

#[test]
fn derive_vectors() {
    let m = master_from_u64(1);
    assert_eq!(m, seed(MASTER_1));
    for (label, want) in DERIVE {
        assert_eq!(derive_seed(&m, label), seed(want), "label {label:?}");
        assert_ne!(derive_seed_indexed(&m, label, 0), seed(want), "label {label:?}");
    }
}

#[test]
fn derive_indexed_vectors() {
    let m = master_from_u64(1);
    for (label, index, want) in DERIVE_INDEXED {
        assert_eq!(derive_seed_indexed(&m, label, *index), seed(want), "{label:?} {index}");
    }
}

#[test]
fn derive_chain_vector() {
    let m = master_from_u64(1);
    let part = derive_seed(&m, "part");
    assert_eq!(derive_seed_indexed(&part, "lane", 5), seed(DERIVE_CHAIN));
}

#[test]
fn derive_separates_labels_and_indices() {
    let m = master_from_u64(1);
    assert_ne!(derive_seed(&m, "a"), derive_seed(&m, "b"));
    assert_ne!(derive_seed_indexed(&m, "a", 0), derive_seed_indexed(&m, "a", 1));
    assert_ne!(derive_seed(&m, ""), m);
}

#[test]
fn fingerprint_vectors() {
    let s = seed(SEED_SEQ);
    for (key, bits, want) in FINGERPRINTS {
        assert_eq!(fingerprint(&s, &unhex(key), *bits), Ok(*want), "key {key} bits {bits}");
    }
}

#[test]
fn fingerprint_rejects_bad_widths() {
    let s = seed(SEED_SEQ);
    assert_eq!(fingerprint(&s, b"k", 0), Err(HashError::FingerprintBitsOutOfRange { got: 0 }));
    assert_eq!(fingerprint(&s, b"k", 65), Err(HashError::FingerprintBitsOutOfRange { got: 65 }));
}

#[test]
fn hash_u64_vectors() {
    let s = seed(SEED_SEQ);
    for (domain, index, key, want) in HASH_U64 {
        assert_eq!(hash_u64(domain, &s, *index, &unhex(key)), *want, "domain {domain:?}");
    }
}

fn check_below(c: &BelowCase) {
    let s = seed(SEED_SEQ);
    let key = unhex(c.key);
    assert_eq!(hash_below("test/range", &s, 0, &key, c.n), Ok(c.value), "n = {}", c.n);
    // Stream position afterwards pins the number of words `below` consumed.
    let mut x = Xof::new("test/range", &s, 0, &key);
    assert_eq!(x.below(c.n), Ok(c.value));
    assert_eq!(x.next_u64(), c.next_after, "draws = {}", c.draws);
}

#[test]
fn hash_below_vectors() {
    for c in BELOW {
        check_below(c);
        assert!(c.value < c.n);
    }
}

#[test]
fn below_rejection_vector() {
    const _: () = assert!(BELOW_REJECTION.draws >= 2);
    check_below(&BELOW_REJECTION);
}

#[test]
fn below_zero_is_an_error() {
    let s = seed(SEED_SEQ);
    assert_eq!(hash_below("test/range", &s, 0, b"", 0), Err(HashError::EmptyRange));
    assert_eq!(Xof::new("test/range", &s, 0, b"").below(0), Err(HashError::EmptyRange));
}
""")
    return "\n".join(L)


def emit_codec_rs(c):
    L = [HEADER_CODEC]
    L.append("""//! Known-answer tests for `PayloadCodec` (04 section 6; D6, D56).
//! Bit-stream rule: low `f` bits of the fingerprint LSB first, then every value
//! byte LSB first, then zero padding up to `w * kappa` bits; cell `j` holds
//! stream bits `[j * kappa, (j + 1) * kappa)`. API:
//! `PayloadCodec::{new(f, value_bytes, PlainSpace), width, padding_bits, encode,
//! fingerprint, value_into}`, `PlainSpace::pow2(kappa)`, and `Wire`.

use keyword_pir_core::{PayloadCodec, PlainSpace, Wire};

fn unhex(s: &str) -> Vec<u8> {
    assert!(s.len() % 2 == 0);
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

fn codec(f: u32, vb: u32, kappa: u32) -> PayloadCodec {
    PayloadCodec::new(f, vb, PlainSpace::pow2(kappa).expect("kappa")).expect("codec")
}

fn fnv1a64(cells: &[u16]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for c in cells {
        for b in c.to_le_bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

struct Small {
    f: u32,
    vb: u32,
    kappa: u32,
    fp: u64,
    value: &'static str,
    cells: &'static [u16],
}

struct Big {
    f: u32,
    vb: u32,
    kappa: u32,
    w: u32,
    fp: u64,
    fnv: u64,
    first: [u16; 4],
    last: [u16; 4],
}

/// Decoding a truncated slice zero-extends: never panics, high bits read as 0.
struct Short {
    keep: usize,
    dec_fp: u64,
    dec_value: &'static str,
}
""")
    L.append("const SMALL: &[Small] = &[")
    for r in c["small"]:
        L.append("Small { f: %d, vb: %d, kappa: %d, fp: %s, value: %s, cells: &[%s] }," % (
            r["f"], r["vb"], r["kappa"], u64(r["fp"]), rs_str(r["value_hex"]), ", ".join(map(str, r["cells"]))))
    L.append("];\n")
    L.append("const BIG: &[Big] = &[")
    for r in c["big"]:
        L.append("Big { f: %d, vb: %d, kappa: %d, w: %d, fp: %s, fnv: %s, first: %s, last: %s }," % (
            r["f"], r["vb"], r["kappa"], r["w"], u64(r["fp"]), u64(r["fnv1a64"]),
            r["first"], r["last"]))
    L.append("];\n")
    s0 = c["short"][0]
    L.append("/// Codec (f, vb, kappa) = (%d, %d, %d), fp = %s, value = %s" % (s0["f"], s0["vb"], s0["kappa"], u64(s0["fp"]), s0["value_hex"]))
    L.append("const SHORT_FP: u64 = %s;" % u64(s0["fp"]))
    L.append("const SHORT_VALUE: &str = %s;" % rs_str(s0["value_hex"]))
    L.append("const SHORT: &[Short] = &[")
    for r in c["short"]:
        L.append("Short { keep: %d, dec_fp: %s, dec_value: %s }," % (r["keep"], u64(r["dec_fp"]), rs_str(r["dec_value_hex"])))
    L.append("];\n")
    L.append("/// (f, value_bytes, kappa, w, wire bytes: four u32 LE)")
    L.append("const WIRE: &[(u32, u32, u32, u32, &str)] = &[")
    for r in c["wire"]:
        L.append("(%d, %d, %d, %d, %s)," % (r["f"], r["vb"], r["kappa"], r["w"], rs_str(r["hex"])))
    L.append("];\n")
    L.append("""#[test]
fn paper_widths_235_918() {
    assert_eq!(codec(64, 256, 9).width(), 235);
    assert_eq!(codec(64, 256, 9).padding_bits(), 3);
    assert_eq!(codec(64, 1024, 9).width(), 918);
    assert_eq!(codec(64, 1024, 9).padding_bits(), 6);
    assert_eq!(codec(64, 1024, 8).width(), 1032);
}

#[test]
fn small_vectors_encode_and_decode() {
    for v in SMALL {
        let c = codec(v.f, v.vb, v.kappa);
        let value = unhex(v.value);
        assert_eq!(c.width() as usize, v.cells.len());
        let mut out = vec![0u16; v.cells.len()];
        c.encode(v.fp, &value, &mut out).expect("encode");
        assert_eq!(out, v.cells, "f={} vb={} kappa={} fp={:#x}", v.f, v.vb, v.kappa, v.fp);
        assert!(out.iter().all(|&x| u32::from(x) < (1u32 << v.kappa)));
        let mask = if v.f == 64 { u64::MAX } else { (1u64 << v.f) - 1 };
        assert_eq!(c.fingerprint(&out), v.fp & mask);
        let mut dec = vec![0u8; v.vb as usize];
        c.value_into(&out, &mut dec);
        assert_eq!(dec, value);
    }
}

#[test]
fn big_vectors() {
    for v in BIG {
        let c = codec(v.f, v.vb, v.kappa);
        assert_eq!(c.width(), v.w);
        let value: Vec<u8> = (0..v.vb as usize).map(|i| ((i * 7 + 3) & 255) as u8).collect();
        let mut out = vec![0u16; v.w as usize];
        c.encode(v.fp, &value, &mut out).expect("encode");
        assert_eq!(out[..4], v.first);
        assert_eq!(out[out.len() - 4..], v.last);
        assert_eq!(fnv1a64(&out), v.fnv);
    }
}

#[test]
fn decode_zero_extends_short_slices() {
    let c = codec(37, 11, 7);
    let value = unhex(SHORT_VALUE);
    let mut full = vec![0u16; c.width() as usize];
    c.encode(SHORT_FP, &value, &mut full).expect("encode");
    for s in SHORT {
        let cells = &full[..s.keep];
        assert_eq!(c.fingerprint(cells), s.dec_fp, "keep {}", s.keep);
        let mut dec = vec![0u8; 11];
        c.value_into(cells, &mut dec);
        assert_eq!(dec, unhex(s.dec_value), "keep {}", s.keep);
    }
    // Longer than w: extra cells are ignored.
    let mut long = full.clone();
    long.extend([0x7f, 0x7f, 0x7f]);
    assert_eq!(c.fingerprint(&long), c.fingerprint(&full));
}

#[test]
fn encode_rejects_bad_lengths() {
    let c = codec(64, 8, 9);
    let mut out = vec![0u16; c.width() as usize];
    assert!(c.encode(0, &[0u8; 7], &mut out).is_err());
    let short = out.len() - 1;
    assert!(c.encode(0, &[0u8; 8], &mut out[..short]).is_err());
}

#[test]
fn new_rejects_bad_parameters() {
    let sp = |k| PlainSpace::pow2(k).expect("kappa");
    assert!(PayloadCodec::new(0, 8, sp(9)).is_err());
    assert!(PayloadCodec::new(65, 8, sp(9)).is_err());
    assert!(PayloadCodec::new(64, 8, sp(16)).is_ok());
    assert!(PayloadCodec::new(1, 0, sp(1)).is_ok());
    assert!(PlainSpace::pow2(0).is_err());
    assert!(PlainSpace::pow2(17).is_err());
}

#[test]
fn wire_is_sixteen_bytes() {
    for &(f, vb, kappa, w, hex) in WIRE {
        let c = codec(f, vb, kappa);
        assert_eq!(c.width(), w);
        assert_eq!(c.to_bytes(), unhex(hex));
        assert_eq!(c.payload_len(), 16);
        assert_eq!(c.encoded_len(), 16);
        assert_eq!(PayloadCodec::from_bytes(&unhex(hex)).expect("decode"), c);
    }
}

#[test]
fn wire_decode_revalidates() {
    let (_, _, _, _, hex) = WIRE[0];
    let good = unhex(hex);
    // wrong w
    let mut bad = good.clone();
    bad[12] ^= 1;
    assert!(PayloadCodec::from_bytes(&bad).is_err());
    // kappa 0 and 17
    for k in [0u8, 17] {
        let mut bad = good.clone();
        bad[8] = k;
        assert!(PayloadCodec::from_bytes(&bad).is_err());
    }
    // f = 0 and 65
    for f in [0u8, 65] {
        let mut bad = good.clone();
        bad[0] = f;
        assert!(PayloadCodec::from_bytes(&bad).is_err());
    }
    // truncated and trailing bytes
    assert!(PayloadCodec::from_bytes(&good[..15]).is_err());
    let mut long = good.clone();
    long.push(0);
    assert!(PayloadCodec::from_bytes(&long).is_err());
}
""")
    return "\n".join(L)


if __name__ == "__main__":
    j = build()
    c = build_codec()
    core_tests = os.path.normpath(os.path.join(HERE, "..", "..", "..", "core", "tests"))
    json.dump({"hash": j, "codec": c}, open(os.path.join(HERE, "kats.json"), "w"), indent=1)
    outs = [
        (os.path.join(HERE, "..", "kat.rs"), emit_hash_rs(j)),
        (os.path.join(core_tests, "codec_kat.rs"), emit_codec_rs(c)),
    ]
    for path, text in outs:
        open(path, "w").write(text)
    # the committed files are rustfmt output; rustfmt finds rustfmt.toml from the file's directory
    subprocess.run(["rustfmt", "--edition", "2024"] + [p for p, _ in outs], check=True)
    print("wrote kats.json, ../kat.rs, core/tests/codec_kat.rs")
