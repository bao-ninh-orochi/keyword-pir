#!/usr/bin/env python3
"""Regenerate the synthetic inputs of the report tests (tests/report_*.rs).

Run from the repository root:  python3 crates/bench/bench/tests/fixtures/gen_fixtures.py

The values are synthetic. They are chosen so that the report prints exactly the
strings that paper/main/main.tex prints today for Tables II and III (for example
13_565_952 B -> `13\\,566`, 148_800_000 ns -> `148.8`); they are NOT measurements.
Column names come from schema/*.v1.toml, so the files cannot drift from the schema.
The golden outputs are written by `KWPIR_BLESS=1 cargo test -p keyword-pir-bench`.
"""
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "../../../../.."))
OUT = os.path.join(HERE, "synthetic")


def header(bench):
    text = open(os.path.join(ROOT, "schema", f"{bench}.v1.toml")).read()
    return re.findall(r'^name = "([^"]+)"', text, re.M)


def csv_field(s):
    return str(s).replace(",", ";")


def write(path, cols, rows):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(",".join(cols) + "\n")
        for r in rows:
            f.write(",".join(str(r.get(c, "")) for c in cols) + "\n")


RUSTC = "rustc 1.85.0 (4d91de4e4 2025-02-17)"


def prov(bench, recipe, variant, table, run_id, machine, commit="abcdef012345"):
    return {
        "bench": bench, "recipe": recipe, "variant": csv_field(variant), "config": "0123456789ab",
        "schema": f"keyword-pir/{bench}/v1", "table": table, "run_id": run_id, "git_commit": commit,
        "machine": machine, "rustc": RUSTC, "rustflags": "none", "target_features": "sse2",
        "setup_mode": "parallel" if bench == "answer" else "reference", "profile": "reference",
        "path": "typed", "insecure": 0,
    }


VM_A = ("20261012T080000Z-kwpir-a", "kwpir-a | AMD EPYC 7B12")
VM_B = ("20261013T080000Z-kwpir-b", "kwpir-b | AMD EPYC 7B12")


def answer_row(variant, table, run, **kw):
    recipe = variant.split("@")[0]
    r = prov("answer", recipe, variant, table, run[0], run[1])
    value_bytes = int(variant.split("@")[1].split(",")[0])
    r.update({
        "construction": "linear", "pir": "frodo" if recipe.endswith("-f") or recipe == "chalamet-f" or "layout" in recipe else "simple",
        "adapter": "x", "shape": "auto", "value_bytes": value_bytes, "m": 1000000, "d": "", "f": 64,
        "kappa": 9, "w": 235, "n": 1275, "rho": "", "omega": "", "lanes": 1, "beta": "", "eta": "", "l0": "",
        "cells_total": 1130496, "dev": 0, "contract": 1, "non_contract": "", "seed": f"label:keyword-pir/{recipe}",
        "pool": 64, "selfcheck_present": 16, "selfcheck_absent": 16, "sample_size": 100, "warmup_s": 3,
        "measurement_s": 5, "samples_total": 110, "answer_runs": 1, "log2_delta_pi": -45.2,
        "delta_form": "lanepir_bounds_rs", "log2_delta_r": -60.1, "log2_xi_r": -57.5, "delta_target": "",
        "basis": "pinned", "db_digest": "sha256:aa", "hint_digest": "sha256:bb", "map_bytes": 0, "public_bytes": 52,
    })
    ms = kw.pop("time_ms")
    r["answer_mean_ns"] = int(round(ms * 1e6))
    r["answer_meas_mean_ns"] = int(round(ms * 1e6))
    r["answer_min_ns"] = int(round(ms * 0.9e6))
    r["answer_max_ns"] = int(round(ms * 1.1e6))
    r["answer_stddev_ns"] = int(round(ms * 0.02e6))
    r["answer_median_ns"] = int(round(ms * 1e6))
    r["answer_meas_stddev_ns"] = int(round(ms * 0.02e6))
    r.update(kw)
    r["cells_per_run"] = r["cells_touched"]
    r["work_factor"] = f"{r['cells_touched'] / r['cells_total']:.6f}"
    r["expansion"] = r.get("expansion", f"{r['cells_total'] / 1000000:.6f}")
    return r


