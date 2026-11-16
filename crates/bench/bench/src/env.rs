// PORTED-FROM: LanePIR crates/lanepir-bench/src/env.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: `LANEPIR_*` becomes `KWPIR_*`; `RunMeta` gains `cpu`, `os`, `utc`, `framework_version`, `catalogue_hash` and `table` (the provenance of the JSON sidecar, `docs/bench.md`) and can be built from an explicit environment so the golden CSV test uses a fixed fake one; the pure-function tests are kept. `cpu` (from `/proc/cpuinfo` or `sysctl`), the OS release and `catalogue_hash` (a hash of the embedded recipes) are filled in rather than left as placeholders.

//! `RunMeta`: the run-level provenance every CSV row and the JSON sidecar carry, and `SetupMode`.
//!
//! `RunMeta::from_env()` reads the `KWPIR_*` variables that `scripts/lib.sh`'s `export_provenance()` sets, with
//! documented fallbacks, so a run outside any script still produces a well-formed, if less informative, row. Each
//! field's resolution is a small pure function taking the raw value, so the fallback logic is unit-tested without
//! mutating the process environment (`std::env::set_var` is unsafe under edition 2024; the workspace forbids
//! `unsafe`).
//!
//! `target_features` is computed at compile time: `cfg!(target_feature = "...")` over eight features, joined with
//! `+` in a fixed order, so a non-contract build (`-C target-cpu=native`) is visible in every row.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// How this binary was compiled, captured by `build.rs` at compile time (F-BENA-27), as opposed to what a script
/// exported when it ran: `RUSTFLAGS` and the `CARGO_PROFILE_*` variables that were set for this build, the
/// optimisation level and the full feature set of the target. It goes into every run record of `run.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildInfo {
    /// `rustc -vV` of the compiler that built the crate, on one line.
    pub rustc_vv: String,
    /// The encoded `RUSTFLAGS` of the build (`-D warnings` and the like included), space separated.
    pub rustflags: String,
    /// `OPT_LEVEL` of the profile.
    pub opt_level: String,
    /// `DEBUG` of the profile.
    pub debug: String,
    /// `PROFILE`: `release` or `debug`.
    pub profile: String,
    /// The target triple.
    pub target: String,
    /// Every feature of the target that was enabled, comma separated (`CARGO_CFG_TARGET_FEATURE`).
    pub target_features: String,
    /// The `CARGO_PROFILE_*` variables that were set, as `NAME=value`, space separated.
    pub profile_env: String,
}

impl BuildInfo {
    /// The build of this binary.
    #[must_use]
    pub fn current() -> Self {
        Self {
            rustc_vv: env!("KWPIR_BUILD_RUSTC_VV").to_string(),
            rustflags: env!("KWPIR_BUILD_RUSTFLAGS").to_string(),
            opt_level: env!("KWPIR_BUILD_OPT_LEVEL").to_string(),
            debug: env!("KWPIR_BUILD_DEBUG").to_string(),
            profile: env!("KWPIR_BUILD_PROFILE").to_string(),
            target: env!("KWPIR_BUILD_TARGET").to_string(),
            target_features: env!("KWPIR_BUILD_TARGET_FEATURES").to_string(),
            profile_env: env!("KWPIR_BUILD_PROFILE_ENV").to_string(),
        }
    }

    /// What differs from the reference build of the contract: `RUSTFLAGS` that can change code generation, a
    /// `CARGO_PROFILE_*` variable. Empty for the paper's build. Lint flags (`-D warnings`, `-W`, `-A`, `-F`,
    /// `--cap-lints`) do not change code and are not listed. The optimisation level and the other settings of
    /// `Cargo.toml` are in the record, not judged (the `test` profile builds at 2).
    #[must_use]
    pub fn deviations(&self) -> Vec<String> {
        let mut out = Vec::new();
        let flags = codegen_flags(&self.rustflags);
        if !flags.is_empty() {
            out.push(format!("RUSTFLAGS {}", flags.join(" ")));
        }
        if !self.profile_env.is_empty() {
            out.push(self.profile_env.clone());
        }
        out
    }
}

/// The flags of `flags` that are not lint levels.
fn codegen_flags(flags: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut tokens = flags.split_whitespace();
    while let Some(t) = tokens.next() {
        let lint_letter = |t: &str| ["-D", "-W", "-A", "-F"].contains(&t);
        if lint_letter(t) || t == "--cap-lints" {
            tokens.next(); // its value
        } else if t.len() > 2 && lint_letter(&t[..2]) || t.starts_with("--cap-lints=") {
            // a lint flag with its value attached
        } else {
            out.push(t);
        }
    }
    out
}

