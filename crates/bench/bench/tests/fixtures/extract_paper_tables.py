#!/usr/bin/env python3
"""Extract the evaluation tables of the final paper into `paper_final_tables.tex`.

Run from the repository root:

    python3 crates/bench/bench/tests/fixtures/extract_paper_tables.py PATH/TO/paper/final/main.tex

The output holds, per table, the body rows of the paper, one row per line, with the
whitespace of the source normalised (a row that the paper wraps over several lines is
joined with single spaces). The report's `tables.tex` must equal these lines
(`tests/report_paper.rs`); the sha256 and the line count of the paper are recorded in
the first line and compared with `report::ids::PAPER_SHA256`.

With `--ids` the script also prints the `sp(...)` lines of the table groups of
`src/report/ids.rs` (the paper's printed strings, plain digits), for pasting between
the markers of that file.
"""
import hashlib
import re
import sys

OUT = "crates/bench/bench/tests/fixtures/paper_final_tables.tex"

# Row order of Table II, and of Tables III to V, by report row id.
ORDER_II = ["KVS-S", "HASH-S", "PART-S", "RISE-S", "INDEX-S", "LANE-S",
            "KVS-F", "HASH-F", "PART-F", "RISE-F", "HOM-F", "CHL-F", "LANE-F"]
ORDER_3 = ["KVS-S", "HASH-S", "INDEX-S", "PART-S", "RISE-S", "LANE-S",
           "KVS-F", "HASH-F", "PART-F", "HOM-F", "CHL-F", "RISE-F", "LANE-F"]


def environment(text, label):
    i = text.index("\\label{%s}" % label)
    b = max(text.rfind("\\begin{table}", 0, i), text.rfind("\\begin{table*}", 0, i))
    e = min(x for x in (text.find("\\end{table}", i), text.find("\\end{table*}", i)) if x >= 0)
    return text[b:e]


def body_rows(tabular, start):
    """Normalised rows of a tabular body from `start` to the first `\\bottomrule`."""
    body = tabular[start:tabular.index("\\bottomrule", start)]
    body = re.sub(r"\s+", " ", body.replace("\n", " ")).strip()
    rows = []
    for seg in re.split(r"(?<=\\\\) ", body):
        seg = seg.strip()
        while seg.startswith("\\midrule"):
            rows.append("\\midrule")
            seg = seg[len("\\midrule"):].strip()
        if seg:
            rows.append(seg)
    return rows


def first_heading(tabular):
    return tabular.index("\\multicolumn", tabular.index("\\midrule"))


def tabulars(env):
    parts = env.split("\\begin{tabular}")[1:]
    return ["\\begin{tabular}" + p.split("\\end{tabular}")[0] for p in parts]


def plain(cell):
    s = cell.strip()
    s = re.sub(r"\\mathbf\{([^}]*)\}", r"\1", s)
    s = s.replace("\\,", "").replace("$", "").replace("{=}", "=").replace("\\%", "")
    return s.strip()


def cells(row):
    row = row.rstrip()
    assert row.endswith("\\\\"), row
    return [c.strip() for c in row[:-2].split(" & ")]


def data_rows(rows):
    return [r for r in rows if not r.startswith("\\midrule") and not r.startswith("\\multicolumn")]


def main():
    path = sys.argv[1]
    want_ids = "--ids" in sys.argv
    raw = open(path, "rb").read()
    text = raw.decode()
    sha = hashlib.sha256(raw).hexdigest()
    nlines = text.count("\n")
    blocks = []
    tabs = {}
    for name, label in [("tab:steps", "tab:steps"), ("tab:eval-full", "tab:eval-full"),
                        ("tab:eval-params", "tab:eval-params"), ("tab:eval-setup", "tab:eval-setup")]:
        env = environment(text, label)
        ts = tabulars(env)
        rows = body_rows(ts[0], first_heading(ts[0]))
        tabs[name] = rows
        blocks.append((name, rows))
        if name == "tab:eval-setup":
            ph = body_rows(ts[1], ts[1].index("\\midrule") + len("\\midrule"))
            tabs["tab:eval-phases"] = ph
            blocks.append(("tab:eval-phases", ph))
    with open(OUT, "w") as f:
        f.write("%% paper/final/main.tex sha256 %s lines %d\n" % (sha, nlines))
        for name, rows in blocks:
            f.write("%% BEGIN %s\n" % name)
            for r in rows:
                f.write(r + "\n")
            f.write("%% END %s\n" % name)
    print("wrote", OUT, "sha256", sha, "lines", nlines)
    if want_ids:
        emit_ids(tabs)


