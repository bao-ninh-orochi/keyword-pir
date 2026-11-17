#!/usr/bin/env python3
"""Lattice-security estimates for every lattice parameter set shipped by keyword-pir (yardstick P10).

Yardstick (P10): the FULL lattice estimator, minimum over all attacks under the estimator's default cost model
(RC.MATZOV, GSA), must be >= 128 bits; margin rule: choose the smallest grid value giving >= 128.5.
Core-SVP (RC.ADPS16, 0.292*beta, `LWE.estimate.rough`) is printed next to it but is NOT the gate.

Run with the Sage interpreter (see README.md):
    LATTICE_ESTIMATOR=/path/to/lattice-estimator  sage -python estimate.py [--list] [--only a,b] [--json out.json]
    ... estimate.py --no-shipped --custom '{"name":"x","n":2048,"q":66974689739603969,"xs":{"t":"sparse","p":256,"m":256},
                               "xe":{"t":"dg","std":2.553},"m":"oo"}'
Distribution specs: {"t":"dg","std":s} | {"t":"sparse","p":P,"m":M} (P coefficients +1, M coefficients -1) |
                    {"t":"unif","a":A,"b":B} (inclusive; ternary = unif -1..1) | {"t":"unifmod","q":Q}.
A discrete Gaussian of "width" w (Spiral, Respire, YPIR papers: rho_w(x)=exp(-pi x^2/w^2)) has std w/sqrt(2 pi).
"""
import argparse, json, multiprocessing as mp, os, subprocess, sys, time
from math import pi, sqrt

EST_COMMIT = "7d59f866655362ea8eab803dbc833710c2bc362a"
MARGIN_TARGET, GATE = 128.5, 128.0
Q1 = 268369921 * 249561089                      # Spiral / Respire / YPIR main modulus (~2^55.9)
std = lambda width: width / sqrt(2 * pi)
DG = lambda s: {"t": "dg", "std": s}
TERN = {"t": "unif", "a": -1, "b": 1}
U = lambda a, b: {"t": "unif", "a": a, "b": b}
SP = lambda p, m: {"t": "sparse", "p": p, "m": m}

# ---------------------------------------------------------------- the shipped sets (edit CHOSEN values here only)
SETS = [
  dict(name="frodopir_n1566", n=1566, q=2**32, xs=TERN, xe=TERN, m=2**20,
       src="keyword-pir crates/pir/lwe: n=1566, q=2^32, ternary secret and error. NOTE: bounded noise, Arora-Ge limits m on one secret to <= 2^24 (S0 report 3.4)"),
  dict(name="simplepir_n1275", n=1275, q=2**32, xs=DG(6.4), xe=DG(6.4), m=2**16,
       src="keyword-pir crates/pir/lwe SimplePIR default: n=1275, q=2^32, uniform secret estimated as normal form, error std 6.4 (SimplePIR.pdf 4.2)"),
  dict(name="doublepir_n1088", n=1088, q=2**32, xs=DG(6.4), xe=DG(6.4), m=2**17,
       src="DoublePIR first level: m = 65536 rows (>= 64 n), n chosen by the margin rule (S0 follow-up)"),
  dict(name="respire_ring1_std4.5", n=2048, q=Q1, xs=U(-7, 7), xe=DG(4.5), m="oo",
       src="Respire ring 1: d1=2048, q1=Q1, secret U[-7,7] (paper; the code samples [-7,6], same estimate), error std 4.5 (width 11.28); the threshold std 4.3 is in results.md 2.1"),
  dict(name="respire_vec_std4.5", n=2048, q=Q1, xs=DG(4.5), xe=DG(4.5), m="oo",
       src="Respire vectorisation key: secret and error DG std 4.5 (presets.rs ties SECRET_WIDTH_VEC to ERROR_WIDTH_VEC); the threshold std 4.3 is in results.md 2.2"),
  dict(name="respire_ring2_d512_std110.0", n=512, q=16760833, xs=DG(110.0), xe=DG(110.0), m="oo",
       src="Respire ring 2 single query: d2=512, q2=16760833, secret and error DG std 110.0 (width 275.7); the compression key the code builds is this instance with D1/D2 times the samples; the threshold std 106 is in results.md 2.3"),
  dict(name="respire_ring2_d2048_q249857", n=2048, q=249857, xs=DG(std(2.001)), xe=DG(std(2.001)), m="oo",
       src="Respire batch ring 2: d2=2048, q2=249857, width 2.001 (refs/respire respire_harness.rs:106-108)"),
  dict(name="spiral_d4096_sp256", n=4096, q=Q1, xs=SP(256, 256), xe=DG(std(6.4)), m="oo",
       src="Spiral: ring d=4096, q=268369921*249561089, error width 6.4 (std 2.553), sparse ternary 256/256 (the S0 row v_sp_ii_d4096_sp256); at d=2048 the same set gives 118.3 (FAIL)"),
  dict(name="ypir_sp", n=2048, q=Q1, xs=DG(6.4), xe=DG(6.4), m="oo",
       src="YPIR+SP (P16): d=2048, q=Q1, the reference's error width 16.042421 (std 6.4) and the PAPER's secret, the same discrete Gaussian (Sec. 4.3); the reference code's sparse ternary 256/256 secret gives 121.35. Study: reports/Y2a-ypir-params.md, study/ypir/lattice/y2a-d2048_std6.4_Q1ref__*.json"),
  # RMS24 is not lattice based: SHAKE-256 PRF key of 256 bits, statistical failure <= 2^-128 at lambda = 178; no entry.
]

