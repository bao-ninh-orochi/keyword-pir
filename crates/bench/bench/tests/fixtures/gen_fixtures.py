#!/usr/bin/env python3
"""Regenerate the synthetic inputs of the report tests (tests/report_*.rs).

Run from the repository root:  python3 crates/bench/bench/tests/fixtures/gen_fixtures.py

The answer and setup rows of the tests are the archived paper run itself
(`results/aws-20261011`), which the tests read directly. What this script writes are
the inputs that run does not carry: `params.csv`, `expansion.csv` and `appb.csv` (the
placement studies, synthetic but shaped like the paper's: the expansion rows
reproduce `figure_old.csv`, a copy of the figure data of the paper), and the
authors'-code CSVs of `external_ok/` and `external_fail/`, derived from the archived
native rows (payload sizes equal, times within a tolerance or far off). The values are
synthetic, NOT measurements. Column names come from schema/*.v1.toml, so the files
cannot drift from the schema.
"""
import csv
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "../../../../.."))
OUT = os.path.join(HERE, "synthetic")
ARCHIVE = os.path.join(ROOT, "results/aws-20261011/kwpir-a/aws-answer/answer.csv")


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


VM_A = ("20261012T080000Z-kwpir-a", "kwpir-a | AMD EPYC 9R14")
VM_B = ("20261013T080000Z-kwpir-b", "kwpir-b | AMD EPYC 9R14")


def archive():
    """The archived answer rows by variant (with `,`)."""
    return {r["variant"].replace(";", ","): r for r in csv.DictReader(open(ARCHIVE))}


def params_rows():
    rows = []
    cols = header("params")
    a = archive()
    for v, sigma in [("lanepir-s@256", "6.4"), ("lanepir-s@1024", "6.4"), ("lanepir-f@256", ""),
                     ("lanepir-f@1024", ""), ("kpir-index-s@1024", "6.4")]:
        src = a[v]
        recipe = v.split("@")[0]
        r = prov("params", recipe, v, "t2", VM_A[0], VM_A[1])
        r["setup_mode"] = "none"
        r.update({k: src[k] for k in ["value_bytes", "m", "f", "kappa", "w", "n", "rho", "omega", "lanes", "beta",
                                      "eta", "l0", "cells_total"]})
        r.update({"contract": 1, "dev": 0, "sigma": sigma})
        r.update({"p": 2 ** int(src["kappa"]), "log2_fp_present": -57.98, "log2_fp_absent": -58.2,
                  "log2_delta_col": "", "log2_delta_pi": src["log2_delta_pi"], "pin_rho": src["rho"],
                  "pin_lanes": src["lanes"], "pin_status": "ok"})
        rows.append(r)
    write(os.path.join(OUT, "params.csv"), cols, rows)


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


def external(dirname, rise_s_ms):
    """The authors' code at the native configuration, from the archived native rows.

    IKPIR runs RisePIR at (2, 4) and adds a 12 B header to each message; KPIR-index
    keeps p = 2^8 at 1 kB (D111), so its 1 kB row has other plaintext bits; there is no
    ChalametPIR row (the paper compares the layout, which has no external twin).
    `rise_s_ms` is the IKPIR time of the 256 B SimplePIR row in ms.
    """
    a = archive()
    base = os.path.join(HERE, dirname, "baselines")
    ikh = ("backend,arity,num_buckets,bucket_size,num_keys,db_size,value_bits,plaintext_bits,fingerprint_bits,lwe_dim,"
           "batch,mean_qps,min_qps,max_qps,stddev_qps,query_bytes,response_bytes,cells_per_slot,row_width,segment_rows,"
           "db_rows,db_cols,load_factor")
    ik = [ikh]
    for be, tag, vb in [("simple", "s", 256), ("simple", "s", 1024), ("frodo", "f", 256), ("frodo", "f", 1024)]:
        n = a[f"risepir-{tag}@{vb}"]
        ms = float(n["answer_mean_ns"]) / 1e6
        if (tag, vb) == ("s", 256):
            ms = rise_s_ms
        q, r = int(float(n["query_bytes"])) + 12, int(float(n["answer_bytes"])) + 12
        e = float(n["expansion"])
        ik.append(f"{be},2,131072,4,1000000,131072,{vb * 8},9,64,{n['n']},64,{1000 / ms:.6f},0,0,0,{q},{r},1,1,512,262144,"
                  f"{n['n']},{1 / e:.6f}")
    # A (4, 1) run that the pair must not pick.
    ik.append("simple,4,16384,1,1000000,16384,2048,8,64,1275,64,21.551724,0,0,0,127100,124100,1,1,512,16384,1275,0.953289")
    os.makedirs(os.path.join(base, "ikpir/ikpir-server"), exist_ok=True)
    open(os.path.join(base, "ikpir/ikpir-server/ikpir_headtohead_server_answer.csv"), "w").write("\n".join(ik) + "\n")
    kh = ("scheme,m,value_bytes,epsilon,lwe_dim,plaintext_bits,columns,data_rows,rows,partition,query_bytes,response_bytes,"
          "hint_bytes,map_bytes,num_segments,expansion,mean_ans_ms,answers_per_sec,min_ans_per_sec,max_ans_per_sec,stddev_ans_per_sec")
    kp = [kh]
    for vb, bits in [(256, 9), (1024, 8)]:
        n = a[f"kpir-index-s@{vb}"]
        kp.append(f"kpir_index,1000000,{vb},4,1275,{bits},{n['omega']},{n['omega']},{n['rho']},3,"
                  f"{int(float(n['query_bytes']))},{int(float(n['answer_bytes']))},{int(float(n['hint_bytes']))},"
                  f"{int(float(n['map_bytes']))},3,{n['expansion']},{float(n['answer_mean_ns']) / 1e6:.3f},1.0,0,0,0")
    os.makedirs(os.path.join(base, "kpir/kpir-index"), exist_ok=True)
    open(os.path.join(base, "kpir/kpir-index/kpir_headtohead.csv"), "w").write("\n".join(kp) + "\n")
    ph = "baseline,repo_url,commit,toolchain,criterion_version,release_profile,lockfile,run_id,machine,script,csv,started_utc,finished_utc,exit_code"
    pv = [ph]
    for b in ["ikpir", "kpir-index"]:
        pv.append(f"{b},https://example.invalid/{b}.git,0000000000000000000000000000000000000000,{RUSTC.replace(',', ';')},0.5.1,bench,Cargo.lock,20261011T083155Z-ip-172-31-38-195,ip-172-31-38-195 | AMD EPYC 9R14,x,x.csv,2026-10-11T08:00:00Z,2026-10-11T09:00:00Z,0")
    open(os.path.join(base, "baselines_provenance.csv"), "w").write("\n".join(pv) + "\n")


def main():
    params_rows()
    expansion_rows()
    appb_rows()
    # SimplePIR 256 B: the archived native time is 45.1 ms.
    external("external_ok", 45.5)       # within 5 %
    external("external_fail", 60.0)     # the native row is about 25 % faster: FAIL


if __name__ == "__main__":
    main()
