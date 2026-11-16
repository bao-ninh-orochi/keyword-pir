// PORTED-FROM: LanePIR crates/lanepir-bench/src/guard.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: the default memory ceiling is 90 percent of RAM (`docs/bench.md`; LanePIR used 85); `memory_estimate` (the four phases of ibff's analytic model) feeds `preflight_memory` from plan sizes; `lanepir` strings renamed; the default-refusal unit test exists in a debug and a release twin; `assert_single_threaded` re-reads the thread count for a bounded grace period (`settle_thread_count`) before failing, because a joined thread can stay visible in `/proc` briefly after `join` returns.

//! Pre-flight guards: [`crate::guard::refuse_debug_build`], [`crate::guard::assert_single_threaded`],
//! [`crate::guard::preflight_memory`], [`crate::guard::physical_memory`] (`docs/bench.md`, "The measurement
//! contract"). Every check here runs before (or, for
//! [`crate::guard::assert_single_threaded`], immediately before) a timed region starts,
//! and returns [`crate::error::BenchError`] rather than exiting the process itself — the
//! caller (a bench or binary `main`) decides how to report the failure and
//! exits non-zero, so no CSV row is ever written for a run these guards
//! reject.
//!
//! No `unsafe` and no `libc`: every OS-specific check reads a file
//! (`/proc/self/status`, `/proc/meminfo`) or a command's stdout (`sysctl`)
//! as text. Each parser is factored into a small pure function so its
//! logic has a unit test independent of the host OS — a Linux-only parser
//! is still exercised by a synthetic string on the macOS dev machine, and
//! vice versa.

use crate::error::BenchError;

// ---------------------------------------------------------------------
// Debug build
// ---------------------------------------------------------------------

/// Refuse to proceed if this binary was built without `--release`
/// (`cfg!(debug_assertions)`), unless `allow_debug` is set. A debug build's
/// timings are not contract-conforming (`docs/bench.md`, "The measurement
/// contract") —
/// missing inlining and overflow/bounds checks the release profile turns
/// off make every number meaningless for the paper, so the default is to
/// refuse outright rather than merely warn.
///
/// # Errors
///
/// [`BenchError::DebugBuild`] if this is a debug build and `allow_debug` is
/// `false`.
///
/// # Panics
///
/// None.
pub fn refuse_debug_build(allow_debug: bool) -> Result<(), BenchError> {
    if cfg!(debug_assertions) && !allow_debug {
        return Err(BenchError::DebugBuild);
    }
    Ok(())
}

// ---------------------------------------------------------------------
// Single-threadedness
// ---------------------------------------------------------------------

/// The outcome of [`assert_single_threaded`]: whether this platform can
/// verify the process's thread count at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadCheck {
    /// Verified: the process has exactly one thread right now.
    Single,
    /// This platform has no way to check (not Linux); the caller proceeds
    /// on trust, as the paper's own methodology notes
    /// (`docs/bench.md`, "The measurement contract").
    Unchecked,
}

/// Parse a `Threads:` line's value out of `/proc/self/status`-formatted
/// text (`"Threads:\t<n>\n"` among other `Key:\tvalue` lines). Pure, so
/// this is testable on any host regardless of whether `/proc` exists —
/// its only real (non-test) caller is the Linux build of
/// [`assert_single_threaded`], hence the `cfg` below: on another host,
/// nothing outside this module's own tests calls it.
#[cfg(any(target_os = "linux", test))]
fn parse_threads_count(status_text: &str) -> Option<u32> {
    status_text.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        if parts.next()? == "Threads:" {
            parts.next()?.parse::<u32>().ok()
        } else {
            None
        }
    })
}

/// Total time [`assert_single_threaded`] waits for a just-joined thread to
/// disappear from `/proc` before it reports a persistent extra thread.
#[cfg(any(target_os = "linux", test))]
const THREAD_GRACE: std::time::Duration = std::time::Duration::from_millis(250);

