//! The provenance block of the `run` sidecar, filled the way the bench fills its CSV columns: from the `KWPIR_*`
//! variables, `unknown` where there is none, and the clock for `utc` (D37, D83). No field is empty.
use keyword_pir_recipe::result::Provenance;
use std::time::{SystemTime, UNIX_EPOCH};

/// The provenance of a run now, read from the environment.
#[must_use]
pub fn from_env(catalogue_hash: String) -> Provenance {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    from_lookup_pid(
        |k| std::env::var(k).ok(),
        secs,
        std::process::id(),
        catalogue_hash,
    )
}

/// The provenance from an arbitrary lookup of `KWPIR_*` variables and a time in Unix seconds (process id 0).
pub fn from_lookup(
    get: impl Fn(&str) -> Option<String>,
    unix_secs: u64,
    catalogue_hash: String,
) -> Provenance {
    from_lookup_pid(get, unix_secs, 0, catalogue_hash)
}

/// [`from_lookup`] with the process id of the fallback run id. Without `KWPIR_RUN_ID` the id is
/// `YYYYmmddTHHMMSSZ-manual-<pid>`, the format of the scripts' ids and of the bench's fallback, because a report
/// takes the latest run of a group by comparing run ids as text, and `manual-<secs>` sorts above every
/// `20261011T...` id (F-BENA-15).
pub fn from_lookup_pid(
    get: impl Fn(&str) -> Option<String>,
    unix_secs: u64,
    pid: u32,
    catalogue_hash: String,
) -> Provenance {
    let or = |key: &str, fallback: &str| match get(key) {
        Some(v) if !v.is_empty() => v,
        _ => fallback.to_string(),
    };
    Provenance {
        run_id: or(
            "KWPIR_RUN_ID",
            &format!(
                "{}-manual-{pid}",
                utc_string(unix_secs).replace(['-', ':'], "")
            ),
        ),
        framework_version: env!("CARGO_PKG_VERSION").to_string(),
        git_commit: or("KWPIR_GIT_COMMIT", "unknown"),
        catalogue_hash,
        machine: or("KWPIR_MACHINE", "unknown"),
        cpu: or("KWPIR_CPU", "unknown"),
        rustc: or("KWPIR_RUSTC", "unknown"),
        rustflags: or("KWPIR_RUSTFLAGS", "none"),
        target_features: target_features(),
        os: std::env::consts::OS.to_string(),
        utc: utc_string(unix_secs),
    }
}

fn target_features() -> String {
    let joined = [
        ("sse2", cfg!(target_feature = "sse2")),
        ("sse4.2", cfg!(target_feature = "sse4.2")),
        ("avx", cfg!(target_feature = "avx")),
        ("avx2", cfg!(target_feature = "avx2")),
        ("fma", cfg!(target_feature = "fma")),
        ("avx512f", cfg!(target_feature = "avx512f")),
        ("neon", cfg!(target_feature = "neon")),
        ("sve", cfg!(target_feature = "sve")),
    ]
    .into_iter()
    .filter_map(|(name, on)| on.then_some(name))
    .collect::<Vec<_>>()
    .join("+");
    if joined.is_empty() {
        "none".to_string()
    } else {
        joined
    }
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

    fn fields(p: &Provenance) -> Vec<&str> {
        vec![
            &p.run_id,
            &p.framework_version,
            &p.git_commit,
            &p.catalogue_hash,
            &p.machine,
            &p.cpu,
            &p.rustc,
            &p.rustflags,
            &p.target_features,
            &p.os,
            &p.utc,
        ]
    }

    #[test]
    fn no_field_is_empty_without_an_environment() {
        let p = from_lookup(|_| None, 1_791_619_200, "sha256:x".into());
        assert!(fields(&p).iter().all(|f| !f.is_empty()), "{p:?}");
        assert_eq!(p.utc, "2026-10-10T08:00:00Z");
        assert_eq!(p.git_commit, "unknown");
        assert_eq!(p.cpu, "unknown");
        assert_eq!(p.run_id, "20261010T080000Z-manual-0");
    }

    /// F-BENA-15: a fallback id sorts by its time among the script ids (`manual-<secs>` sorted above them all),
    /// and the pid keeps two runs of one second apart.
    #[test]
    fn the_fallback_run_id_sorts_between_an_older_and_a_newer_script_id() {
        let older = "20261011T083155Z-ip-172-31-38-195";
        let newer = "20261012T000000Z-ip-172-31-38-195";
        let at = |pid| from_lookup_pid(|_| None, 1_791_720_000, pid, "sha256:x".into()).run_id;
        let manual = at(99);
        assert!(
            older < manual.as_str() && manual.as_str() < newer,
            "{manual}"
        );
        assert_ne!(manual, at(100));
        let set = from_lookup_pid(
            |k| (k == "KWPIR_RUN_ID").then(|| "RID".to_string()),
            0,
            1,
            "sha256:x".into(),
        );
        assert_eq!(set.run_id, "RID");
    }

    #[test]
    fn the_environment_wins_and_an_empty_value_counts_as_unset() {
        let get = |k: &str| match k {
            "KWPIR_GIT_COMMIT" => Some("0123456789ab".to_string()),
            "KWPIR_CPU" => Some(String::new()),
            "KWPIR_RUSTC" => Some("rustc 1.85.0".to_string()),
            _ => None,
        };
        let p = from_lookup(get, 0, "sha256:x".into());
        assert_eq!(p.git_commit, "0123456789ab");
        assert_eq!(p.rustc, "rustc 1.85.0");
        assert_eq!(p.cpu, "unknown");
        assert_eq!(p.utc, "1970-01-01T00:00:00Z");
    }
}