/// The run-level provenance of one process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunMeta {
    /// `KWPIR_RUN_ID`: `YYYYmmddTHHMMSSZ-<hostshort>`, set once per script invocation. Falls back to
    /// `YYYYmmddTHHMMSSZ-manual-<pid>`: the same sortable timestamp prefix, because the report takes the latest
    /// run of a group by comparing run ids as text, so a manual run sorts by its time among the script runs.
    pub run_id: String,
    /// `KWPIR_GIT_COMMIT`: 12 hex digits, `-dirty` suffixed for a dirty tree. Falls back to `unknown`.
    pub git_commit: String,
    /// `KWPIR_MACHINE`: `<host> | <cpu model>`, commas mapped to `;`. Falls back to `unknown`.
    pub machine: String,
    /// `KWPIR_CPU`: the CPU model. Falls back to the model read from `/proc/cpuinfo` or `sysctl` (see
    /// [`RunMeta::from_env`]), then to `unknown`.
    pub cpu: String,
    /// `KWPIR_RUSTC`: the full `rustc --version`. Falls back to `unknown`.
    pub rustc: String,
    /// `KWPIR_RUSTFLAGS`. Falls back to `none`.
    pub rustflags: String,
    /// Compile-time CPU/SIMD feature string.
    pub target_features: String,
    /// The operating system: `std::env::consts::OS`, with the release (`PRETTY_NAME` of `/etc/os-release`) in
    /// parentheses when the process reads it (`linux (Ubuntu 24.04.5 LTS)`).
    pub os: String,
    /// UTC time at which the run metadata was read (`from_env`), early in the process, `YYYY-MM-DDTHH:MM:SSZ`.
    pub utc: String,
    /// The version of this crate (the framework version).
    pub framework_version: String,
    /// `sha256:<hex>` of the embedded recipes (the catalogue): every `(stem, text)` of
    /// `keyword_pir_zoo::EMBEDDED` in order, each as `<stem>\0<text>\0`.
    pub catalogue_hash: String,
    /// `KWPIR_TABLE`: `t2`, `t3`, `setup`, `exp` or `dev`, set by the reproduce step. Empty when unset.
    pub table: String,
}

/// Which phases of a setup (or preamble) were single-threaded, the `setup_mode` provenance column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupMode {
    /// Every preamble or setup phase was single-threaded (the paper's timed regime).
    Reference,
    /// Some preamble or setup phase used a parallel twin.
    Parallel,
    /// No setup at all in this run (params, placement studies).
    None,
}

impl SetupMode {
    /// `reference`, `parallel` or `none`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reference => "reference",
            Self::Parallel => "parallel",
            Self::None => "none",
        }
    }
}

impl std::fmt::Display for SetupMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

const FEATURE_NAMES: [&str; 8] = [
    "sse2", "sse4.2", "avx", "avx2", "fma", "avx512f", "neon", "sve",
];

impl RunMeta {
    /// Read every field from its `KWPIR_*` environment variable, with the fallbacks of the field docs. A CPU
    /// that `KWPIR_CPU` does not name is read from the machine, and the OS release is added to `os`; a
    /// fixed lookup ([`RunMeta::from_lookup`]) never reads the machine.
    #[must_use]
    pub fn from_env() -> Self {
        let mut m = Self::from_lookup(|k| std::env::var(k).ok(), now_unix_secs());
        if m.cpu == "unknown" {
            if let Some(cpu) = detect_cpu() {
                m.cpu = cpu;
            }
        }
        if let Some(release) = os_release() {
            m.os = format!("{} ({release})", m.os);
        }
        m
    }

    /// Build from an arbitrary lookup (the golden tests pass a fixed one).
    #[must_use]
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>, now_unix_secs: u64) -> Self {
        Self {
            run_id: resolve_run_id(
                get("KWPIR_RUN_ID").as_deref(),
                now_unix_secs,
                std::process::id(),
            ),
            git_commit: env_or(get("KWPIR_GIT_COMMIT").as_deref(), "unknown"),
            machine: keyword_pir_recipe::result::csv_escape(&env_or(
                get("KWPIR_MACHINE").as_deref(),
                "unknown",
            )),
            cpu: env_or(get("KWPIR_CPU").as_deref(), "unknown"),
            rustc: env_or(get("KWPIR_RUSTC").as_deref(), "unknown"),
            rustflags: env_or(get("KWPIR_RUSTFLAGS").as_deref(), "none"),
            target_features: target_features_string(),
            os: std::env::consts::OS.to_string(),
            utc: utc_string(now_unix_secs),
            framework_version: env!("CARGO_PKG_VERSION").to_string(),
            catalogue_hash: catalogue_hash(),
            table: env_or(get("KWPIR_TABLE").as_deref(), ""),
        }
    }
}