/// Re-read a thread count until it is `1` or `grace` has elapsed.
///
/// `read` observes the current count; `sleep` waits the given delay. The
/// delay starts at 1 ms, doubles after each read, and is capped at 32 ms,
/// and the sum of the delays never exceeds `grace`. Returns the last
/// observed count: `1` as soon as it is seen, otherwise the count still
/// observed after the grace period. Pure over its closures, so the decision
/// logic is testable on any host.
///
/// # Errors
///
/// Whatever `read` returns as an error, immediately.
#[cfg(any(target_os = "linux", test))]
fn settle_thread_count(
    mut read: impl FnMut() -> Result<u32, BenchError>,
    mut sleep: impl FnMut(std::time::Duration),
    grace: std::time::Duration,
) -> Result<u32, BenchError> {
    let cap = std::time::Duration::from_millis(32);
    let mut delay = std::time::Duration::from_millis(1);
    let mut waited = std::time::Duration::ZERO;
    loop {
        let count = read()?;
        if count <= 1 || waited >= grace {
            return Ok(count);
        }
        let step = delay.min(grace - waited);
        sleep(step);
        waited += step;
        delay = (delay * 2).min(cap);
    }
}

/// Require exactly one OS thread in this process, read from
/// `/proc/self/status`'s `Threads:` line, right before a timed region
/// starts (`docs/bench.md`, "The measurement contract": a stray parallel path leaking
/// into a timed region). On a non-Linux platform (there is no `/proc`)
/// this cannot be checked and always succeeds as [`ThreadCheck::Unchecked`].
///
/// A thread joined just before this call (the untimed setup runs the
/// parallel twins in `std::thread::scope`) can stay visible in `/proc` for a
/// moment after `join` returns: the kernel wakes the joiner through the
/// `CLONE_CHILD_CLEARTID` futex before the task is fully released. A single
/// read would therefore fail spuriously and abort a multi-hour run, so a
/// count above 1 is re-read with a short, backing-off sleep for a grace
/// period of 250 ms and is an error only if it persists to the end. This
/// runs in the untimed region, so the waiting costs no measured time.
///
/// # Errors
///
/// On Linux: [`BenchError::Io`] if `/proc/self/status` cannot be read;
/// [`BenchError::Invariant`] if it has no `Threads:` line, or if the
/// thread count is still not `1` after the grace period.
///
/// # Panics
///
/// None.
#[cfg(target_os = "linux")]
pub fn assert_single_threaded() -> Result<ThreadCheck, BenchError> {
    let read = || {
        let status = std::fs::read_to_string("/proc/self/status")
            .map_err(|e| BenchError::io("read /proc/self/status", &e))?;
        parse_threads_count(&status).ok_or_else(|| BenchError::Invariant {
            what: "assert_single_threaded: no Threads: line in /proc/self/status".to_string(),
        })
    };
    let threads = settle_thread_count(read, std::thread::sleep, THREAD_GRACE)?;
    if threads != 1 {
        return Err(BenchError::Invariant {
            what: format!(
                "assert_single_threaded: expected 1 thread in the timed region, found {threads} \
                 (persisted for the {} ms grace period)",
                THREAD_GRACE.as_millis()
            ),
        });
    }
    Ok(ThreadCheck::Single)
}

/// See the Linux version's docs. Not Linux: there is no `/proc`, so this
/// always returns [`ThreadCheck::Unchecked`] without error.
///
/// # Errors
///
/// None on this platform.
///
/// # Panics
///
/// None.
#[cfg(not(target_os = "linux"))]
pub fn assert_single_threaded() -> Result<ThreadCheck, BenchError> {
    Ok(ThreadCheck::Unchecked)
}

// ---------------------------------------------------------------------
// CPU time against wall time: threads spawned inside a timed region
// ---------------------------------------------------------------------

/// Linux `USER_HZ`: the unit of `utime` and `stime` in `/proc/self/stat`. It is 100 on every mainstream
/// architecture (the kernel ABI value, independent of `CONFIG_HZ`), and reading it otherwise needs `sysconf`
/// (libc, which this crate does not use).
#[cfg(target_os = "linux")]
const CLOCK_TICKS_PER_SEC: f64 = 100.0;

/// A single-threaded region uses at most its wall time in CPU time. The total CPU time of a region may exceed
/// its wall time by this factor ...
pub const CPU_WALL_SLACK: f64 = 1.05;
/// ... plus this many seconds (the `/proc` tick is 10 ms, and the reads sit just outside the timed region).
pub const CPU_WALL_ABS_SECS: f64 = 0.1;

