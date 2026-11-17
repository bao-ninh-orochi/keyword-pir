//! `run` and `trace`: build a recipe on a small store and check it.
//!
//! Both go through the typed zoo dispatcher when it has an arm for the recipe (`path = typed`) and through
//! `assemble` otherwise (`path = dyn`). One body, `Job::go`, serves both: it is written against the small
//! [`Scheme`] trait, which a typed construction and an erased one both implement.
//!
//! Timings come from the core `Stopwatch` and are indicative: every document stamps `contract = false` (D37).

mod job;
mod scheme;
mod sidecar;
mod store;
mod trace;

pub use job::{Done, Job, RunReport};
pub use scheme::{Built, Dyn, Scheme, Typed};
pub use sidecar::{failed_checks, judge_pins};
pub use store::{parse_key, synthetic_store};
pub use trace::trace;

use job::execute_job;
use sidecar::{mean_ms, pin_status, prepare, secs, sidecar};

use crate::args::{MAX_RUN_KEYS, RunArgs};
use crate::explain::group;
use crate::target::is_insecure;
use crate::{CmdResult, Ctx, Failure, Output, exit};
use keyword_pir_recipe::DeltaTarget;
use keyword_pir_recipe::result::RESULT_SCHEMA;
use std::fmt::Write as _;

