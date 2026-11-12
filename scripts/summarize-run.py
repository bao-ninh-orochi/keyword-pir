#!/usr/bin/env python3
"""Summarize a keyword-pir run: answer.csv + setup.csv -> one Markdown table per value size.

Usage: python3 -I scripts/summarize-run.py [--answer DIR_OR_CSV ...] [--setup DIR_OR_CSV ...] [--out FILE]

Reads every given answer.csv / setup.csv (a directory means <dir>/answer.csv or <dir>/setup.csv),
keeps the latest run_id per variant (text order, as the report does), and prints per value size:
scheme, PIR, kappa, w, cells N, expansion e, query / answer / hint sizes (decimal kB / MB, payload
bytes as asserted by the bench), Answer time (mean incl. warm-up, measurement-only mean, median),
Answer runs x cells per run, Setup time (mean +- sd over the trials, and the PIR hint share), the
framework's log2 delta_pi with its form, and the contract flag.

This generated results/aws-20261011/summary.md (the archived AWS paper run); scripts/archive-run.sh
runs it. It is a convenience view of the CSVs, not an input of `keyword-pir-bench report`.
"""
import argparse
import csv
import os
import statistics
import sys

ORDER = [  # (recipe base id, label)
    ("ibff-s", "Interleave-BFF, Sigma_part"),
    ("ibff-f", "Interleave-BFF, Sigma_part"),
    ("ibff-hom-f", "Interleave-BFF, Sigma_hom"),
    ("kpir-kvs-s", "KPIR^kvs"),
    ("kpir-kvs-f", "KPIR^kvs"),
    ("kpir-hash-s", "KPIR^hash"),
    ("kpir-hash-f", "KPIR^hash"),
    ("risepir-s", "RisePIR (2,4)"),
    ("risepir-f", "RisePIR (2,4)"),
    ("chalamet-layout-f", "ChalametPIR (f=64)"),
    ("kpir-index-s", "KPIR^index"),
    ("lanepir-s", "LanePIR"),
    ("lanepir-f", "LanePIR"),
]


def csv_paths(items, name):
    out = []
    for it in items:
        p = os.path.join(it, name) if os.path.isdir(it) else it
        if os.path.exists(p):
            out.append(p)
        else:
            print(f"warn: {p} not found", file=sys.stderr)
    return out


def latest_rows(paths):
    """variant -> rows of its latest run_id."""
    by = {}
    for p in paths:
        with open(p, newline="") as fh:
            for r in csv.DictReader(fh):
                by.setdefault(r["variant"], []).append(r)
    out = {}
    for v, rows in by.items():
        last = max(r["run_id"] for r in rows)
        out[v] = [r for r in rows if r["run_id"] == last]
    return out


def f(x, default=None):
    try:
        return float(x)
    except (TypeError, ValueError):
        return default


def kb(b):
    return "" if b is None else f"{b / 1e3:,.1f}"


def mb(b):
    return "" if b is None else f"{b / 1e6:,.2f}"


def ms(ns):
    return "" if ns is None else f"{ns / 1e6:,.1f}"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--answer", nargs="*", default=[])
    ap.add_argument("--setup", nargs="*", default=[])
    ap.add_argument("--out")
    a = ap.parse_args()
    ans = latest_rows(csv_paths(a.answer, "answer.csv"))
    setup = latest_rows(csv_paths(a.setup, "setup.csv"))
    variants = sorted(set(ans) | set(setup))
    lines = []
    sizes = sorted({int(v.split("@")[1].split(";")[0]) for v in variants if "@" in v})
    for vb in sizes:
        lines.append(f"\n## Value size {vb} B\n")
        lines.append(
            "| Scheme | PIR | variant | κ | w | N | e | query kB | answer kB | hint MB "
            "| Answer ms (mean) | (meas. mean) | (median) | runs × cells/run "
            "| Setup s (mean ± sd, trials) | hint share | log2 δ_π (form) | contract |"
        )
        lines.append("|" + "---|" * 18)
        for base, label in ORDER:
            for v in variants:
                if v.split("@")[0] != base or int(v.split("@")[1].split(";")[0]) != vb:
                    continue
                ra = ans.get(v, [None])[0]
                rs = setup.get(v, [])
                src = ra or (rs[0] if rs else {})
                pir = {"simple": "SimplePIR", "frodo": "FrodoPIR"}.get(src.get("pir", ""), src.get("pir", ""))
                tot = [f(r["total_s"]) for r in rs if f(r.get("total_s")) is not None]
                hint = [f(r["hint_s"]) for r in rs if f(r.get("hint_s")) is not None]
                st = ""
                share = ""
                if tot:
                    sd = statistics.stdev(tot) if len(tot) > 1 else 0.0
                    st = f"{statistics.mean(tot):,.1f} ± {sd:,.1f} ({len(tot)})"
                    if hint:
                        share = f"{100 * statistics.mean(hint) / statistics.mean(tot):.0f}%"
                runs = ""
                if ra:
                    runs = f"{ra.get('answer_runs', '')} × {ra.get('cells_per_run', '')}"
                delta = ""
                if ra and ra.get("log2_delta_pi"):
                    delta = f"{f(ra['log2_delta_pi']):.1f} ({ra.get('delta_form', '')})"
                contract = ""
                if ra:
                    contract = "yes" if ra.get("contract") == "1" else f"NO: {ra.get('non_contract', '')}"
                lines.append(
                    "| "
                    + " | ".join(
                        [
                            label,
                            pir,
                            v.replace(";", ","),
                            src.get("kappa", ""),
                            src.get("w", ""),
                            src.get("cells_total", ""),
                            f"{f(ra['expansion']):.3f}" if ra and ra.get("expansion") else "",
                            kb(f(ra.get("query_bytes"))) if ra else "",
                            kb(f(ra.get("answer_bytes"))) if ra else "",
                            mb(f(ra.get("hint_bytes"))) if ra else "",
                            ms(f(ra.get("answer_mean_ns"))) if ra else "",
                            ms(f(ra.get("answer_meas_mean_ns"))) if ra else "",
                            ms(f(ra.get("answer_median_ns"))) if ra else "",
                            runs,
                            st,
                            share,
                            delta,
                            contract,
                        ]
                    )
                    + " |"
                )
    machines = sorted({r[0].get("machine", "") for r in list(ans.values()) + list(setup.values()) if r})
    commits = sorted({r[0].get("git_commit", "") for r in list(ans.values()) + list(setup.values()) if r})
    head = ["# keyword-pir run summary", "", f"machines: {'; '.join(machines)}", f"git: {', '.join(commits)}"]
    text = "\n".join(head + lines) + "\n"
    if a.out:
        with open(a.out, "w") as fh:
            fh.write(text)
    sys.stdout.write(text)


if __name__ == "__main__":
    main()