/// `utime + stime` of the process in clock ticks, from `/proc/self/stat`-formatted text. The command name
/// (field 2) may hold spaces and parentheses, so the fields are counted after the last `)`: `state` is field
/// 3, `utime` field 14 and `stime` field 15. Pure, so it is tested on any host.
#[cfg(any(target_os = "linux", test))]
fn parse_cpu_ticks(stat: &str) -> Option<u64> {
    let rest = &stat[stat.rfind(')')? + 1..];
    let mut f = rest.split_whitespace();
    let utime: u64 = f.nth(11)?.parse().ok()?;
    let stime: u64 = f.next()?.parse().ok()?;
    Some(utime.saturating_add(stime))
}

/// CPU seconds (user plus system, every thread, threads that have exited included) this process has used so
/// far, or `None` where it cannot be read (not Linux, or `/proc` unreadable).
#[must_use]
pub fn process_cpu_secs() -> Option<f64> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/self/stat").ok()?;
        // ticks are far below 2^53
        #[allow(clippy::cast_precision_loss)]
        parse_cpu_ticks(&text).map(|t| t as f64 / CLOCK_TICKS_PER_SEC)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// True if `cpu_secs` of CPU time over `wall_secs` of wall time cannot come from one thread: the work of
/// another thread, spawned and joined inside the region, which the snapshot of [`assert_single_threaded`]
/// before the region cannot see (F-BENA-12).
#[must_use]
pub fn cpu_exceeds_wall(cpu_secs: f64, wall_secs: f64) -> bool {
    cpu_secs > wall_secs * CPU_WALL_SLACK + CPU_WALL_ABS_SECS
}

/// Accumulates the CPU time and the wall time of timed regions. [`CpuWatch::before`] and [`CpuWatch::after`]
/// are called outside the region (before its timer starts and after it stops), so nothing is added to the timed
/// code. Disabled, or where the CPU time cannot be read, it records nothing and never reports a violation.
#[derive(Debug, Default)]
pub struct CpuWatch {
    enabled: bool,
    cpu: f64,
    wall: f64,
    regions: u32,
}

impl CpuWatch {
    /// A watch that reads the CPU time when `enabled`.
    #[must_use]
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            ..Self::default()
        }
    }

    /// The CPU time before a region, to pass to [`after`](Self::after).
    #[must_use]
    pub fn before(&self) -> Option<f64> {
        if self.enabled {
            process_cpu_secs()
        } else {
            None
        }
    }

    /// Record a region of `wall` that started when [`before`](Self::before) returned `start`.
    pub fn after(&mut self, start: Option<f64>, wall: std::time::Duration) {
        if let (Some(c0), Some(c1)) = (start, self.before()) {
            self.cpu += c1 - c0;
            self.wall += wall.as_secs_f64();
            self.regions += 1;
        }
    }

    /// True if the regions recorded used more CPU time than one thread can (see [`cpu_exceeds_wall`]).
    #[must_use]
    pub fn violated(&self) -> bool {
        self.regions > 0 && cpu_exceeds_wall(self.cpu, self.wall)
    }

    /// `(cpu_secs, wall_secs)` recorded, for messages.
    #[must_use]
    pub fn totals(&self) -> (f64, f64) {
        (self.cpu, self.wall)
    }

    /// What the watch found, for the run record: [`ThreadVerdict::Violated`], [`ThreadVerdict::Single`] (the CPU
    /// time of at least one region was compared and fits one thread) or [`ThreadVerdict::Unchecked`] (the watch
    /// was off, or the CPU time cannot be read here, so nothing was compared).
    #[must_use]
    pub fn verdict(&self) -> ThreadVerdict {
        if self.violated() {
            ThreadVerdict::Violated
        } else if self.regions > 0 {
            ThreadVerdict::Single
        } else {
            ThreadVerdict::Unchecked
        }
    }
}

/// The verdict of a [`CpuWatch`], recorded in `run.json` as `threads_check` so that a row measured where nothing
/// could be checked says so (F-BENA-12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadVerdict {
    /// The CPU time of the timed regions fits one thread.
    Single,
    /// The timed regions used more CPU time than one thread can.
    Violated,
    /// Nothing was compared (the watch was off, or not Linux).
    Unchecked,
}

impl ThreadVerdict {
    /// `single`, `violated` or `unchecked`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Violated => "violated",
            Self::Unchecked => "unchecked",
        }
    }
}

/// The CPU affinity and the frequency governor of the machine at the start of a run, for the run record
/// (F-BENA-12). Linux only; `unknown` where they cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineState {
    /// `Cpus_allowed_list` of `/proc/self/status` (`0-7`).
    pub cpu_affinity: String,
    /// The distinct `scaling_governor` values of the cpus, joined by `+` (`performance`).
    pub governor: String,
}

