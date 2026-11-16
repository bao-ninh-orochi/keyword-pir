#!/usr/bin/env python3
"""Clopper-Pearson reference table for keyword-pir-testkit.

Pure standard library (decimal + fractions + math): mpmath/scipy are NOT needed.

Convention (`docs/testing.md`): `alpha` is per side. For k successes in n trials
    lo(k, n, a) = p with P(Bin(n,p) >= k) = a       (lo = 0 for k = 0)
    hi(k, n, a) = p with P(Bin(n,p) <= k) = a       (hi = 1 for k = n)
so that k = 0 gives hi = 1 - a^(1/n) and k = n gives lo = a^(1/n), the two closed forms
of the unit tests. Equivalently lo solves I_p(k, n-k+1) = a and hi solves I_p(k+1, n-k) = 1-a
(regularised incomplete beta).

Method: float bisection in log space to bracket, then Newton in 50-digit Decimal on the
regularised incomplete beta (Lentz continued fraction, Stirling log-gamma). Self-tests
compare against exact binomial tail sums for small n.

Outputs (in crates/dev/testkit/tests/data, or --out DIR, created if missing):
    cp_table.csv     tag,k,n,alpha,lo,hi        (20 significant digits; committed)
    power_table.csv  design power rule: for each (n, claim) the critical count and the
                     detection probability against a factor-2 excess (`docs/testing.md`);
                     a design aid, not committed.
Usage: python3 gen_cp.py [--out DIR] [--check]
    --check  run the self-tests, then regenerate cp_table.csv in memory and fail unless it
             is byte-identical to the committed crates/dev/testkit/tests/data/cp_table.csv.
The self-tests are explicit checks, not `assert`s, so `python3 -O` keeps them.
"""
import math
import os
import sys
from decimal import Decimal as D, getcontext
from fractions import Fraction

getcontext().prec = 60
ALPHA = D("1e-6")
EPS = D("1e-52")

# ---------- Decimal special functions ----------
def _pi():
    getcontext().prec += 5
    # Machin: pi = 16 atan(1/5) - 4 atan(1/239)
    def atan_inv(x):
        x = D(x); s = t = 1 / x; x2 = x * x; n = 1; sign = -1
        while True:
            t /= x2; n += 2; term = t / n
            if term < D(10) ** (-(getcontext().prec + 2)): break
            s += sign * term; sign = -sign
        return s
    p = 16 * atan_inv(5) - 4 * atan_inv(239)
    getcontext().prec -= 5
    return +p
PI = _pi()

def _bernoulli(m):  # B_2, B_4, ..., B_2m as Fractions
    B = [Fraction(0)] * (2 * m + 1); B[0] = Fraction(1)
    for n in range(1, 2 * m + 1):
        B[n] = -sum(math.comb(n + 1, j) * B[j] for j in range(n)) / (n + 1)
    return [B[2 * k] for k in range(1, m + 1)]
BERN = _bernoulli(20)

def lgamma_dec(x):
    x = D(x); acc = D(0)
    while x < 80:
        acc += x.ln(); x += 1
    s = (x - D("0.5")) * x.ln() - x + (2 * PI).ln() / 2
    xp = x
    for k, b in enumerate(BERN, start=1):
        s += D(b.numerator) / D(b.denominator) / (2 * k * (2 * k - 1)) / xp
        xp *= x * x
    return s - acc

def lnbeta_dec(a, b):
    return lgamma_dec(a) + lgamma_dec(b) - lgamma_dec(a + b)

def _cf_dec(x, a, b):
    tiny = D("1e-300"); qab = a + b; qap = a + 1; qam = a - 1
    c = D(1); d = 1 - qab * x / qap
    d = tiny if abs(d) < tiny else d
    d = 1 / d; h = d
    m = 1
    while m < 200000:
        m2 = 2 * m
        aa = m * (b - m) * x / ((qam + m2) * (a + m2))
        d = 1 + aa * d; d = tiny if abs(d) < tiny else d
        c = 1 + aa / c; c = tiny if abs(c) < tiny else c
        d = 1 / d; h *= d * c
        aa = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2))
        d = 1 + aa * d; d = tiny if abs(d) < tiny else d
        c = 1 + aa / c; c = tiny if abs(c) < tiny else c
        d = 1 / d; de = d * c; h *= de
        if abs(de - 1) < EPS: return h
        m += 1
    raise RuntimeError("beta CF did not converge")