/// `run`.
///
/// # Errors
/// A [`Failure`] with its exit code: usage (4) for a bad argument, incompatible (2) for a refused combination, internal (1) otherwise. Exit 3 (a failed check) is returned as an `Output`, not an error.
pub fn run(ctx: &Ctx, a: &RunArgs) -> CmdResult {
    if a.keys == 0 {
        return Err(Failure::usage("--keys must be at least 1"));
    }
    if a.keys > MAX_RUN_KEYS {
        return Err(Failure::usage(format!(
            "--keys {} is above the cap of 2^20 = {MAX_RUN_KEYS}",
            a.keys
        )));
    }
    let r = prepare(ctx, &a.variant, a.m, None, a.allow_insecure)?;
    let store = synthetic_store(&r)?;
    let job = Job::Run {
        recipe: &r,
        store: &store,
        keys: a.keys,
    };
    let done = match execute_job(&ctx.reg, &r, &job) {
        Ok(d) => d,
        Err(f) if f.code == exit::INCOMPATIBLE && r.expect_failure.is_some() => {
            let want = r.expect_failure.clone().unwrap_or_default();
            if f.message.contains(&want) {
                return Ok(Output::ok(format!(
                    "{}  path = documented refusal\nrefused  {}\nexpected {want}: the recipe documents this failure\n",
                    r.variant, f.message
                )));
            }
            return Err(Failure {
                code: exit::CHECK,
                message: format!("expected {want}, got: {}", f.message),
            });
        }
        Err(f) => return Err(f),
    };
    if let Some(want) = &r.expect_failure {
        // A documented why-not that builds is no longer one: the recipe or the code changed.
        return Err(Failure {
            code: exit::CHECK,
            message: format!("expected {want}, but the build succeeded"),
        });
    }
    let Done::Run(rep) = done else {
        return Err(Failure::internal("run produced a trace"));
    };
    let (pins, pins_ok) = pin_status(ctx, &r, &rep.built);
    let insecure = is_insecure(&r);
    let mut s = String::new();
    let _ = writeln!(
        s,
        "{}  path = {}  contract = false{}",
        r.variant,
        rep.path,
        if insecure { "  INSECURE" } else { "" }
    );
    let _ = writeln!(s, "name     {}", rep.name);
    let phases: Vec<String> = rep
        .phases
        .iter()
        .map(|(n, ns)| format!("{n} {}", secs(*ns)))
        .collect();
    let _ = writeln!(
        s,
        "build    {}   total {}   (setup phases; indicative, contract=false)",
        phases.join("  "),
        secs(rep.setup_ns)
    );
    let _ = writeln!(
        s,
        "checks   present {}/{} decode, absent {}/{} bot, pins {pins}",
        rep.present.0, rep.present.1, rep.absent.0, rep.absent.1
    );
    let b = &rep.bounds;
    let target = match r.checks.delta_target {
        DeltaTarget::None => "none".to_string(),
        DeltaTarget::Log2(d) => {
            let met = b.delta.total.log2() <= f64::from(d);
            format!("{d}: {}", if met { "met" } else { "MISSED" })
        }
    };
    let delta_missed = matches!(r.checks.delta_target, DeltaTarget::Log2(d) if b.delta.total.log2() > f64::from(d));
    let _ = writeln!(
        s,
        "bounds   {}: delta <= 2^{:.2}  xi <= 2^{:.2}  (delta_target {target})",
        b.theorem,
        b.delta.total.log2(),
        b.xi.total.log2()
    );
    let wire_ok = rep.wire.0 == rep.built.query_bytes && rep.wire.1 == rep.built.answer_bytes;
    let _ = writeln!(
        s,
        "wire     query {} B, answer {} B, public {} B (payload bytes; equal to the cost columns: {wire_ok})",
        rep.wire.0, rep.wire.1, rep.wire.2
    );
    let _ = writeln!(
        s,
        "drift    e: planned {:.4} vs built {:.4}   rho: planned {} vs built {}   cells: planned {} vs built {}",
        rep.plan.cost.expansion,
        rep.built.expansion,
        rep.plan
            .cost
            .rho
            .map_or("-".to_string(), |v| group(u64::from(v))),
        rep.built
            .rho
            .map_or("-".to_string(), |v| group(u64::from(v))),
        group(rep.plan.cost.n_cells),
        group(rep.built.n_cells)
    );
    let _ = writeln!(
        s,
        "rng      fixed seed (reproducible check; a client's query randomness must be fresh and secret)"
    );
    let _ = writeln!(
        s,
        "timing   query {:.3} ms, answer {:.3} ms, recover {:.3} ms (means over {} lookups; indicative)",
        mean_ms(&rep.query_ns),
        mean_ms(&rep.answer_ns),
        mean_ms(&rep.recover_ns),
        rep.answer_ns.len()
    );
    if let Some(out) = &a.out {
        let doc = sidecar(ctx, &r, &rep, &pins, insecure);
        let text =
            serde_json::to_string_pretty(&doc).map_err(|e| Failure::internal(e.to_string()))?;
        let replaced = out.exists();
        std::fs::write(out, format!("{text}\n"))
            .map_err(|e| Failure::internal(format!("{}: {e}", out.display())))?;
        let _ = writeln!(
            s,
            "wrote    {} (schema {RESULT_SCHEMA}, path={}, contract=false{})",
            out.display(),
            rep.path,
            if replaced {
                ", replaced an existing file"
            } else {
                ""
            }
        );
    }
    let failed = failed_checks(rep.present, rep.absent, wire_ok, pins_ok, delta_missed);
    // The failure summary goes to stderr, as the one of `docs --check` does; the report stays on stdout.
    let err = if failed.is_empty() {
        String::new()
    } else {
        format!("FAILED   {} (exit 3)\n", failed.join(", "))
    };
    Ok(Output {
        text: s,
        err,
        code: if failed.is_empty() {
            exit::OK
        } else {
            exit::CHECK
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyword_pir_core::{ConstructionKind, CostOrigin, CostReport};
    use keyword_pir_recipe::{PinTable, PinValue};
    use keyword_pir_zoo::PinFacts;

    fn built() -> CostReport {
        CostReport {
            schema: 1,
            construction: ConstructionKind::Linear,
            pir: "simple".into(),
            adapter: "pla".into(),
            origin: CostOrigin::Built,
            m: 1_000_000,
            value_bytes: 256,
            kappa: 9,
            w: 235,
            instances: 1,
            queries: 1,
            answers: 1,
            n_cells: 1_180_000,
            expansion: 1.18,
            rho: Some(1000),
            lanes: Some(7),
            answer_cells: 1,
            work_multiple: 1.0,
            server_extra_ops: 0,
            padding_cells: 0,
            query_bytes: 8,
            answer_bytes: 16,
            hint_bytes: 0,
            pir_public_bytes: 0,
            client_key_bytes: 0,
            upload_bytes: 0,
            adapter_seed_bytes: 0,
            client_map_bytes: 311_280,
            server_storage_bytes: 0,
        }
    }

    /// D144: `run.json` carries `upload_bytes` only for a client-keyed PIR; every other record is unchanged.
    #[test]
    fn upload_is_in_the_run_record_only_when_there_is_one() {
        let mut c = built();
        assert!(!sidecar::cost_map(&c).contains_key("upload_bytes"));
        c.upload_bytes = 8;
        assert!(matches!(
            sidecar::cost_map(&c).get("upload_bytes"),
            Some(keyword_pir_recipe::result::Scalar::Int(8))
        ));
    }

    fn pins() -> PinTable {
        PinFacts::from_cost(&built()).to_table()
    }

    #[test]
    fn matching_pins_are_ok_and_missing_pins_are_unpinned() {
        assert_eq!(
            judge_pins(Some(&pins()), &built()),
            ("ok".to_string(), true)
        );
        assert_eq!(judge_pins(None, &built()), ("unpinned".to_string(), true));
        assert_eq!(
            judge_pins(Some(&PinTable::new()), &built()),
            ("unpinned".to_string(), true)
        );
    }

    #[test]
    fn a_difference_in_any_pin_key_alone_is_drift() {
        // the bench's five keys: each differing alone, including the two the CLI used to skip
        for (key, value) in [
            ("map_bytes", PinValue::Int(311_281)),
            ("expansion", PinValue::Float(1.19)),
            ("n_cells", PinValue::Int(1)),
            ("rho", PinValue::Int(1)),
            ("lanes", PinValue::Int(1)),
        ] {
            let mut t = pins();
            t.insert(key.into(), value);
            let (text, ok) = judge_pins(Some(&t), &built());
            assert!(!ok && text.starts_with("drift"), "{key}: {text}");
            assert!(text.contains(key), "{key}: {text}");
        }
    }

    #[test]
    fn a_pin_that_is_not_a_number_of_the_right_type_is_drift() {
        let mut t = PinTable::new();
        t.insert("expansion".into(), PinValue::Str("1.18".into()));
        assert!(!judge_pins(Some(&t), &built()).1);
        let mut t = PinTable::new();
        t.insert("n_cells".into(), PinValue::Float(1_180_000.0));
        assert!(!judge_pins(Some(&t), &built()).1);
    }

    /// The verdict of a paper-scale recipe, without building one: what `run` prints as `pins ..` and turns into
    /// exit 3 through `failed_checks`.
    #[test]
    fn a_paper_scale_run_compares_its_pins_and_a_dev_scale_run_does_not() {
        let text = |m: &str, pin: &str| {
            format!(
                r#"schema = "keyword-pir/recipe/v1"
[recipe]
id = "pinned"
title = "t"
construction = "linear"
tables = []
paper = "test"
tags = ["dev"]
[pir]
id = "simple"
kappa = 9
[adapter]
expr = "anylane(ribbon{{beta=128,f=64}})"
[store]
m = {m}
workload = "synthetic"
[variants]
value_bytes = [32]
[seeds]
master = "label:keyword-pir/pinned"
[profile]
name = "reference"
[checks]
present = 4
absent = 4
delta_target = "none"
[expect."32"]
n_cells = {pin}
"#
            )
        };
        let ctx_of = |m: &str, pin: u64| {
            let r = keyword_pir_recipe::Recipe::parse_named("pinned", &text(m, &pin.to_string()))
                .unwrap();
            let resolved = r.resolve_default().unwrap();
            let mut reg = keyword_pir_catalogue::builtin();
            keyword_pir_catalogue::register_recipes(&mut reg, std::slice::from_ref(&r)).unwrap();
            (
                Ctx {
                    reg,
                    recipes: vec![r],
                },
                resolved,
            )
        };
        let cells = built().n_cells;
        // paper scale: the pin matches, or it drifts
        let (ctx, r) = ctx_of("1_000_000", cells);
        assert!(r.is_paper_scale());
        let (verdict, ok) = pin_status(&ctx, &r, &built());
        assert_eq!((verdict.as_str(), ok), ("ok", true));
        let (ctx, r) = ctx_of("1_000_000", cells + 1);
        let (verdict, ok) = pin_status(&ctx, &r, &built());
        assert!(
            !ok && verdict.starts_with("drift") && verdict.contains("n_cells"),
            "{verdict}"
        );
        assert_eq!(failed_checks((4, 4), (4, 4), true, ok, false), ["pins"]);
        // off paper scale the pins do not apply, whatever they say
        let (ctx, r) = ctx_of("1000", cells + 1);
        let (verdict, ok) = pin_status(&ctx, &r, &built());
        assert!(ok && verdict.starts_with("n/a"), "{verdict}");
    }

    #[test]
    fn a_wire_size_that_differs_from_the_cost_columns_fails_the_run() {
        assert!(failed_checks((4, 4), (4, 4), true, true, false).is_empty());
        let f = failed_checks((4, 4), (4, 4), false, true, false);
        assert_eq!(f, ["wire bytes differ from the cost columns"]);
        let f = failed_checks((3, 4), (4, 4), true, false, true);
        assert_eq!(f, ["present keys", "pins", "delta target"]);
    }
}