impl MachineState {
    /// Read it now.
    #[must_use]
    pub fn read() -> Self {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let mut governors: Vec<String> = Vec::new();
        if let Ok(dir) = std::fs::read_dir("/sys/devices/system/cpu") {
            for e in dir.filter_map(Result::ok) {
                if let Ok(g) = std::fs::read_to_string(e.path().join("cpufreq/scaling_governor")) {
                    governors.push(g);
                }
            }
        }
        Self::from_texts(&status, &governors)
    }

    /// From the text of `/proc/self/status` and the governor files. Pure, so it is tested on any host.
    #[must_use]
    pub fn from_texts(status: &str, governors: &[String]) -> Self {
        let cpu_affinity = status
            .lines()
            .find_map(|l| l.strip_prefix("Cpus_allowed_list:"))
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "unknown".to_string());
        let mut distinct: Vec<&str> = governors.iter().map(|g| g.trim()).collect();
        distinct.retain(|g| !g.is_empty());
        distinct.sort_unstable();
        distinct.dedup();
        let governor = if distinct.is_empty() {
            "unknown".to_string()
        } else {
            distinct.join("+")
        };
        Self {
            cpu_affinity,
            governor,
        }
    }
}

// ---------------------------------------------------------------------
// Physical memory and the pre-flight estimate
// ---------------------------------------------------------------------

/// Bytes in one GiB (2^30). A soft memory ceiling is this crate's own
/// operational safety margin, not a paper-printed size, so
/// [`preflight_memory`] and [`physical_memory`] use binary units
/// throughout — matching `Common::max_mem_gb`'s own doc comment
/// (`cli.rs`: "in GiB"), despite its `_gb`-suffixed name. This is distinct
/// from `fmt.rs`'s decimal-SI kB/MB, which format sizes the paper prints.
const GIB: f64 = 1_073_741_824.0;

/// The default memory ceiling as a fraction of physical RAM (`docs/bench.md`: 28 GB on the 31 GiB bench machine).
pub const DEFAULT_MEM_FRACTION: f64 = 0.90;

/// Parse `/proc/meminfo`'s `MemTotal:` line, in KiB — despite the file's
/// own `kB` label, Linux has reported this field in units of 1024 bytes
/// since the field existed. Pure, so this is testable on any host — its
/// only real (non-test) caller is the Linux build of [`physical_memory`],
/// hence the `cfg` below (see [`parse_threads_count`]'s matching note).
#[cfg(any(target_os = "linux", test))]
fn parse_meminfo_total_kib(text: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        if parts.next()? == "MemTotal:" {
            parts.next()?.parse::<u64>().ok()
        } else {
            None
        }
    })
}

/// Parse `sysctl -n hw.memsize`'s stdout: a bare byte count, possibly with
/// trailing whitespace. Pure, so this is testable on any host — its only
/// real (non-test) caller is the macOS build of [`physical_memory`], hence
/// the `cfg` below (see [`parse_threads_count`]'s matching note).
#[cfg(any(target_os = "macos", test))]
fn parse_sysctl_memsize(stdout: &str) -> Option<u64> {
    stdout.trim().parse::<u64>().ok()
}

/// Physical RAM, in bytes: `/proc/meminfo`'s `MemTotal:` (Linux) or
/// `sysctl -n hw.memsize` (macOS).
///
/// # Errors
///
/// [`BenchError::Io`] if the source cannot be read/run;
/// [`BenchError::Invariant`] if its output cannot be parsed, or (on
/// neither Linux nor macOS) unconditionally, since no other source is
/// implemented.
///
/// # Panics
///
/// None.
#[cfg(target_os = "linux")]
pub fn physical_memory() -> Result<u64, BenchError> {
    let text = std::fs::read_to_string("/proc/meminfo")
        .map_err(|e| BenchError::io("read /proc/meminfo", &e))?;
    let kib = parse_meminfo_total_kib(&text).ok_or_else(|| BenchError::Invariant {
        what: "physical_memory: no MemTotal: line in /proc/meminfo".to_string(),
    })?;
    Ok(kib * 1024)
}

