//! The `[sweep]` table of a sweep recipe.

use super::*;
use crate::error::Result;
use serde::{Deserialize, Serialize};

/// The `[sweep]` table of a sweep recipe, one strict struct per driver.
#[derive(Clone, Debug, PartialEq)]
pub enum Sweep {
    /// `driver = "expand"`: placement-only expansion study (Fig. expansion).
    Expand(ExpandSweep),
    /// `driver = "setup"`: Setup phase times of other recipes.
    Setup(SetupSweep),
    /// `driver = "appb"`: the App. B count of row-major servable keys.
    Appb(AppbSweep),
    /// `driver = "plan"`: Table I columns from `plan` only.
    Plan(PlanSweep),
}

/// Fields of `driver = "expand"`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpandSweep {
    /// Lane counts `L`.
    pub lanes: Vec<u32>,
    /// Placement policies (`anylane`, `hashlane`, `single`).
    pub policies: Vec<String>,
    /// The any-lane window eta.
    pub eta: u32,
    /// Lane counts at which `single` runs (D70: only `[1]`).
    pub single_lanes: Vec<u32>,
    /// Seeds, one placement per seed.
    pub seeds: Vec<u64>,
    /// Name of the derived figure file.
    pub output: String,
    /// Columns of the derived figure file.
    pub columns: Vec<String>,
    /// Gate band of D70: a new `e_mean` passes inside `[old e_min - band, old e_max + band]`.
    pub gate_band: f64,
    /// Parallel processes.
    pub jobs: u32,
}

/// Fields of `driver = "setup"`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupSweep {
    /// Base ids of the recipes whose Setup is timed.
    pub recipes: Vec<String>,
    /// Value sizes (variants `<recipe>@<value_bytes>`).
    pub value_bytes: Vec<u32>,
    /// Wall-clock trials per variant.
    pub trials: u32,
    /// `reference`, `parallel` or `none`.
    pub setup_mode: String,
    /// Recorded phase names.
    pub phases: Vec<String>,
    /// Derived columns (`encode_s`, `total_s`, `PLACE-SHARE`).
    pub derived: Vec<String>,
    /// Whether the db and hint digests must agree across trials (DET).
    pub check_digests_equal: bool,
}

/// Fields of `driver = "appb"`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppbSweep {
    /// Lane counts (the paper uses `[69]`).
    pub lanes: Vec<u32>,
    /// Seeds.
    pub seeds: Vec<u64>,
    /// Layout of the BFF array (`row-major`).
    pub layout: String,
    /// What is counted (`probes_share_a_lane`).
    pub count: String,
}

/// Fields of `driver = "plan"`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanSweep {
    /// Value sizes.
    pub value_bytes: Vec<u32>,
    /// Base ids of the rows.
    pub rows: Vec<String>,
    /// Plan columns reported.
    pub columns: Vec<String>,
}

impl Sweep {
    /// The driver name.
    #[must_use]
    pub fn driver(&self) -> &'static str {
        match self {
            Sweep::Expand(_) => "expand",
            Sweep::Setup(_) => "setup",
            Sweep::Appb(_) => "appb",
            Sweep::Plan(_) => "plan",
        }
    }

    pub(super) fn from_table(base: &str, t: &toml::Table) -> Result<Self> {
        let mut t = t.clone();
        let Some(toml::Value::String(driver)) = t.remove("driver") else {
            return Err(schema_err(
                base,
                "[sweep] needs driver = \"expand|setup|appb|plan\"",
            ));
        };
        let v = toml::Value::Table(t);
        let e = |e: toml::de::Error| schema_err(base, format!("[sweep] ({driver}): {e}"));
        let positive = |what: &str, x: u32| {
            if x == 0 {
                Err(schema_err(
                    base,
                    format!("[sweep] ({driver}): {what} must be positive"),
                ))
            } else {
                Ok(())
            }
        };
        let sweep = match driver.as_str() {
            "expand" => {
                let s: ExpandSweep = v.try_into().map_err(e)?;
                positive("jobs", s.jobs)?;
                Sweep::Expand(s)
            }
            "setup" => {
                let s: SetupSweep = v.try_into().map_err(e)?;
                positive("trials", s.trials)?;
                if s.value_bytes.contains(&0) {
                    return Err(schema_err(
                        base,
                        format!("[sweep] ({driver}): value_bytes must be positive"),
                    ));
                }
                Sweep::Setup(s)
            }
            "appb" => Sweep::Appb(v.try_into().map_err(e)?),
            "plan" => {
                let s: PlanSweep = v.try_into().map_err(e)?;
                if s.value_bytes.contains(&0) {
                    return Err(schema_err(
                        base,
                        format!("[sweep] ({driver}): value_bytes must be positive"),
                    ));
                }
                Sweep::Plan(s)
            }
            other => {
                return Err(schema_err(
                    base,
                    format!("[sweep] driver must be expand, setup, appb or plan, not `{other}`"),
                ));
            }
        };
        sweep
            .body()
            .map_err(|e| schema_err(base, format!("[sweep] ({driver}): cannot serialize: {e}")))?;
        Ok(sweep)
    }

    fn body(&self) -> std::result::Result<String, toml::ser::Error> {
        match self {
            Sweep::Expand(s) => toml::to_string(s),
            Sweep::Setup(s) => toml::to_string(s),
            Sweep::Appb(s) => toml::to_string(s),
            Sweep::Plan(s) => toml::to_string(s),
        }
    }

    pub(super) fn canonical(&self) -> String {
        // `from_table` serialized the body once, so the error arm is unreachable for a parsed sweep; a distinct
        // text (not an empty body) keeps a failure from hashing like a different sweep.
        let body = self
            .body()
            .unwrap_or_else(|e| format!("unserializable = {e:?}\n"));
        format!("sweep.driver = \"{}\"\n{}", self.driver(), body)
    }
}