ATTACKS = ["usvp", "bdd", "bdd_hybrid", "bdd_mitm_hybrid", "dual", "dual_hybrid", "bkw", "arora-gb"]
SLOW = ("bkw", "arora-gb")

def _est_path():
    p = os.environ.get("LATTICE_ESTIMATOR") or next((c for c in ("lattice-estimator", "../lattice-estimator") if os.path.isdir(c)), None)
    if not p: sys.exit("set LATTICE_ESTIMATOR=/path/to/malb/lattice-estimator (commit %s)" % EST_COMMIT)
    return os.path.abspath(p)

def _commit(p):
    try: return subprocess.check_output(["git", "-C", p, "rev-parse", "HEAD"], text=True).strip()
    except Exception: return "unknown"

def _load(path):
    sys.path.insert(0, path)
    global oo, log, ND, LWE, RC, red_cost_model_default, red_shape_model_default, ATT
    from sage.all import oo, log
    from estimator import ND, LWE, RC
    from estimator.lwe import (primal_usvp, primal_bdd, primal_hybrid, coded_bkw, dual, dual_hybrid, guess_composition,
                               arora_gb, red_cost_model_default, red_shape_model_default)
    rc, rs = red_cost_model_default, red_shape_model_default
    ATT = {
      "usvp": lambda N: primal_usvp(N, red_cost_model=rc, red_shape_model=rs),
      "bdd": lambda N: primal_bdd(N, red_cost_model=rc, red_shape_model=rs),
      "bdd_hybrid": lambda N: primal_hybrid(N, mitm=False, babai=False, red_cost_model=rc, red_shape_model=rs),
      "bdd_mitm_hybrid": lambda N: primal_hybrid(N, mitm=True, babai=True, red_cost_model=rc, red_shape_model=rs),
      "dual": lambda N: dual(N, red_cost_model=rc),
      "dual_hybrid": lambda N: dual_hybrid(N, red_cost_model=rc),
      "bkw": lambda N: coded_bkw(N),
      "arora-gb": lambda N: guess_composition(arora_gb)(N),
    }

def _dist(d):
    t = d["t"]
    if t == "dg": return ND.DiscreteGaussian(d["std"])
    if t == "sparse": return ND.SparseTernary(d["p"], d["m"])
    if t == "unif": return ND.Uniform(d["a"], d["b"])
    if t == "unifmod": return ND.UniformMod(d["q"])
    raise ValueError(t)

def _params(s):
    return LWE.Parameters(n=s["n"], q=s["q"], Xs=_dist(s["xs"]), Xe=_dist(s["xe"]), m=oo if s["m"] == "oo" else int(s["m"]), tag=s["name"])