/// See the Linux version's docs.
///
/// # Errors
///
/// [`BenchError::Io`] if `sysctl` cannot be run; [`BenchError::Invariant`]
/// if it exits non-zero or its stdout cannot be parsed.
///
/// # Panics
///
/// None.
#[cfg(target_os = "macos")]
pub fn physical_memory() -> Result<u64, BenchError> {
    let output = std::process::Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .map_err(|e| BenchError::io("run sysctl -n hw.memsize", &e))?;
    if !output.status.success() {
        return Err(BenchError::Invariant {
            what: format!(
                "physical_memory: sysctl -n hw.memsize exited with {}",
                output.status
            ),
        });
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_sysctl_memsize(&stdout).ok_or_else(|| BenchError::Invariant {
        what: format!("physical_memory: could not parse sysctl output {stdout:?}"),
    })
}

/// See the Linux version's docs. Neither Linux nor macOS: no source is
/// implemented.
///
/// # Errors
///
/// Always [`BenchError::Invariant`].
///
/// # Panics
///
/// None.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn physical_memory() -> Result<u64, BenchError> {
    Err(BenchError::Invariant {
        what: "physical_memory: unsupported OS (only linux and macos are implemented)".to_string(),
    })
}

/// The default `--max-mem-gb` ceiling when the flag is not given: 0.90 ×
/// [`physical_memory`], in GiB ([`DEFAULT_MEM_FRACTION`]).
///
/// # Errors
///
/// Propagates [`physical_memory`]'s errors.
///
/// # Panics
///
/// None.
pub fn default_max_mem_gb() -> Result<f64, BenchError> {
    Ok(physical_memory()? as f64 / GIB * DEFAULT_MEM_FRACTION)
}

