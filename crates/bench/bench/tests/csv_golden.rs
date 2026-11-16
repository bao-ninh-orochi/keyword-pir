//! Golden CSV: one `answer` row of a dry run (everything but the timing), from a fixed fake environment. It pins
//! the 77 columns, their order, the 16 provenance columns, the comma mapping and the digests. Rewrite the golden
//! file with `KWPIR_BLESS=1 cargo test -p keyword-pir-bench --test csv_golden`.
mod support;

use keyword_pir_bench::catalog::{Catalog, Scale};
use keyword_pir_bench::csv::{Kind, PlainSink};
use keyword_pir_bench::instance::{AnswerSpec, AnswerVisitor, SelfCheckKeys};
use keyword_pir_bench::measure::ContractKnobs;
use keyword_pir_recipe::result::Bench;
use keyword_pir_zoo::dispatch;
use support::*;

const GOLDEN: &str = "tests/golden/answer_dry_run.csv";

fn dry_row(variant: &str, m: u64) -> String {
    let c = Catalog::load(None).unwrap();
    let v = c.find(variant).unwrap();
    let r = Scale {
        m: Some(m),
        value_bytes: Some(32),
        ..Scale::default()
    }
    .apply(&v.resolved)
    .unwrap();
    let spec = AnswerSpec {
        meta: fake_meta(),
        table: "dev".into(),
        dev: true,
        knobs: ContractKnobs::default(),
        overrides: Vec::new(),
        selfcheck: SelfCheckKeys::PAPER,
        pins: None,
        pins_in_recipe: false,
        max_mem_gb: 8.0,
        setup_threads: 1,
        require_single_thread: false,
        dry_run: true,
    };
    let out = dispatch(&r, AnswerVisitor { spec })
        .expect("typed arm")
        .expect("constructs")
        .expect("runs");
    let dir = tempfile::tempdir().unwrap();
    let mut sink = PlainSink::open(dir.path(), Kind::Bench(Bench::Answer)).unwrap();
    sink.append(&out.row).unwrap();
    std::fs::read_to_string(dir.path().join("answer.csv")).unwrap()
}

#[test]
fn the_answer_row_matches_the_golden_file() {
    // A comma-bearing variant (`,d4`) and expression exercise the D81 (1) mapping; a lane recipe the pins.
    let got = format!(
        "{}{}",
        dry_row("kpir-kvs-f@256,d4", 1_200),
        dry_row("dev-s", 1_500).lines().nth(1).unwrap().to_owned() + "\n"
    );
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(GOLDEN);
    if std::env::var("KWPIR_BLESS").is_ok_and(|v| v == "1") {
        std::fs::write(&path, &got).unwrap();
    }
    let want = std::fs::read_to_string(&path).expect("golden file (bless it once)");
    assert_eq!(
        got, want,
        "the golden CSV changed; bless it if the change is intended"
    );
}

#[test]
fn the_golden_header_has_16_provenance_columns_in_09_order() {
    let want = [
        "bench",
        "recipe",
        "variant",
        "config",
        "schema",
        "table",
        "run_id",
        "git_commit",
        "machine",
        "rustc",
        "rustflags",
        "target_features",
        "setup_mode",
        "profile",
        "path",
        "insecure",
    ];
    let text =
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(GOLDEN))
            .unwrap();
    let header: Vec<&str> = text.lines().next().unwrap().split(',').collect();
    assert_eq!(&header[..16], &want);
    assert_eq!(header.len(), 77);
    for line in text.lines() {
        assert_eq!(line.split(',').count(), 77, "{line}");
    }
    let row: Vec<&str> = text.lines().nth(1).unwrap().split(',').collect();
    assert_eq!(&row[..1], &["answer"]);
    assert_eq!(
        row[2], "kpir-kvs-f@256;d4",
        "the comma of the variant id is written ;"
    );
    assert_eq!(row[7], "0123456789ab");
    assert_eq!(row[8], "fakehost | Fake CPU 3000");
}
