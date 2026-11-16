//! The D66 function values: rho policies and segment rules.

use super::tree::Value;
use crate::error::ValueError;

/// How rho is chosen (`rho=` of `anylane`). The zoo maps it to the core policy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RhoPolicy {
    /// `explicit(rho)`.
    Explicit(u32),
    /// `fit_square(fill)`.
    FitSquare {
        /// Target fill of the square matrix, in (0, 1].
        fill: f64,
    },
    /// `target_load(load, step, max_retries)`.
    TargetLoadNoBump {
        /// Target load, in (0, 1].
        load: f64,
        /// Growth step per retry, positive.
        step: f64,
        /// Maximum number of retries.
        max_retries: u32,
    },
}

/// How the SCF segment count is sized (`sizing=` of `scf`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SegmentRule {
    /// `pow2_load(load)`: a power of two with load at most `load`.
    Pow2AtMostLoad {
        /// The largest allowed load, in (0, 1].
        load: f64,
    },
    /// `from_num_items`: `RisePIR`'s default sizing (e = 2.10).
    FromNumItems,
}

impl From<RhoPolicy> for keyword_pir_core::lane::RhoPolicy {
    /// The core policy of an expression-level one: the one place that maps the grammar's `rho=` onto the plugin
    /// type (the typed zoo and the erased catalogue both use it).
    fn from(p: RhoPolicy) -> Self {
        match p {
            RhoPolicy::Explicit(r) => Self::Explicit(r),
            RhoPolicy::FitSquare { fill } => Self::FitSquare { fill },
            RhoPolicy::TargetLoadNoBump {
                load,
                step,
                max_retries,
            } => Self::TargetLoadNoBump {
                load,
                step,
                max_retries,
            },
        }
    }
}

/// The row policy of the hash-lane, first-fit (capped) and single-lane arms, which carry no `rho` parameter: the fit
/// starts at 95 percent load and grows by half a percent, up to 16 times, until no key is left unplaced (D98). The
/// typed zoo and the erased catalogue both take it from here.
pub const FIXED_LANE_RHO: keyword_pir_core::lane::RhoPolicy =
    keyword_pir_core::lane::RhoPolicy::TargetLoadNoBump {
        load: 0.95,
        step: 0.005,
        max_retries: 16,
    };

fn unit_interval(v: &Value, what: &'static str) -> Result<f64, ValueError> {
    match v.as_f64() {
        Some(x) if x > 0.0 && x <= 1.0 => Ok(x),
        _ => Err(ValueError::NotUnitInterval { what }),
    }
}

fn small_uint(v: &Value, what: &'static str) -> Result<u32, ValueError> {
    v.as_int()
        .and_then(|i| u32::try_from(i).ok())
        .ok_or(ValueError::NotSmallUint { what })
}

impl RhoPolicy {
    /// Read a `rho=` value (`fit_square(..)`, `target_load(..)`, `explicit(..)`).
    ///
    /// # Errors
    /// A [`ValueError`] when the value is not one of the three calls with valid arguments.
    pub fn from_value(v: &Value) -> Result<Self, ValueError> {
        match v {
            Value::Call(name, args) => match (name.as_str(), args.as_slice()) {
                ("fit_square", [fill]) => Ok(RhoPolicy::FitSquare {
                    fill: unit_interval(fill, "fit_square fill")?,
                }),
                ("target_load", [load, step, retries]) => {
                    let step = step
                        .as_f64()
                        .filter(|s| *s > 0.0 && s.is_finite())
                        .ok_or(ValueError::StepNotPositive)?;
                    Ok(RhoPolicy::TargetLoadNoBump {
                        load: unit_interval(load, "target_load load")?,
                        step,
                        max_retries: small_uint(retries, "target_load max_retries")?,
                    })
                }
                ("explicit", [rho]) => {
                    let r = small_uint(rho, "explicit rho")?;
                    if r == 0 {
                        return Err(ValueError::ExplicitZero);
                    }
                    Ok(RhoPolicy::Explicit(r))
                }
                ("fit_square" | "target_load" | "explicit", _) => {
                    Err(ValueError::Arity { name: name.clone() })
                }
                _ => Err(ValueError::UnknownRhoPolicy { name: name.clone() }),
            },
            _ => Err(ValueError::RhoForm),
        }
    }
}

impl SegmentRule {
    /// Read a `sizing=` value (`pow2_load(..)` or `from_num_items`).
    ///
    /// # Errors
    /// A [`ValueError`] when the value is not one of the two forms.
    pub fn from_value(v: &Value) -> Result<Self, ValueError> {
        match v {
            Value::Call(name, args) if name == "pow2_load" => match args.as_slice() {
                [load] => Ok(SegmentRule::Pow2AtMostLoad {
                    load: unit_interval(load, "pow2_load load")?,
                }),
                _ => Err(ValueError::Pow2LoadArity),
            },
            Value::Ident(s) if s == "from_num_items" => Ok(SegmentRule::FromNumItems),
            _ => Err(ValueError::SizingForm),
        }
    }
}