/// Refuse an allocation-heavy run whose estimated peak live memory exceeds
/// `max_mem_gb` GiB (module docs on the unit).
///
/// # Errors
///
/// [`BenchError::MemoryPreflight`] if `estimate_bytes` exceeds the limit.
///
/// # Panics
///
/// None.
pub fn preflight_memory(estimate_bytes: u64, max_mem_gb: f64) -> Result<(), BenchError> {
    let limit_bytes = max_mem_gb * GIB;
    if (estimate_bytes as f64) > limit_bytes {
        return Err(BenchError::MemoryPreflight {
            estimate_gb: estimate_bytes as f64 / GIB,
            limit_gb: max_mem_gb,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // -- CPU time against wall time --

    #[test]
    fn utime_and_stime_are_read_after_the_command_name() {
        // field 2 holds spaces and a parenthesis; utime = 250, stime = 70 (fields 14 and 15)
        let stat = "1234 (cargo (bench) x) R 1 1234 1234 0 -1 4194304 100 0 0 0 250 70 0 0 20 0 1 0 5 1000 100 18446744073709551615";
        assert_eq!(parse_cpu_ticks(stat), Some(320));
        assert_eq!(parse_cpu_ticks("1 (x) S 1"), None);
        assert_eq!(parse_cpu_ticks("garbage"), None);
    }

    #[test]
    fn a_region_that_used_more_cpu_than_wall_time_is_flagged() {
        assert!(!cpu_exceeds_wall(8.0, 8.0), "one busy thread: cpu = wall");
        assert!(!cpu_exceeds_wall(8.3, 8.0), "tick noise and a few percent");
        assert!(cpu_exceeds_wall(16.0, 8.0), "two busy threads");
        assert!(
            cpu_exceeds_wall(0.5, 0.2),
            "short regions: only the absolute slack"
        );
        assert!(!cpu_exceeds_wall(0.2, 0.2));
        let mut w = CpuWatch::new(false);
        w.after(Some(0.0), std::time::Duration::from_secs(1));
        assert!(!w.violated(), "a disabled watch records nothing");
    }

    /// A body that spawns a scoped thread doing work is rejected (Linux, where the CPU time is readable).
    #[cfg(target_os = "linux")]
    #[test]
    fn a_scoped_thread_inside_the_region_is_detected() {
        fn burn(ms: u64) {
            let t = std::time::Instant::now();
            let mut x = 1u64;
            while t.elapsed() < std::time::Duration::from_millis(ms) {
                x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
            }
        }
        if std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get) < 2 {
            return; // one core: threads cannot use more CPU time than wall time
        }
        let mut w = CpuWatch::new(true);
        let c0 = w.before();
        let t0 = std::time::Instant::now();
        std::thread::scope(|s| {
            for _ in 0..3 {
                s.spawn(|| burn(400));
            }
            burn(400);
        });
        w.after(c0, t0.elapsed());
        assert!(w.violated(), "{:?}", w.totals());
    }

    // -- settle_thread_count --

    fn run_settle(counts: &[u32]) -> (Result<u32, BenchError>, usize, std::time::Duration) {
        let mut i = 0;
        let mut reads = 0;
        let mut slept = std::time::Duration::ZERO;
        let r = settle_thread_count(
            || {
                reads += 1;
                let c = counts[i.min(counts.len() - 1)];
                i += 1;
                Ok(c)
            },
            |d| slept += d,
            THREAD_GRACE,
        );
        (r, reads, slept)
    }

    #[test]
    fn a_watch_says_what_it_compared() {
        let mut off = CpuWatch::new(false);
        off.after(Some(0.0), std::time::Duration::from_secs(1));
        assert_eq!(off.verdict(), ThreadVerdict::Unchecked);
        let mut on = CpuWatch::new(true);
        assert_eq!(on.verdict(), ThreadVerdict::Unchecked, "no region yet");
        on.after(Some(0.0), std::time::Duration::from_secs(1));
        // `after` reads the live CPU time, which is `None` off Linux: the verdict then stays `unchecked`.
        if process_cpu_secs().is_some() {
            assert_ne!(on.verdict(), ThreadVerdict::Unchecked);
        } else {
            assert_eq!(on.verdict(), ThreadVerdict::Unchecked);
        }
        on.regions = 1;
        on.cpu = 4.0;
        on.wall = 1.0;
        assert_eq!(on.verdict(), ThreadVerdict::Violated);
        on.cpu = 1.0;
        assert_eq!(on.verdict(), ThreadVerdict::Single);
        assert_eq!(ThreadVerdict::Violated.as_str(), "violated");
    }

    #[test]
    fn affinity_and_governor_are_read_from_their_texts() {
        let st = "Name:\tbench\nCpus_allowed:\tff\nCpus_allowed_list:\t0-7\n";
        let gov = [
            "performance\n".to_string(),
            "performance\n".into(),
            "powersave\n".into(),
        ];
        let m = MachineState::from_texts(st, &gov);
        assert_eq!(m.cpu_affinity, "0-7");
        assert_eq!(m.governor, "performance+powersave");
        let none = MachineState::from_texts("", &[]);
        assert_eq!(
            (none.cpu_affinity.as_str(), none.governor.as_str()),
            ("unknown", "unknown")
        );
    }

    #[test]
    fn settle_one_passes_immediately() {
        let (r, reads, slept) = run_settle(&[1]);
        assert_eq!(r, Ok(1));
        assert_eq!(reads, 1);
        assert_eq!(slept, std::time::Duration::ZERO);
    }

    #[test]
    fn settle_drop_within_grace_passes() {
        let (r, reads, slept) = run_settle(&[2, 2, 2, 1]);
        assert_eq!(r, Ok(1));
        assert_eq!(reads, 4);
        assert!(slept <= THREAD_GRACE);
    }

    #[test]
    fn settle_persistent_two_fails_after_grace() {
        let (r, reads, slept) = run_settle(&[2]);
        assert_eq!(r, Ok(2));
        assert!(reads > 2);
        assert_eq!(slept, THREAD_GRACE);
    }

    #[test]
    fn settle_read_error_propagates_immediately() {
        let mut reads = 0;
        let r = settle_thread_count(
            || {
                reads += 1;
                Err(BenchError::Invariant {
                    what: "x".to_string(),
                })
            },
            |_| {},
            THREAD_GRACE,
        );
        assert!(r.is_err());
        assert_eq!(reads, 1);
    }

    // -- refuse_debug_build --
    //
    // `cargo test` uses the test profile (debug assertions on) but `cargo test --release` does not, so
    // the default-refusal assertion depends on the profile and has one twin per profile.

    #[cfg(debug_assertions)]
    #[test]
    fn refuse_debug_build_refuses_by_default_under_cargo_test() {
        assert_eq!(refuse_debug_build(false), Err(BenchError::DebugBuild));
    }

    #[cfg(not(debug_assertions))]
    #[test]
    fn refuse_debug_build_accepts_a_release_build() {
        assert_eq!(refuse_debug_build(false), Ok(()));
    }

    #[test]
    fn refuse_debug_build_allows_override() {
        assert_eq!(refuse_debug_build(true), Ok(()));
    }

    // -- parse_threads_count --

    #[test]
    fn parse_threads_count_reads_a_realistic_proc_status_excerpt() {
        let text = "Name:\tcargo\nState:\tR (running)\nThreads:\t4\nSigQ:\t0/123\n";
        assert_eq!(parse_threads_count(text), Some(4));
    }

    #[test]
    fn parse_threads_count_reads_exactly_one() {
        let text = "Name:\tanswer\nThreads:\t1\n";
        assert_eq!(parse_threads_count(text), Some(1));
    }

    #[test]
    fn parse_threads_count_missing_line_is_none() {
        let text = "Name:\tcargo\nState:\tR (running)\n";
        assert_eq!(parse_threads_count(text), None);
    }

    #[test]
    fn parse_threads_count_malformed_value_is_none() {
        let text = "Threads:\tmany\n";
        assert_eq!(parse_threads_count(text), None);
    }

    #[test]
    fn parse_threads_count_empty_text_is_none() {
        assert_eq!(parse_threads_count(""), None);
    }

    // -- assert_single_threaded --

    #[test]
    fn assert_single_threaded_does_not_panic() {
        // Cannot assert a specific outcome: a real cargo-test process
        // typically has more than one OS thread, so on Linux this may
        // legitimately return an Invariant error rather than Ok. Only the
        // "does not panic, produces a well-formed Result" property holds
        // everywhere.
        let _ = assert_single_threaded();
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn non_linux_assert_single_threaded_is_always_unchecked() {
        assert_eq!(assert_single_threaded(), Ok(ThreadCheck::Unchecked));
    }

    // -- parse_meminfo_total_kib --

    #[test]
    fn parse_meminfo_total_kib_reads_a_realistic_excerpt() {
        let text = "MemTotal:       16384000 kB\nMemFree:         2048000 kB\n";
        assert_eq!(parse_meminfo_total_kib(text), Some(16_384_000));
    }

    #[test]
    fn parse_meminfo_total_kib_missing_line_is_none() {
        assert_eq!(parse_meminfo_total_kib("MemFree: 2048000 kB\n"), None);
    }

    // -- parse_sysctl_memsize --

    #[test]
    fn parse_sysctl_memsize_reads_a_bare_byte_count_with_trailing_newline() {
        assert_eq!(parse_sysctl_memsize("17179869184\n"), Some(17_179_869_184));
    }

    #[test]
    fn parse_sysctl_memsize_rejects_garbage() {
        assert_eq!(parse_sysctl_memsize("not a number\n"), None);
        assert_eq!(parse_sysctl_memsize(""), None);
    }

    // -- physical_memory / default_max_mem_gb --
    //
    // Both CI (ubuntu-latest) and the dev machine (macOS) are supported
    // platforms, so these run for real rather than being skipped.

    #[test]
    fn physical_memory_is_a_plausible_byte_count() {
        let bytes = physical_memory().expect("physical_memory should succeed on linux/macos");
        // Sanity range: at least 1 GiB, at most 16 TiB. Any real CI
        // runner or dev machine falls comfortably inside this.
        assert!(bytes > 1 << 30, "implausibly small: {bytes} bytes");
        assert!(bytes < (1u64 << 44), "implausibly large: {bytes} bytes");
    }

    #[test]
    fn default_max_mem_gb_is_90_percent_of_physical_memory() {
        let physical_gb = physical_memory().unwrap() as f64 / GIB;
        let default = default_max_mem_gb().unwrap();
        assert!((default - physical_gb * 0.90).abs() < 1e-6);
    }

    // -- preflight_memory --

    #[test]
    fn preflight_memory_allows_an_estimate_under_the_limit() {
        let one_gib = 1u64 << 30;
        assert_eq!(preflight_memory(one_gib, 2.0), Ok(()));
    }

    #[test]
    fn preflight_memory_allows_an_estimate_exactly_at_the_limit() {
        let two_gib = 2u64 << 30;
        assert_eq!(preflight_memory(two_gib, 2.0), Ok(()));
    }

    #[test]
    fn preflight_memory_refuses_an_estimate_over_the_limit() {
        let three_gib = 3u64 << 30;
        let err = preflight_memory(three_gib, 2.0).unwrap_err();
        match err {
            BenchError::MemoryPreflight {
                estimate_gb,
                limit_gb,
            } => {
                assert!((estimate_gb - 3.0).abs() < 1e-9);
                assert!((limit_gb - 2.0).abs() < 1e-9);
            }
            other => panic!("expected MemoryPreflight, got {other:?}"),
        }
    }
}