/// `sha256:<hex>` of the embedded recipes (see [`RunMeta::catalogue_hash`]).
fn catalogue_hash() -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for (stem, text) in keyword_pir_zoo::EMBEDDED {
        h.update(stem.as_bytes());
        h.update([0]);
        h.update(text.as_bytes());
        h.update([0]);
    }
    let mut out = String::from("sha256:");
    for b in h.finalize() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// The `model name` line of `/proc/cpuinfo` text (the first processor).
fn cpu_from_cpuinfo(text: &str) -> Option<String> {
    text.lines()
        .find_map(|l| l.strip_prefix("model name"))
        .and_then(|rest| rest.split_once(':'))
        .map(|(_, v)| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// The CPU model of this machine: `/proc/cpuinfo` on Linux, `sysctl` on macOS.
fn detect_cpu() -> Option<String> {
    if let Some(m) = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|t| cpu_from_cpuinfo(&t))
    {
        return Some(m);
    }
    let out = std::process::Command::new("sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !s.is_empty()).then_some(s)
}

/// `PRETTY_NAME` of `/etc/os-release` text.
fn release_from_os_release(text: &str) -> Option<String> {
    text.lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|v| v.trim().trim_matches('"').to_string())
        .filter(|v| !v.is_empty())
}

fn os_release() -> Option<String> {
    release_from_os_release(&std::fs::read_to_string("/etc/os-release").ok()?)
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `env_value` if present and non-empty, else `fallback`.
fn env_or(env_value: Option<&str>, fallback: &str) -> String {
    match env_value {
        Some(v) if !v.is_empty() => v.to_string(),
        _ => fallback.to_string(),
    }
}

/// `run_id`: the environment value, else `YYYYmmddTHHMMSSZ-manual-<pid>`, the format of `scripts/lib.sh`
/// `default_run_id` with `manual-<pid>` in place of the host (the pid keeps two runs of one second apart).
fn resolve_run_id(env_value: Option<&str>, now_unix_secs: u64, pid: u32) -> String {
    match env_value {
        Some(v) if !v.is_empty() => v.to_string(),
        _ => format!("{}-manual-{pid}", compact_utc(now_unix_secs)),
    }
}

/// `YYYYmmddTHHMMSSZ` from Unix seconds.
fn compact_utc(secs: u64) -> String {
    utc_string(secs).replace(['-', ':'], "")
}

/// `flags[i]` corresponds to `FEATURE_NAMES[i]`; joined with `+`, or `none`.
fn features_from(flags: [bool; 8]) -> String {
    let joined = FEATURE_NAMES
        .iter()
        .zip(flags)
        .filter_map(|(name, present)| present.then_some(*name))
        .collect::<Vec<_>>()
        .join("+");
    if joined.is_empty() {
        "none".to_string()
    } else {
        joined
    }
}

fn target_features_string() -> String {
    features_from([
        cfg!(target_feature = "sse2"),
        cfg!(target_feature = "sse4.2"),
        cfg!(target_feature = "avx"),
        cfg!(target_feature = "avx2"),
        cfg!(target_feature = "fma"),
        cfg!(target_feature = "avx512f"),
        cfg!(target_feature = "neon"),
        cfg!(target_feature = "sve"),
    ])
}

/// `YYYY-MM-DDTHH:MM:SSZ` from Unix seconds (civil-from-days, proleptic Gregorian).
fn utc_string(secs: u64) -> String {
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let rem = secs % 86_400;
    let (h, mi, s) = (rem / 3600, rem % 3600 / 60, rem % 60);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(rustflags: &str, profile_env: &str, opt_level: &str) -> BuildInfo {
        BuildInfo {
            rustc_vv: "rustc 1.85.0".into(),
            rustflags: rustflags.into(),
            opt_level: opt_level.into(),
            debug: "false".into(),
            profile: "release".into(),
            target: "x86_64-unknown-linux-gnu".into(),
            target_features: "fxsr,sse,sse2".into(),
            profile_env: profile_env.into(),
        }
    }

    /// F-BENA-27: what changes the build is a deviation; lint levels are not.
    #[test]
    fn a_build_with_other_codegen_than_the_papers_has_deviations() {
        assert!(build("", "", "3").deviations().is_empty());
        for lint in [
            "-D warnings",
            "-Dwarnings",
            "-W clippy::all -A dead_code",
            "--cap-lints warn",
        ] {
            assert!(build(lint, "", "3").deviations().is_empty(), "{lint}");
        }
        for flags in [
            "-C target-feature=+sse4.1",
            "-Ctarget-cpu=native",
            "-D warnings -C target-feature=+popcnt",
        ] {
            assert_eq!(build(flags, "", "3").deviations().len(), 1, "{flags}");
        }
        assert_eq!(
            build("", "CARGO_PROFILE_BENCH_LTO=false", "3").deviations(),
            ["CARGO_PROFILE_BENCH_LTO=false"]
        );
        // The optimisation level is recorded, not judged (the test profile builds at 2).
        assert!(build("", "", "2").deviations().is_empty());
    }

    #[test]
    fn the_build_of_this_binary_is_captured() {
        let b = BuildInfo::current();
        assert!(b.rustc_vv.contains("rustc"), "{b:?}");
        assert!(
            b.target_features.contains("sse2") || b.target_features.contains("neon"),
            "{b:?}"
        );
        assert!(!b.target.is_empty());
    }

    #[test]
    fn run_id_prefers_the_environment_then_falls_back_to_manual() {
        assert_eq!(
            resolve_run_id(Some("20261010T000000Z-vm"), 1_800_000_000, 7),
            "20261010T000000Z-vm"
        );
        assert_eq!(
            resolve_run_id(None, 1_791_619_200, 4242),
            "20261010T080000Z-manual-4242"
        );
        assert_eq!(resolve_run_id(Some(""), 0, 1), "19700101T000000Z-manual-1");
    }

    /// F-BENA-15: the report compares run ids as text; a manual run sorts by its time among the script runs
    /// (it used to be `manual-<secs>`, which is above every `2026...` id).
    #[test]
    fn a_manual_run_id_sorts_between_an_older_and_a_newer_script_id() {
        let older = "20261011T083155Z-ip-172-31-38-195";
        let newer = "20261012T000000Z-ip-172-31-38-195";
        // 2026-10-11 12:00:00 UTC
        let manual = resolve_run_id(None, 1_791_720_000, 99);
        assert!(
            older < manual.as_str() && manual.as_str() < newer,
            "{manual}"
        );
        assert_ne!(
            manual,
            resolve_run_id(None, 1_791_720_000, 100),
            "the pid separates runs"
        );
    }

    #[test]
    fn env_or_treats_empty_as_unset() {
        assert_eq!(env_or(Some("x"), "d"), "x");
        assert_eq!(env_or(Some(""), "d"), "d");
        assert_eq!(env_or(None, "d"), "d");
    }

    #[test]
    fn features_join_in_fixed_order() {
        assert_eq!(features_from([false; 8]), "none");
        assert_eq!(
            features_from([true, false, false, true, false, false, false, false]),
            "sse2+avx2"
        );
        assert_eq!(
            features_from([false, false, false, false, false, false, true, false]),
            "neon"
        );
    }

    #[test]
    fn utc_formats_known_instants() {
        assert_eq!(utc_string(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_string(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(utc_string(1_791_619_200), "2026-10-10T08:00:00Z");
    }

    #[test]
    fn the_cpu_and_the_os_release_are_read_from_their_files() {
        let cpuinfo = "processor\t: 0\nvendor_id\t: AuthenticAMD\nmodel name\t: AMD EPYC 9R14 16-Core Processor\n\
                       processor\t: 1\nmodel name\t: other\n";
        assert_eq!(
            cpu_from_cpuinfo(cpuinfo).as_deref(),
            Some("AMD EPYC 9R14 16-Core Processor")
        );
        assert_eq!(cpu_from_cpuinfo("processor : 0\n"), None);
        assert_eq!(
            release_from_os_release("NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 24.04.5 LTS\"\n")
                .as_deref(),
            Some("Ubuntu 24.04.5 LTS")
        );
        assert_eq!(release_from_os_release("NAME=x\n"), None);
    }

    #[test]
    fn the_catalogue_hash_is_a_sha256_of_the_embedded_recipes() {
        let h = catalogue_hash();
        assert!(
            h.starts_with("sha256:") && h.len() == "sha256:".len() + 64,
            "{h}"
        );
        assert_eq!(h, catalogue_hash());
        assert_eq!(RunMeta::from_lookup(|_| None, 0).catalogue_hash, h);
    }

    #[test]
    fn a_fixed_lookup_gives_a_fixed_meta() {
        let meta = RunMeta::from_lookup(
            |k| match k {
                "KWPIR_RUN_ID" => Some("RID".into()),
                "KWPIR_MACHINE" => Some("host | AMD EPYC, 7B12".into()),
                "KWPIR_TABLE" => Some("t2".into()),
                _ => None,
            },
            0,
        );
        assert_eq!(meta.run_id, "RID");
        assert_eq!(meta.machine, "host | AMD EPYC; 7B12");
        assert_eq!(meta.table, "t2");
        assert_eq!(meta.rustflags, "none");
        assert_eq!(meta.git_commit, "unknown");
    }
}
