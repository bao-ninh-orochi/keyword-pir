//! The binary at tiny scale: `list`, `pins` (write, verify, planted drift with exit code 3, deliberate re-pin), the
//! stubs of the later PR, and the text-preserving pin write into a recipe file.
mod support;

use std::path::Path;
use std::process::{Command, Output};

use keyword_pir_bench::catalog::{Catalog, Scale};
use keyword_pir_bench::pins::{PinFacts, PinMode, PinStatus, PinStore};

fn bench(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_keyword-pir-bench"))
        .args(args)
        .output()
        .expect("runs the binary")
}

fn text(o: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn pins_args<'a>(dir: &'a Path, extra: &[&'a str]) -> Vec<&'a str> {
    let mut v = vec![
        "pins",
        "--results-dir",
        dir.to_str().unwrap(),
        "--dev",
        "--m",
        "1200",
        "--recipe",
        "dev-s",
        "--recipe",
        "kpir-kvs-f@256,d3",
        "--recipe",
        "chalamet-layout-f",
    ];
    v.extend_from_slice(extra);
    v
}

#[test]
fn pins_write_then_verify_then_exit_3_on_a_planted_drift() {
    let dir = tempfile::tempdir().unwrap();
    let first = bench(&pins_args(dir.path(), &[]));
    let (out, err) = text(&first);
    assert!(first.status.success(), "{out}\n{err}");
    assert_eq!(out.matches("pins written (dev cache)").count(), 3, "{out}");
    let cache = dir.path().join("pins.dev.toml");
    assert!(std::fs::read_to_string(&cache).unwrap().contains("n_cells"));

    let second = bench(&pins_args(dir.path(), &[]));
    let (out, _) = text(&second);
    assert!(second.status.success());
    assert_eq!(out.matches(": ok").count(), 3, "{out}");
    assert!(
        bench(&pins_args(dir.path(), &["--verify-only"]))
            .status
            .success()
    );

    // Plant a drift in one pin: the run still visits every variant, reports it, and exits 3.
    let planted = std::fs::read_to_string(&cache)
        .unwrap()
        .replacen("rho = ", "rho = 7", 1);
    std::fs::write(&cache, planted).unwrap();
    let third = bench(&pins_args(dir.path(), &[]));
    let (out, err) = text(&third);
    assert_eq!(third.status.code(), Some(3), "{out}\n{err}");
    assert!(out.contains("DRIFT rho: pinned 7"), "{out}");
    assert!(err.contains("drifted"));
    assert_eq!(out.lines().count(), 3, "every variant is visited");

    // A deliberate re-pin overwrites, after which the pins verify again.
    assert!(bench(&pins_args(dir.path(), &["--write"])).status.success());
    assert!(
        bench(&pins_args(dir.path(), &["--verify-only"]))
            .status
            .success()
    );
}

#[test]
fn verify_only_reports_missing_pins_with_exit_1() {
    let dir = tempfile::tempdir().unwrap();
    let o = bench(&pins_args(dir.path(), &["--verify-only"]));
    let (out, _) = text(&o);
    assert_eq!(o.status.code(), Some(1));
    assert!(out.contains("UNPINNED"));
    assert!(!dir.path().join("pins.dev.toml").exists());
}

#[test]
fn list_sh_is_evaluable_bash_with_the_counts_of_the_paper_run() {
    let o = bench(&["list", "--format", "sh"]);
    assert!(o.status.success());
    let sh = String::from_utf8(o.stdout).unwrap();
    let script = format!(
        "{sh}\nprintf '%s %s %s %s' \"${{#KWPIR_T2_VARIANTS[@]}}\" \"${{#KWPIR_T3_VARIANTS[@]}}\" \
         \"${{#KWPIR_SETUP_VARIANTS[@]}}\" \"${{KWPIR_T2_VARIANTS[0]}}\""
    );
    let Ok(b) = Command::new("bash").arg("-c").arg(script).output() else {
        return; // no bash on this machine
    };
    assert!(b.status.success(), "{}", String::from_utf8_lossy(&b.stderr));
    assert_eq!(
        String::from_utf8(b.stdout).unwrap(),
        "21 12 4 chalamet-layout-f@256"
    );
}

#[test]
fn report_and_drift_say_they_are_not_wired() {
    for sub in ["report", "drift"] {
        let o = bench(&[sub]);
        let (_, err) = text(&o);
        assert_eq!(o.status.code(), Some(1));
        assert!(err.contains("not yet wired"), "{err}");
    }
}

/// At the paper scale the pins go into the recipe file by a patch that keeps every comment.
#[test]
fn paper_scale_pins_patch_the_recipe_text_and_keep_its_comments() {
    let dir = tempfile::tempdir().unwrap();
    let recipes = dir.path().join("recipes");
    std::fs::create_dir_all(&recipes).unwrap();
    let original = keyword_pir_zoo::embedded_text("lanepir-s").unwrap();
    std::fs::write(recipes.join("lanepir-s.toml"), original).unwrap();
    let catalog = Catalog::load(Some(&recipes)).unwrap();
    let v = catalog.find("lanepir-s@256").unwrap();
    let r = Scale::default().apply(&v.resolved).unwrap();
    assert!(r.is_paper_scale());
    let results = dir.path().join("results");
    let store = PinStore::new(&catalog, &results);
    assert_eq!(store.lookup(&v, &r).unwrap(), None);
    let facts = PinFacts {
        n_cells: 1_010_000,
        rho: Some(15_282),
        lanes: Some(66),
        map_bytes: 0,
        expansion: 1.01,
    };
    assert_eq!(
        store.apply(&v, &r, &facts, PinMode::WriteMissing).unwrap(),
        PinStatus::Written
    );
    let patched = std::fs::read_to_string(recipes.join("lanepir-s.toml")).unwrap();
    assert!(patched.contains("rho = 15282") && patched.contains("lanes = 66"));
    for line in original.lines().filter(|l| l.trim_start().starts_with('#')) {
        assert!(patched.contains(line), "comment lost: {line}");
    }
    assert!(
        !results.join("pins.dev.toml").exists(),
        "paper pins never touch the dev cache"
    );
    // Reload: the pins are read back, verified, and a drift is reported.
    let catalog = Catalog::load(Some(&recipes)).unwrap();
    let store = PinStore::new(&catalog, &results);
    assert_eq!(
        store.apply(&v, &r, &facts, PinMode::WriteMissing).unwrap(),
        PinStatus::Ok
    );
    let drifted = PinFacts {
        rho: Some(15_283),
        ..facts
    };
    assert!(matches!(
        store.apply(&v, &r, &drifted, PinMode::WriteMissing).unwrap(),
        PinStatus::Drift(d) if d.len() == 1
    ));
}