def ibeta_dec(x, a, b):
    """Regularised incomplete beta I_x(a,b), Decimal."""
    x, a, b = D(x), D(a), D(b)
    if x <= 0: return D(0)
    if x >= 1: return D(1)
    if x > (a + 1) / (a + b + 2):
        return 1 - ibeta_dec(1 - x, b, a)
    front = (a * x.ln() + b * (1 - x).ln() - lnbeta_dec(a, b)).exp() / a
    return front * _cf_dec(x, a, b)

def dens_dec(x, a, b):
    x, a, b = D(x), D(a), D(b)
    return ((a - 1) * x.ln() + (b - 1) * (1 - x).ln() - lnbeta_dec(a, b)).exp()

# ---------- float helpers (bracketing, power table) ----------
def _cf_f(x, a, b):
    tiny = 1e-300; qab = a + b; qap = a + 1; qam = a - 1
    c = 1.0; d = 1 - qab * x / qap
    d = tiny if abs(d) < tiny else d
    d = 1 / d; h = d
    for m in range(1, 200000):
        m2 = 2 * m
        aa = m * (b - m) * x / ((qam + m2) * (a + m2))
        d = 1 + aa * d; d = tiny if abs(d) < tiny else d
        c = 1 + aa / c; c = tiny if abs(c) < tiny else c
        d = 1 / d; h *= d * c
        aa = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2))
        d = 1 + aa * d; d = tiny if abs(d) < tiny else d
        c = 1 + aa / c; c = tiny if abs(c) < tiny else c
        d = 1 / d; de = d * c; h *= de
        if abs(de - 1) < 1e-15: return h
    raise RuntimeError("float CF did not converge")

def ibeta_f(x, a, b):
    if x <= 0: return 0.0
    if x >= 1: return 1.0
    if x > (a + 1) / (a + b + 2):
        return 1.0 - ibeta_f(1 - x, b, a)
    lb = math.lgamma(a) + math.lgamma(b) - math.lgamma(a + b)
    return math.exp(a * math.log(x) + b * math.log1p(-x) - lb) / a * _cf_f(x, a, b)

def tail_ge(k, n, p):   # P(Bin(n,p) >= k)
    if k <= 0: return 1.0
    if k > n: return 0.0
    return ibeta_f(p, k, n - k + 1)

# ---------- Clopper-Pearson ----------
def _solve(a, b, target, increasing_in_x, k_for_log=None):
    """x in (0,1) with I_x(a,b) = target, I increasing. Float bisection in log space, Decimal Newton."""
    lo, hi = -300.0, 0.0   # ln x
    for _ in range(200):
        mid = (lo + hi) / 2
        x = math.exp(mid)
        if ibeta_f(x, a, b) < float(target): lo = mid
        else: hi = mid
    x = D(math.exp((lo + hi) / 2))
    for _ in range(6):
        r = ibeta_dec(x, a, b) - target
        step = r / dens_dec(x, a, b)
        x -= step
        if abs(step) < abs(x) * D("1e-45"): break
    res = abs(ibeta_dec(x, a, b) - target) / target
    _require(res < D("1e-35"), ("beta inversion residual", a, b, target, res))
    return x

def clopper_pearson(k, n, alpha=ALPHA):
    alpha = D(alpha)
    if k == 0: lo = D(0)
    elif k == n: lo = alpha ** (D(1) / n)
    else: lo = _solve(k, n - k + 1, alpha, True)
    if k == n: hi = D(1)
    elif k == 0: hi = 1 - alpha ** (D(1) / n)
    else: hi = _solve(k + 1, n - k, 1 - alpha, True)
    return lo, hi

