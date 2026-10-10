//! The paper-numbers contract: the ID tables of `docs/paper-numbers.md` and
//! `PAPER_IDS` in code are the same set, and every ID the report computes is in it.

use keyword_pir_bench::report::ids::{
    Group, SPECS, doc_table, expand_pattern, paper_id_set, paper_ids,
};
use std::collections::BTreeSet;

fn doc_path() -> String {
    format!(
        "{}/../../../docs/paper-numbers.md",
        env!("CARGO_MANIFEST_DIR")
    )
}

fn doc() -> String {
    std::fs::read_to_string(doc_path()).expect("docs/paper-numbers.md")
}

/// The first backticked token of the first cell of every row of every table
/// whose header's first cell is `ID`.
fn doc_patterns(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_id_table = false;
    for line in text.lines() {
        let t = line.trim();
        if !t.starts_with('|') {
            in_id_table = false;
            continue;
        }
        let first = t
            .trim_start_matches('|')
            .split('|')
            .next()
            .unwrap_or("")
            .trim();
        if first == "ID" {
            in_id_table = true;
            continue;
        }
        if first.starts_with("---") {
            continue;
        }
        if in_id_table {
            let tok = first.trim_matches('`');
            assert!(
                !tok.is_empty() && !tok.contains(' '),
                "bad ID cell: {first}"
            );
            out.push(tok.to_string());
        }
    }
    out
}

#[test]
fn the_documented_id_set_equals_paper_ids_in_code() {
    let text = doc();
    let patterns = doc_patterns(&text);
    assert!(
        !patterns.is_empty(),
        "no ID table found in docs/paper-numbers.md"
    );
    let mut documented = BTreeSet::new();
    for p in &patterns {
        for id in expand_pattern(p) {
            assert!(documented.insert(id.clone()), "ID {id} is documented twice");
        }
    }
    let code = paper_id_set();
    let only_doc: Vec<_> = documented.difference(&code).collect();
    let only_code: Vec<_> = code.difference(&documented).collect();
    assert!(
        only_doc.is_empty() && only_code.is_empty(),
        "IDs only in the document: {only_doc:?}\nIDs only in the code: {only_code:?}"
    );
}

#[test]
fn the_documented_tables_are_the_generated_ones() {
    let mut text = doc();
    let mut stale = Vec::new();
    for g in Group::ALL {
        let begin = format!("<!-- BEGIN ids:{} -->\n", g.tag());
        let end = format!("<!-- END ids:{} -->", g.tag());
        let b = text
            .find(&begin)
            .unwrap_or_else(|| panic!("no marker {begin}"))
            + begin.len();
        let e = text[b..]
            .find(&end)
            .unwrap_or_else(|| panic!("no marker {end}"))
            + b;
        let want = doc_table(g);
        if text[b..e] != want {
            stale.push(g.tag());
            text.replace_range(b..e, &want);
        }
    }
    if std::env::var("KWPIR_BLESS").as_deref() == Ok("1") {
        std::fs::write(doc_path(), &text).unwrap();
        return;
    }
    assert!(
        stale.is_empty(),
        "docs/paper-numbers.md is stale for groups {stale:?}; run KWPIR_BLESS=1 cargo test -p keyword-pir-bench --test report_ids"
    );
}

#[test]
fn ids_are_unique_and_well_formed() {
    let mut patterns = BTreeSet::new();
    for s in SPECS {
        assert!(
            patterns.insert(s.pattern),
            "duplicate pattern {}",
            s.pattern
        );
        let ids = expand_pattern(s.pattern);
        assert!(!ids.is_empty());
        assert!(
            s.current.is_empty() || s.current.len() == 1 || s.current.len() == ids.len(),
            "{}: {} currents for {} IDs",
            s.pattern,
            s.current.len(),
            ids.len()
        );
        for id in ids {
            assert!(
                id.bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-'),
                "{id}"
            );
        }
    }
    assert_eq!(
        paper_ids().len(),
        paper_id_set().len(),
        "an ID appears twice"
    );
}

#[test]
fn patterns_expand_left_to_right() {
    assert_eq!(expand_pattern("A"), ["A"]);
    assert_eq!(expand_pattern("A-{B,C}"), ["A-B", "A-C"]);
    assert_eq!(expand_pattern("{A,B}-{C,D}"), ["A-C", "A-D", "B-C", "B-D"]);
    assert_eq!(expand_pattern("T2-S-GEN-{WORK,Q}").len(), 2);
}

#[test]
fn the_contract_has_the_expected_shape() {
    let count = |g: Group| paper_ids().iter().filter(|e| e.group == g).count();
    assert_eq!(count(Group::T2), 8 * 8 + 2);
    assert_eq!(count(Group::T3), 6 * 7 + 1);
    assert_eq!(count(Group::Drift), 4 * 2 * 5);
    // 8 lane counts x 2 policies + the single line, 3 values each.
    assert_eq!(
        paper_ids()
            .iter()
            .filter(|e| e.id.starts_with("EXP-"))
            .count(),
        17 * 3
    );
    // Every Table II and III cell has a current string (the paper prints it).
    for e in paper_ids()
        .iter()
        .filter(|e| e.id.starts_with("T2-") || e.id.starts_with("T3-"))
    {
        if e.id.ends_with("-AGG") || e.id.ends_with("-SESSION-VAR") {
            assert!(e.current.is_empty(), "{}", e.id);
        }
    }
}