def _child(q, s, attack):
    try:
        P = _params(s)
        if attack == "rough":
            r = LWE.estimate.rough(P, quiet=True)
            q.put({k: dict(rop=None if v["rop"] == oo else float(log(v["rop"], 2)), beta=v.get("beta")) for k, v in r.items()})
        else:
            v = ATT[attack](P.normalize())
            q.put(dict(rop=None if v["rop"] == oo else float(log(v["rop"], 2)), beta=v.get("beta")))
    except Exception as e:
        q.put({"error": f"{type(e).__name__}: {e}"})

def run_one(s, attack, timeout):
    q = mp.Queue(); p = mp.Process(target=_child, args=(q, s, attack)); p.start(); p.join(timeout)
    if p.is_alive():
        p.terminate(); p.join(); return {"error": "TIMEOUT"}
    return q.get() if not q.empty() else {"error": "no result"}

def evaluate(s, timeout, slow_timeout, skip_slow):
    res = {}
    for a in ATTACKS:
        if a in SLOW and skip_slow: continue
        res[a] = run_one(s, a, slow_timeout if a in SLOW else timeout)
    rops = [v["rop"] for v in res.values() if v.get("rop") is not None]
    mn = min(rops) if rops else None
    rough = run_one(s, "rough", timeout)
    core = [v["rop"] for v in rough.values() if isinstance(v, dict) and v.get("rop") is not None] if "error" not in rough else []
    return dict(name=s["name"], n=s["n"], q=s["q"], m=s["m"], src=s["src"], attacks=res, min=mn,
                core_svp_min=min(core) if core else None, rough=rough)

def verdict(mn):
    if mn is None: return "n/a"
    return "PASS (>= %.1f)" % MARGIN_TARGET if mn >= MARGIN_TARGET else ("OK (>= 128, below the %.1f margin)" % MARGIN_TARGET if mn >= GATE else "FAIL (< 128)")

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--list", action="store_true"); ap.add_argument("--only", default="")
    ap.add_argument("--no-shipped", action="store_true", help="run only the --custom sets")
    ap.add_argument("--custom", action="append", default=[], help="JSON set (see docstring); repeatable")
    ap.add_argument("--json", default=""); ap.add_argument("--timeout", type=int, default=1200)
    ap.add_argument("--slow-timeout", type=int, default=60, help="cap for bkw / arora-gb (never competitive; S0 used 60 s)")
    ap.add_argument("--skip-slow", action="store_true", help="skip bkw and arora-gb (Arora-Ge matters for bounded noise at huge m: keep for Frodo)")
    a = ap.parse_args()
    mp.set_start_method("fork")   # children inherit the loaded estimator (spawn is the macOS default and would not)
    sets = [] if a.no_shipped else list(SETS)
    if a.only: sets = [s for s in sets if s["name"] in a.only.split(",")]
    sets += [dict(c, src=c.get("src", "custom")) for c in (json.loads(x) for x in a.custom)]
    if a.list:
        for s in sets: print(s["name"], s["n"], s["q"], s["m"], "|", s["src"])
        return
    path = _est_path(); c = _commit(path)
    if c != EST_COMMIT: print("WARNING: estimator commit %s differs from the reference %s; numbers may differ" % (c, EST_COMMIT), file=sys.stderr)
    _load(path)
    out = []
    for s in sets:
        t0 = time.time(); r = evaluate(s, a.timeout, a.slow_timeout, a.skip_slow); out.append(r)
        cells = " ".join("%s=%s" % (k, "%.2f" % v["rop"] if v.get("rop") is not None else v.get("error", "oo")) for k, v in r["attacks"].items())
        print("%-34s min=%s core-SVP=%s %s  [%s] (%.0fs)" % (s["name"], "%.2f" % r["min"] if r["min"] else "n/a",
              "%.1f" % r["core_svp_min"] if r["core_svp_min"] else "n/a", verdict(r["min"]), cells, time.time() - t0), flush=True)
    if a.json: json.dump(dict(estimator_commit=c, results=out), open(a.json, "w"), indent=1, default=str)

if __name__ == "__main__":
    main()