N = 1130496  # the 1.13 M-cell BFF of the paper
LS = dict(cells_total=1008612, rho=15282, lanes=66, n=1275, w=235, beta=128, eta=4, l0=0, f=64)
LS1K = dict(cells_total=1008000, rho=30550, lanes=33, n=1275, w=918, beta=128, eta=4, l0=0, f=64)
LF = dict(cells_total=1010104, rho=252526, lanes=4, n=1566, w=235, beta=128, eta=4, l0=4, f=64)
LF1K = dict(cells_total=1010104, rho=252526, lanes=4, n=1566, w=918, beta=128, eta=4, l0=4, f=64)


def t2_rows():
    run = VM_A
    rows = []

    # Cells of the BFF: 1.13 M at d = 3; the d = 4 settings give the ends of Table I's range (1.125, 1.156).
    cells = {("s", 256, 4): 1125000, ("f", 256, 4): 1156000}

    def kvs(v, ms, q, a, hint, d, tall, nn):
        return answer_row(v, "t2", run, time_ms=ms, query_bytes=q, answer_bytes=a, hint_bytes=hint, num_queries=d,
                          num_answers=d, cells_total=nn, cells_touched=d * nn, d=d, n=1566 if tall else 1275)

    def part(v, ms, q, a, hint, d, tall, nn):
        return answer_row(v, "t2", run, time_ms=ms, query_bytes=q, answer_bytes=a, hint_bytes=hint, num_queries=d,
                          num_answers=d, cells_total=nn, cells_touched=nn, d=d, n=1566 if tall else 1275)

    # (shape, value bytes, d): kvs ms, part ms; chosen so the ratios are 2.94..4.11, all within 5 % of d.
    ms = {
        ("s", 256, 3): (148.8, 50.4), ("s", 256, 4): (190.0, 46.2), ("f", 256, 3): (223.4, 71.1),
        ("f", 256, 4): (280.0, 70.0), ("s", 1024, 3): (583.4, 194.1), ("s", 1024, 4): (700.0, 175.0),
        ("f", 1024, 3): (735.0, 250.0), ("f", 1024, 4): (900.0, 225.0),
    }
    size = {  # (kvs query, kvs answer, kvs hint, part query, part answer, part hint)
        ("s", 256, 3): (196600, 194600, 82700000, 113100, 112800, 143800000),
        ("f", 256, 3): (13565952, 2820, 1470000, 4521984, 2820, 4420000),
    }
    for (sh, vb, d), (tk, tp) in ms.items():
        tall = sh == "f"
        s = size.get((sh, vb, d))
        if s is None:
            if tall:
                s = (13565952 * vb // 256, 2820 * vb // 256, 1470000 * vb // 256 * 4 // 4, 4521984 * 3 // d, 2820 * vb // 256, 4420000 * vb // 256)
            else:
                s = (196600 * vb // 256, 194600 * vb // 256, 82700000 * vb // 256, 113100 * vb // 256, 112800 * vb // 256, 143800000 * vb // 256)
        if (sh, vb, d) == ("s", 1024, 3):
            s = (396800, 396800, 330000000, 230000, 228000, 575000000)
        nn = cells.get((sh, vb, d), N)
        rows.append(kvs(f"kpir-kvs-{sh}@{vb},d{d}", tk, s[0], s[1], s[2], d, tall, nn))
        rows.append(part(f"ibff-{sh}@{vb},d{d}", tp, s[3], s[4], s[5], d, tall, nn))
    hom = answer_row("ibff-hom-f@256,d3", "t2", run, time_ms=71.1, query_bytes=4521984, answer_bytes=940,
                     hint_bytes=4420000, num_queries=3, num_answers=1, cells_total=N, cells_touched=N, d=3, n=1566,
                     agg_mean_ns=2500, agg_min_ns=2300, agg_max_ns=2900, agg_stddev_ns=100, agg_samples=1000)
    rows.append(hom)
    rows.append(answer_row("chalamet-layout-f@256", "t2", run, time_ms=74.1, query_bytes=4521984, answer_bytes=940,
                           hint_bytes=1470000, num_queries=1, num_answers=1, cells_total=N, cells_touched=N, n=1566))
    # D113: the AWS run adds the 1 kB rows of the two tall single-hint recipes (synthetic, 4x the 256 B sizes).
    rows.append(answer_row("ibff-hom-f@1024,d3", "t2", run, time_ms=284.4, query_bytes=4521984, answer_bytes=3760,
                           hint_bytes=17680000, num_queries=3, num_answers=1, cells_total=N, cells_touched=N, d=3,
                           n=1566, agg_mean_ns=10000, agg_min_ns=9200, agg_max_ns=11600, agg_stddev_ns=400,
                           agg_samples=1000))
    rows.append(answer_row("chalamet-layout-f@1024", "t2", run, time_ms=296.4, query_bytes=4521984, answer_bytes=3760,
                           hint_bytes=5880000, num_queries=1, num_answers=1, cells_total=N, cells_touched=N, n=1566))
    rows.append(answer_row("lanepir-s@256", "t2", run, time_ms=44.4, query_bytes=61100, answer_bytes=62000,
                           hint_bytes=79100000, num_queries=1, num_answers=1, cells_touched=LS["cells_total"], **LS))
    rows.append(answer_row("lanepir-f@256", "t2", run, time_ms=65.3, query_bytes=1010104, answer_bytes=3760,
                           hint_bytes=5890000, num_queries=1, num_answers=1, cells_touched=LF["cells_total"], **LF))
    rows.append(answer_row("lanepir-s@1024", "t2", run, time_ms=172.1, query_bytes=123000, answer_bytes=125000,
                           hint_bytes=153900000, num_queries=1, num_answers=1, cells_touched=LS1K["cells_total"], **LS1K))
    return rows


def t3_rows():
    run = VM_B
    rows = []

    def r(v, ms, q, a, hint, mp, cells, extra, **kw):
        rows.append(answer_row(v, "t3", run, time_ms=ms, query_bytes=q, answer_bytes=a, hint_bytes=hint, map_bytes=mp,
                               num_queries=1, num_answers=1, cells_total=cells, cells_touched=cells, **extra, **kw))

    sq = dict(n=1275, w=235, f=64)
    tl = dict(n=1566, w=235, f=64)
    r("kpir-index-s@256", 49.9, 61300, 72400, 92300000, 311000, 1180000, dict(sq, kappa=8, w=1032))
    r("kpir-index-s@1024", 253.9, 128500, 177500, 226300000, 311000, 1381000, dict(sq, kappa=8, w=1032))
    r("risepir-s@256", 46.0, 127100, 124100, 158200000, 0, 1049000, sq)
    r("risepir-s@1024", 175.7, 246700, 249700, 318400000, 0, 1049000, sq)
    r("lanepir-s@256", 42.9, 61100, 62000, 79100000, 0, LS["cells_total"], {k: v for k, v in LS.items() if k != "cells_total"})
    r("lanepir-s@1024", 165.0, 123000, 125000, 153900000, 0, LS1K["cells_total"], {k: v for k, v in LS1K.items() if k != "cells_total"})
    r("chalamet-f@256", 70.1, 4521984, 920, 1440000, 0, 1130000, dict(tl, f=32))
    r("chalamet-f@1024", 282.5, 4521984, 3650, 5720000, 0, 1130000, dict(tl, f=32))
    r("risepir-f@256", 62.3, 4194304, 3770, 5910000, 0, 1049000, tl)
    r("risepir-f@1024", 247.5, 4194304, 14700, 23000000, 0, 1049000, tl)
    r("lanepir-f@256", 57.8, 1010104, 3760, 5890000, 0, LF["cells_total"], {k: v for k, v in LF.items() if k != "cells_total"})
    r("lanepir-f@1024", 230.7, 1010104, 14000, 23000000, 0, LF1K["cells_total"], {k: v for k, v in LF1K.items() if k != "cells_total"})
    return rows


def params_rows():
    rows = []
    cols = header("params")
    for v, extra, table in [
        ("lanepir-s@256", dict(LS, kappa=9, sigma="6.4"), "t2"),
        ("lanepir-s@1024", dict(LS1K, kappa=9, sigma="6.4"), "t2"),
        ("lanepir-f@256", dict(LF, kappa=9, sigma=""), "t2"),
        ("lanepir-f@1024", dict(LF1K, kappa=9, sigma=""), "t3"),
        ("kpir-index-s@1024", dict(n=1275, w=1032, kappa=8, f=64, sigma="6.4", cells_total=1381000), "t3"),
        ("chalamet-f@256", dict(n=1566, w=235, kappa=9, f=32, sigma="", cells_total=1130000), "t3"),
    ]:
        recipe = v.split("@")[0]
        r = prov("params", recipe, v, table, VM_A[0], VM_A[1])
        r["setup_mode"] = "none"
        r.update({"value_bytes": int(v.split("@")[1]), "m": 1000000, "contract": 1, "dev": 0})
        r.update(extra)
        r.update({"p": 2 ** extra["kappa"], "log2_fp_present": -57.8, "log2_fp_absent": -58.2,
                  "log2_delta_col": -41.3, "log2_delta_pi": -40.5, "pin_rho": r.get("rho", ""), "pin_lanes": r.get("lanes", ""),
                  "pin_status": "ok"})
        rows.append(r)
    write(os.path.join(OUT, "params.csv"), cols, rows)


def setup_rows():
    cols = header("setup")
    totals = {
        "lanepir-s@256": (25, 33, 20, 125),   # total 203, solve/hint 0.16
        "lanepir-s@1024": (20, 30, 100, 299),  # total 449, solve/hint 0.334
        "lanepir-f@256": (15, 24.2, 14, 65.8),  # total 119, (fit+place)/total 0.329
        "lanepir-f@1024": (20, 36, 54, 150),   # total 260, solve/hint 0.36
    }
    rows = []
    for v, (fit, place, solve, hint) in totals.items():
        for trial, jit in enumerate((-0.3, 0.0, 0.3), start=1):
            r = prov("setup", v.split("@")[0], v, "setup", VM_B[0], VM_B[1])
            r.update({"value_bytes": int(v.split("@")[1]), "m": 1000000, "contract": 1, "dev": 0, "non_contract": "",
                      "trial": trial, "trials": 3, "fit_s": fit + jit, "place_s": place, "solve_s": solve,
                      "peel_s": 0, "hint_s": hint, "encode_s": fit + place + solve + jit,
                      "total_s": f"{fit + place + solve + hint + jit:.3f}", "db_digest": "sha256:aa",
                      "hint_digest": "sha256:bb", "attempts": 1, "selfcheck": "last"})
            rows.append(r)
    write(os.path.join(OUT, "setup.csv"), cols, rows)


def expansion_rows():
    cols = header("expansion")
    # figure_old.csv is a copy of paper/main/figures/data/e2_expansion.csv (2026-10-10).
    old = [l.strip().split(",") for l in open(os.path.join(HERE, "figure_old.csv")).read().strip().split("\n")][1:]
    rows = []
    for vid, name, lanes, seeds, emin, emean, emax, _, _ in old:
        emin, emean, emax = float(emin), float(emean), float(emax)
        mid = (5 * emean - emin - emax) / 3
        for seed, e in enumerate([emin, emax, mid, mid, mid], start=1):
            r = prov("expansion", "expansion-figure", f"{name}@L{lanes}", "exp", VM_A[0], VM_A[1])
            r["setup_mode"] = "none"
            # Any-lane rows: choose rho so that the closed lanes are 99.2 % full, as expand.rs would write
            # them: mean closed load = (m / rho - last_lane_fill) / (lanes_used - 1).
            rho = round(1000000 / (0.992 * (int(lanes) - 1) + 0.5)) if name == "any-lane" and int(lanes) > 1 else 1
            r.update({"policy": name, "m": 1000000, "beta": 128, "eta": 4, "lanes_requested": lanes,
                      "lanes_used": lanes, "seed": seed, "rho": rho, "expansion": f"{e:.7f}", "search_evals": 10,
                      "search_repairs": 0, "search_stable": 1, "steps_per_key": 1.5, "last_lane_fill": 0.5,
                      "max_lane_load": 1.0, "min_lane_load": 0.5, "wall_s": 1.0, "jobs": 8})
            rows.append(r)
    write(os.path.join(OUT, "expansion.csv"), cols, rows)


def appb_rows():
    # appb.csv is local to the bench crate (csv.rs appb_columns): provenance plus the study columns.
    cols = header("params")[:16] + ["m", "arity", "seed", "array_len", "w", "lanes", "same_lane",
                                    "expected_same_lane", "same_row", "lane_or_row", "wall_s", "jobs"]
    rows = []
    for seed, count in [(1, 178), (2, 199), (3, 219)]:
        r = prov("appb", "appb-servable", "appb-servable", "exp", VM_A[0], VM_A[1])
        r["setup_mode"] = "none"
        r.update({"m": 1000000, "arity": 3, "seed": seed, "array_len": 1130496, "w": 1, "lanes": 69,
                  "same_lane": count, "expected_same_lane": 210, "same_row": 0, "lane_or_row": count,
                  "wall_s": 1.0, "jobs": 1})
        rows.append(r)
    write(os.path.join(OUT, "appb.csv"), cols, rows)


def external(dirname, chalamet_ms):
    base = os.path.join(HERE, dirname, "baselines")
    ikh = ("backend,arity,num_buckets,bucket_size,num_keys,db_size,value_bits,plaintext_bits,fingerprint_bits,lwe_dim,"
           "batch,mean_qps,min_qps,max_qps,stddev_qps,query_bytes,response_bytes,cells_per_slot,row_width,segment_rows,"
           "db_rows,db_cols,load_factor")
    ik = [ikh]
    for be, vb, ms, q, a in [("simple", 2048, 46.4, 127100, 124100), ("simple", 8192, 177.0, 246700, 249700),
                              ("frodo", 2048, 63.0, 4194304, 3770), ("frodo", 8192, 251.0, 4194304, 14700)]:
        ik.append(f"{be},4,16384,1,1000000,16384,{vb},8,64,1275,64,{1000 / ms:.6f},0,0,0,{q},{a},1,1,512,16384,1275,{1 / 1.049:.6f}")
    os.makedirs(os.path.join(base, "ikpir/ikpir-server"), exist_ok=True)
    open(os.path.join(base, "ikpir/ikpir-server/ikpir_headtohead_server_answer.csv"), "w").write("\n".join(ik) + "\n")
    kh = ("scheme,m,value_bytes,epsilon,lwe_dim,plaintext_bits,columns,data_rows,rows,partition,query_bytes,response_bytes,"
          "hint_bytes,map_bytes,num_segments,expansion,mean_ans_ms,answers_per_sec,min_ans_per_sec,max_ans_per_sec,stddev_ans_per_sec")
    kp = [kh,
          "kpir_index,1000000,256,4,1275,9,15330,15330,18100,3,61300,72400,92300000,311000,3,1.180,50.2,19.9,0,0,0",
          "kpir_index,1000000,1024,4,1275,8,15330,15330,18100,3,128500,177500,226300000,311000,3,1.381,255.0,3.9,0,0,0"]
    os.makedirs(os.path.join(base, "kpir/kpir-index"), exist_ok=True)
    open(os.path.join(base, "kpir/kpir-index/kpir_headtohead.csv"), "w").write("\n".join(kp) + "\n")
    ch = ("backend,num_keys,db_size,value_bits,plaintext_bits,fingerprint_bits,lwe_dim,batch,mean_qps,min_qps,max_qps,"
          "stddev_qps,query_bytes,response_bytes,cells_per_slot,row_width,load_factor")
    cl = [ch,
          f"chalamet,1000000,1130496,2048,9,32,1566,64,{1000 / chalamet_ms[0]:.6f},0,0,0,4521984,928,2,2,{1 / 1.130:.6f}",
          f"chalamet,1000000,1130496,8192,9,32,1566,64,{1000 / chalamet_ms[1]:.6f},0,0,0,4521984,3658,2,2,{1 / 1.130:.6f}"]
    os.makedirs(os.path.join(base, "chalamet"), exist_ok=True)
    open(os.path.join(base, "chalamet/chalamet_server_answer.csv"), "w").write("\n".join(cl) + "\n")
    ph = "baseline,repo_url,commit,toolchain,criterion_version,release_profile,lockfile,run_id,machine,script,csv,started_utc,finished_utc,exit_code"
    pv = [ph]
    for b in ["ikpir", "kpir-index", "chalamet"]:
        pv.append(f"{b},https://example.invalid/{b}.git,0000000000000000000000000000000000000000,{RUSTC.replace(',', ';')},0.5.1,bench,Cargo.lock,{VM_B[0]},{VM_B[1].replace(',', ';')},x,x.csv,2026-10-13T08:00:00Z,2026-10-13T09:00:00Z,0")
    open(os.path.join(base, "baselines_provenance.csv"), "w").write("\n".join(pv) + "\n")


def main():
    write(os.path.join(OUT, "answer_t2.csv"), header("answer"), t2_rows())
    write(os.path.join(OUT, "answer_t3.csv"), header("answer"), t3_rows())
    params_rows()
    setup_rows()
    expansion_rows()
    appb_rows()
    external("external_ok", (71.0, 288.0))     # within 5 % of the native 70.1 and 282.5 ms
    external("external_fail", (59.0, 238.0))   # the native row is about 19 % slower: FAIL


if __name__ == "__main__":
    main()