# ---------- self tests ----------
def exact_tail_ge(k, n, p):  # exact Decimal binomial tail, small n
    p = D(p); q = 1 - p
    return sum(D(math.comb(n, j)) * p ** j * q ** (n - j) for j in range(k, n + 1))

def _require(cond, what):
    """Like `assert`, but not removed by `python -O`."""
    if not cond:
        raise AssertionError(what)

def self_test():
    for n in (1, 2, 7, 30, 200):
        for k in sorted({0, 1, n // 2, n - 1, n}):
            if k < 0 or k > n: continue
            lo, hi = clopper_pearson(k, n)
            if k > 0:
                _require(abs(exact_tail_ge(k, n, lo) - ALPHA) / ALPHA < D("1e-30"), ("lo", k, n))
            if k < n:
                _require(abs((1 - exact_tail_ge(k + 1, n, hi)) - ALPHA) / ALPHA < D("1e-30"), ("hi", k, n))
    lo, hi = clopper_pearson(0, 1000); _require(abs(hi - (1 - ALPHA ** (D(1) / 1000))) < D("1e-50"), "k = 0 closed form")
    lo, hi = clopper_pearson(1000, 1000); _require(abs(lo - ALPHA ** (D(1) / 1000)) < D("1e-50"), "k = n closed form")
    lo, _ = clopper_pearson(1, 1); _require(abs(lo - ALPHA) < D("1e-50"), "I_x(1,1) = x")

# ---------- the table ----------
def rows():
    out, seen = [], set()
    def add(tag, k, n):
        if (k, n) not in seen and 0 <= k <= n:
            seen.add((k, n)); out.append((tag, k, n))
    # design triples first (they must be in the table)
    for n, tag in ((2**15, "fp_tiny_f10"), (2**19, "fp_small_f10"), (2**23, "fp_heavy_f10")):
        for num, den in ((1, 1024),):  # BFF / hash-lane: 2^-10
            e = n * num // den
            for k in (0, e // 2, e - 1, e, e + 1, 2 * e):
                add(tag, k, n)
        for L in (2, 4, 8, 16):          # any-lane L 2^-10
            e = n * L // 1024
            for k in (e, 2 * e):
                add(tag + f"_L{L}", k, n)
    for k in (0, 1, 2, 3, 136, 137, 160, 200, 274):
        add("anylane_decode_fail_m20000_L8", k, 20000)       # (L-1) 2^-10 * 20000 = 136.7
    for n in (2**14,):
        for dpi in (0.02, 0.05):
            e = int(n * dpi)
            for k in (0, e // 2, e - 1, e, e + 1, int(e * 1.25), 2 * e):
                add(f"bound_comp_delta{dpi}", k, n)
        for L in (4, 8, 16):             # App. B: P(all 3 probes in one lane) ~ L^-2
            e = n // (L * L)
            for k in (e - 1, e, e + 1, 2 * e):
                add(f"appb_L{L}", k, n)
        e = n // 128                      # noisy-LWE toy, log2 delta ~ -7
        for k in (e - 1, e, e + 1, 2 * e):
            add("lwe_toy_2^-7", k, n)
    for n in (64, 256, 2000):            # present_decode: zero failures
        add("present_zero", 0, n)
    # generic grid fills up to 200
    grid_n = (1, 2, 3, 5, 10, 30, 100, 300, 1000, 4096, 16384, 65536, 2**18, 2**20)
    for n in grid_n:
        for k in sorted({0, 1, 2, 3, 5, 10, n // 100, n // 20, n // 10, n // 4, n // 2, n - 10, n - 3, n - 2, n - 1, n}):
            if len(out) >= 200: break
            add("grid", k, n)
    return out[:200]

def min_pow2_n(p):
    """Smallest power-of-two n meeting the power rule (expected >= 30, power > 0.999 vs 2p)."""
    n = 2 ** 8
    while n <= 2 ** 30:
        lo, hi = int(n * p), n
        while lo < hi:
            mid = (lo + hi) // 2
            if tail_ge(mid, n, p) < 1e-6: hi = mid
            else: lo = mid + 1
        if n * p >= 30 and tail_ge(lo, n, 2 * p) > 0.999: return n
        n *= 2
    return 0

def power_rows():
    """Power rule: expected count >= 30 and detection probability > 0.999 for a factor-2 excess."""
    res = []
    cfgs = []
    for n, tag in ((2**15, "tiny"), (2**19, "small"), (2**23, "heavy")):
        for f in (10, 8):
            for L in (1, 4, 8, 16):
                cfgs.append((f"fp_{tag}_f{f}_L{L}", n, L / 2**f))
    cfgs += [("anylane_decode_m20000_L8_f10", 20000, 7 / 1024),
             ("bound_comp_2^14_d0.02", 2**14, 0.02), ("bound_comp_2^14_d0.05", 2**14, 0.05),
             ("appb_L4", 2**14, 1 / 16), ("appb_L8", 2**14, 1 / 64), ("appb_L16", 2**14, 1 / 256),
             ("lwe_toy_2^-7", 2**14, 2**-7)]
    for tag, n, p in cfgs:
        if 2 * p >= 1: continue
        exp = n * p
        lo, hi = int(max(0, exp)), n          # smallest k with P(X>=k | p) < alpha  <=> lower bound > p
        while lo < hi:
            mid = (lo + hi) // 2
            if tail_ge(mid, n, p) < 1e-6: hi = mid
            else: lo = mid + 1
        kc = lo
        power = tail_ge(kc, n, 2 * p)
        # rate_in([claim/4, claim]) catches "never compared": X = 0 gives hi < claim/4 ?
        hi0 = 1 - 1e-6 ** (1.0 / n)
        res.append((tag, n, p, exp, kc, power, hi0 < p / 4, exp >= 30 and power > 0.999, min_pow2_n(p)))
    return res

def cp_table_text():
    lines = ["tag,k,n,alpha,lo,hi\n"]
    for tag, k, n in rows():
        lo, hi = clopper_pearson(k, n)
        fmt = lambda v: "0" if v == 0 else f"{v:.20e}"
        lines.append(f"{tag},{k},{n},1e-6,{fmt(lo)},{fmt(hi)}\n")
    return "".join(lines)

def power_table_text():
    lines = ["tag,n,claim,expected,k_crit,power_factor2,rate0_caught_by_quarter_claim,admitted,min_pow2_n\n"]
    for tag, n, p, exp, kc, pw, c0, ok, mn in power_rows():
        lines.append(f"{tag},{n},{p:.10g},{exp:.6g},{kc},{pw:.6f},{str(c0).lower()},{str(ok).lower()},{mn}\n")
    return "".join(lines)

def main():
    here = os.path.dirname(os.path.abspath(__file__))
    data = os.path.normpath(os.path.join(here, "..", "..", "crates", "dev", "testkit", "tests", "data"))
    out = data
    args = sys.argv[1:]
    if "--out" in args:
        i = args.index("--out")
        if i + 1 >= len(args):
            sys.exit("gen_cp.py: --out needs a DIR")
        out = args[i + 1]
    self_test()
    if "--check" in args:
        committed = os.path.join(data, "cp_table.csv")
        if not os.path.isfile(committed):
            sys.exit(f"gen_cp.py: {committed} does not exist")
        with open(committed, newline="") as fh:
            have = fh.read()
        if have != cp_table_text():
            sys.exit(f"gen_cp.py: {committed} differs from the regenerated table")
        print("self-test ok; cp_table.csv is up to date")
        return
    os.makedirs(out, exist_ok=True)
    with open(os.path.join(out, "cp_table.csv"), "w", newline="") as fh:
        fh.write(cp_table_text())
    with open(os.path.join(out, "power_table.csv"), "w", newline="") as fh:
        fh.write(power_table_text())

if __name__ == "__main__":
    main()
