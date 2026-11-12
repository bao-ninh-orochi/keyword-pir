//! Gaps of the CLI tests (review F-TOOLB-19, -23, -25, -28): the channel of every exit code, the hidden F3 flags,
//! the key forms, the caps on the counts, the default scale of `trace`, and `--out`.
use assert_cmd::Command;
use serde_json::Value;

fn kp() -> Command {
    Command::cargo_bin("keyword-pir").expect("the keyword-pir binary")
}

/// Run and return (exit code, stdout, stderr).
fn run(args: &[&str]) -> (i32, String, String) {
    let out = kp().args(args).output().expect("run keyword-pir");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

fn json(args: &[&str]) -> Value {
    let (code, out, err) = run(args);
    assert_eq!(code, 0, "{args:?}: {err}");
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("{args:?}: not JSON ({e}): {out}"))
}

/// A usage error prints nothing on stdout and one `error: ` line group on stderr, exit 4.
#[test]
fn usage_errors_use_stderr_only_and_say_error_once() {
    for args in [
        &["frobnicate"][..],
        &["explain"],
        &["estimate"],
        &["show"],
        &["run", "dev-s", "--keys", "0"],
        &["list", "--caps", "bogus"],
    ] {
        let (code, out, err) = run(args);
        assert_eq!(code, 4, "{args:?}: {err}");
        assert!(out.is_empty(), "{args:?}: stdout: {out}");
        assert!(
            err.starts_with("error: ") && !err.contains("error: error"),
            "{args:?}: {err}"
        );
    }
}

/// `explain` and `estimate` need a word: clap refuses none, and the help says so (`<..>`, not `[..]`).
#[test]
fn explain_needs_a_target_word_and_two_words_are_refused_by_name() {
    for sub in ["explain", "estimate"] {
        let (code, _, err) = run(&[sub]);
        assert_eq!(code, 4);
        assert!(err.contains("required"), "{sub}: {err}");
        let (_, help, _) = run(&[sub, "--help"]);
        assert!(
            help.contains(&format!("Usage: keyword-pir {sub} ")),
            "{sub}: {help}"
        );
        assert!(help.contains("<VARIANT | CONSTRUCTION>"), "{sub}: {help}");
    }
    let (code, out, err) = run(&["explain", "generic", "frodo"]);
    assert_eq!(code, 4);
    assert!(out.is_empty());
    assert!(err.contains("CONSTRUCTION PIR EXPR"), "{err}");
}

/// The F3 flags are refused with exit 4 and a reason, and the help does not offer them.
#[test]
fn the_flags_of_the_deferred_estimator_are_refused_and_hidden() {
    for flag in ["--relative", "--fit"] {
        let (code, out, err) = run(&["estimate", "lanepir-s@256", flag]);
        assert_eq!(code, 4, "{flag}: {err}");
        assert!(out.is_empty(), "{flag}: {out}");
        assert!(err.contains(flag) && err.contains("F3"), "{flag}: {err}");
    }
    let (code, _, err) = run(&["estimate", "lanepir-s@256", "--sweep", "m=1,2"]);
    assert_eq!(code, 4, "{err}");
    let (_, help, _) = run(&["estimate", "--help"]);
    for flag in ["--sweep", "--relative", "--fit"] {
        assert!(!help.contains(flag), "{flag} is advertised:\n{help}");
    }
    let docs =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../docs/cli.md"))
            .expect("docs/cli.md");
    assert!(
        !docs.contains("F3"),
        "docs/cli.md still advertises the F3 flags"
    );
}

/// An out-of-range `--set` is a usage error with its reason, not a panic or an internal error.
#[test]
fn estimate_set_out_of_range_is_exit_4() {
    for set in ["kappa=40", "kappa=0", "n=9000", "m=0"] {
        let (code, out, err) = run(&["estimate", "lanepir-s@256", "--set", set]);
        assert_eq!(code, 4, "{set}: {err}");
        assert!(out.is_empty(), "{set}: {out}");
    }
}

