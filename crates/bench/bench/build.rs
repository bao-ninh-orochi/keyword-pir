//! Captures how this binary was compiled, so a run record says what built it instead of what a script exported
//! (F-BENA-27): `rustc -vV`, the encoded `RUSTFLAGS`, the optimisation level, the debug setting, the target and
//! its full feature set, and every `CARGO_PROFILE_*` variable that was set. They become `KWPIR_BUILD_*`
//! constants read by `src/env.rs` through `env!`.

use std::process::Command;

/// The profile variables that scripts refuse (`scripts/lib.sh`, `KWPIR_CONTRACT_ENV_RE`), so that setting one
/// of them reruns this script.
const PROFILE_KEYS: [&str; 9] = [
    "LTO",
    "CODEGEN_UNITS",
    "DEBUG",
    "OPT_LEVEL",
    "PANIC",
    "STRIP",
    "DEBUG_ASSERTIONS",
    "OVERFLOW_CHECKS",
    "INCREMENTAL",
];

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

/// A value on one line: `rustc-env` values cannot hold a newline.
fn one_line(s: &str) -> String {
    s.trim().replace(['\n', '\r'], "; ")
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=RUSTC");
    println!("cargo:rerun-if-env-changed=CARGO_ENCODED_RUSTFLAGS");
    for profile in ["BENCH", "RELEASE", "DEV", "TEST"] {
        for key in PROFILE_KEYS {
            println!("cargo:rerun-if-env-changed=CARGO_PROFILE_{profile}_{key}");
        }
    }
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let vv = Command::new(rustc)
        .arg("-vV")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map_or_else(
            || "unknown".to_string(),
            |o| one_line(&String::from_utf8_lossy(&o.stdout)),
        );
    // The 0x1f separator of the encoded flags becomes a space.
    let flags = var("CARGO_ENCODED_RUSTFLAGS").replace('\u{1f}', " ");
    let mut profile_env: Vec<String> = std::env::vars()
        .filter(|(k, _)| k.starts_with("CARGO_PROFILE_"))
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    profile_env.sort();
    for (name, value) in [
        ("RUSTC_VV", vv),
        ("RUSTFLAGS", one_line(&flags)),
        ("OPT_LEVEL", var("OPT_LEVEL")),
        ("DEBUG", var("DEBUG")),
        ("PROFILE", var("PROFILE")),
        ("TARGET", var("TARGET")),
        ("TARGET_FEATURES", var("CARGO_CFG_TARGET_FEATURE")),
        ("PROFILE_ENV", profile_env.join(" ")),
    ] {
        println!("cargo:rustc-env=KWPIR_BUILD_{name}={value}");
    }
}