def sp(group, pattern, cur, lines, variants, source, status):
    cur = ", ".join('"%s"' % c for c in cur)
    print('    sp(%s, "%s", &[%s], "%s", "%s", "%s", %s),' % (group, pattern, cur, lines, variants, source, status))


def emit_ids(tabs):
    t2 = dict(zip(ORDER_II, data_rows(tabs["tab:steps"])))
    t3 = dict(zip(ORDER_3, data_rows(tabs["tab:eval-full"])))
    t4 = dict(zip(ORDER_3, data_rows(tabs["tab:eval-params"])))
    t5 = dict(zip(ORDER_3, data_rows(tabs["tab:eval-setup"])))
    print("    // ---- generated: Table II ----")
    for k in ORDER_II:
        c = [plain(x) for x in cells(t2[k])[1:]]
        qa = [plain(x) for x in cells(t2[k])[3 - 1].split(", ")]  # q, a
        cur = qa + c[2:]  # e, work, query, answer, hint, t256, t1024
        assert len(cur) == 9, (k, cur)
        sp("T2", "T2-%s-{Q,A,E,WORK,QRY,ANS,HINT,T256,T1K}" % k, cur, "tab:steps",
           "see `T2` in the code", "`answer`, `table2` (the merged Table II)", "Measured")
    print("    // ---- generated: Table III ----")
    for k in ORDER_3:
        cur = [plain(x) for x in cells(t3[k])[1:]]
        assert len(cur) == 6, (k, cur)
        sp("T3", "T3-%s-{QRY,ANS,HINT,E,WORK,TIME}" % k, cur, "tab:eval-full",
           "see `T3` in the code", "`answer`, `table2`, 1024 B", "Measured")
    print("    // ---- generated: Table IV ----")
    for k in ORDER_3:
        cs = [plain(x) for x in cells(t4[k])[1:]]
        assert len(cs) == 16, (k, cs)
        cur = cs[:8] + cs[8:]
        sp("T4", "T4-%s-{256,1K}-{KAPPA,W,N,E,DL,RHO,OMEGA,DELTA}" % k, cur, "tab:eval-params",
           "see `T4` in the code", "`answer`, `table2`", "Measured")
    print("    // ---- generated: Table V ----")
    for k in ORDER_3:
        cs = cells(t5[k])[1:]
        cur = []
        for size in range(2):
            tot, hint = plain(cs[2 * size]), plain(cs[2 * size + 1])
            m, sd = tot.split("\\pm")
            cur += [m, sd, hint]
        sp("T5", "T5-%s-{256,1K}-{TOTAL,SD,HINT}" % k, cur, "tab:eval-setup",
           "see `T5` in the code", "`setup`: `total_s`, `hint_s`", "Measured")
    print("    // ---- generated: setup phases ----")
    ph = data_rows(tabs["tab:eval-phases"])
    for row, key in zip(ph, ["S-256", "F-256", "S-1K", "F-1K"]):
        cs = cells(row)
        sp("T5", "PH-%s-{SEARCH,PLACE,SOLVE,HINT,OTHER}" % key, [plain(x) for x in cs[1:]],
           "tab:eval-setup", "`lanepir-%s@%s`" % (key[0].lower(), "256" if key.endswith("256") else "1024"),
           "`setup`: `fit_s`, `place_s`, `solve_s`, `hint_s`, `total_s`", "Measured")


main()