/// `list --caps` filters the index PIRs by their capabilities too.
#[test]
fn list_caps_filters_pirs() {
    let ids = |caps: &str| -> Vec<String> {
        json(&["list", "pirs", "--caps", caps, "--json"])
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["id"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(ids("same-slot-merge"), ["simple"]);
    let both = ids("additive,linear-answer");
    assert!(both.contains(&"frodo".to_string()) && both.contains(&"simple".to_string()));
    assert!(!both.contains(&"model-sqrt".to_string()));
    assert!(ids("multi-server").is_empty());
}

/// The sweeps of `zoo` name their driver in a column of its own.
#[test]
fn zoo_names_the_driver_of_a_sweep() {
    let rows = json(&["zoo", "--json"]);
    let driver = |id: &str| {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("no {id}"))["driver"]
            .clone()
    };
    assert_eq!(driver("expansion-figure"), "expand");
    assert_eq!(driver("setup-times"), "setup");
    assert_eq!(driver("appb-servable"), "appb");
    assert_eq!(driver("costs-table1"), "plan");
    assert_eq!(driver("lanepir-s"), Value::Null);
    let (_, text, _) = run(&["zoo"]);
    assert!(!text.contains("sweep:"), "{text}");
}

/// `--keys` above `--m` checks `m` present keys, not the last one repeated.
#[test]
fn more_keys_than_pairs_checks_each_pair_once() {
    let (code, out, err) = run(&["run", "dev-s", "--m", "4", "--keys", "16"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        out.contains("present 4/4 decode, absent 16/16 bot"),
        "{out}"
    );
}

/// The two number forms of a count have one bound.
#[test]
fn a_count_is_bounded_in_both_forms() {
    for m in [
        "18446744073709551615",
        "1000000000000001",
        "2e15",
        "0",
        "1.5",
        "1e16",
    ] {
        let (code, out, err) = run(&["matrix", "--m", m]);
        assert_eq!(code, 4, "--m {m}: {out}{err}");
        assert!(err.contains("10^15"), "--m {m}: {err}");
    }
    assert_eq!(
        run(&["matrix", "--m", "1_000_000", "--format", "json"]).0,
        0
    );
    assert_eq!(
        run(&["matrix", "--m", "1000000000000000", "--format", "json"]).0,
        0
    );
}

/// A key is text, `0x`/`hex:` and hex digits, or `text:`: a text key that starts with `0x` is writable.
#[test]
fn key_forms_are_unambiguous() {
    let key_bytes = |key: &str| -> String {
        let v = json(&["trace", "dev-s", "--key", key, "--format", "json"]);
        v["fields"]["key_bytes"].as_str().unwrap().to_string()
    };
    assert_eq!(key_bytes("0x0102"), "2");
    assert_eq!(key_bytes("hex:0102"), "2");
    assert_eq!(key_bytes("user:1"), "6");
    assert_eq!(key_bytes("text:0x0102"), "6");
    assert_eq!(key_bytes("text:"), "0");
    let (code, _, err) = run(&["trace", "dev-s", "--key", "hex:010"]);
    assert_eq!(code, 4, "{err}");
    let (code, _, err) = run(&["trace", "dev-s", "--key", "0xzz"]);
    assert_eq!(code, 4, "{err}");
}

/// `trace` defaults to a small scale, so a paper recipe answers in seconds; `--m` still sets the scale.
#[test]
fn trace_of_a_paper_recipe_defaults_to_a_dev_scale() {
    let v = json(&[
        "trace",
        "lanepir-s@256",
        "--key",
        "user:1",
        "--format",
        "json",
    ]);
    let cells: u64 = v["fields"]["n_cells"].as_str().unwrap().parse().unwrap();
    assert!((20_000..=40_000).contains(&cells), "n_cells = {cells}");
    let v = json(&[
        "trace",
        "lanepir-s@256",
        "--key",
        "user:1",
        "--m",
        "5000",
        "--format",
        "json",
    ]);
    let cells: u64 = v["fields"]["n_cells"].as_str().unwrap().parse().unwrap();
    assert!((5_000..=10_000).contains(&cells), "n_cells = {cells}");
    let (_, help, _) = run(&["trace", "--help"]);
    assert!(help.contains("20 000"), "{help}");
    // README and help agree about `run`: the recipe's own scale unless `--m` is given
    let (_, help, _) = run(&["run", "--help"]);
    assert!(help.contains("recipe's own scale"), "{help}");
    let readme =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../README.md"))
            .expect("README.md");
    assert!(
        readme.contains("recipe's own scale") && !readme.contains("builds one at\ndev scale"),
        "README and `run --help` disagree"
    );
}

/// `--server` adds the server-side sizes it names, on the construction and on the adapter.
#[test]
fn trace_server_adds_what_the_help_says() {
    let plain = json(&["trace", "dev-s", "--key", "user:1", "--format", "json"]);
    let with = json(&[
        "trace", "dev-s", "--key", "user:1", "--server", "--format", "json",
    ]);
    assert!(plain["fields"].get("server_view").is_none());
    assert_eq!(with["fields"]["server_view"], "attached");
    let adapter = |v: &Value| v["children"][0]["fields"].clone();
    assert!(adapter(&plain).get("server_matrix_elements").is_none());
    assert!(adapter(&with).get("server_matrix_elements").is_some());
}

/// `run --out`: an unwritable path is exit 1 with the path named; an existing file is replaced, and the output
/// says so.
#[test]
fn run_out_reports_an_unwritable_path_and_a_replaced_file() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("no-such-dir").join("r.json");
    let (code, out, err) = run(&[
        "run",
        "dev-s",
        "--keys",
        "2",
        "--out",
        missing.to_str().unwrap(),
    ]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(
        err.contains("r.json") && err.starts_with("error: "),
        "{err}"
    );
    assert!(!missing.exists());
    let file = dir.path().join("r.json");
    std::fs::write(&file, "old").unwrap();
    let (code, out, err) = run(&[
        "run",
        "dev-s",
        "--keys",
        "2",
        "--out",
        file.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("replaced an existing file"), "{out}");
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("keyword-pir/result/v1")
    );
    let (_, out, _) = run(&[
        "run",
        "dev-s",
        "--keys",
        "2",
        "--out",
        dir.path().join("fresh.json").to_str().unwrap(),
    ]);
    assert!(!out.contains("replaced"), "{out}");
}

/// The report of `run` says where its randomness comes from.
#[test]
fn run_states_its_rng() {
    let (code, out, err) = run(&["run", "dev-s", "--keys", "2"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        out.contains("rng      fixed seed") && out.contains("must be fresh and secret"),
        "{out}"
    );
}

/// `explain-expr --json` carries no empty `notes` placeholder.
#[test]
fn explain_expr_json_has_no_placeholder_notes() {
    let v = json(&["explain-expr", "interleave(bff{arity=3})", "--json"]);
    assert!(v.get("notes").is_none(), "{v}");
    assert!(v.get("canonical").is_some());
}
