//! StrikeTestLab: a headless, deterministic harness for the Project Strike simulation.
//!
//! Contract: `docs/contracts/striketestlab-skeleton.yaml`. Layer map: `docs/TESTING.md` §2.
//!
//! A run takes a [`scenario::Scenario`] (RON), drives N simulated clients over impaired in-process links
//! ([`impair`], [`net`]) against one simulated server stepping `strike_sim` rules ([`runner`]), and leaves
//! a JSON [`report::RunReport`] behind. Everything a run decides comes from the scenario's seed, so a
//! failure is reproducible by re-running the same file (contract AC-2).
//!
//! What it is not: this crate holds no gameplay rules (those are in `strike-sim`) and no sockets or Bevy
//! (so suites run in seconds). Real transport, replication and desync measurement arrive with the netsim
//! suite, BACKLOG M4-5.
//!
//! ```
//! let scenario = strike_lab::scenario::Scenario::parse(
//!     r#"Scenario(scenario: "demo", seed: 1, clients: 2, duration_s: 1, assert: [NoServerErrors])"#,
//! )
//! .expect("valid scenario");
//! let report = strike_lab::runner::run(&scenario);
//! assert!(report.passed());
//! ```

pub mod impair;
pub mod net;
pub mod report;
pub mod rng;
pub mod runner;
pub mod scenario;
pub mod suite;

/// A clean, empty directory for one test to write into.
///
/// The name carries the test's name, the process id and a counter, so two tests cannot collide and neither
/// can two concurrent test runs — CLAUDE.md has several worktrees building at once, and CI can put matrix
/// jobs on one runner. Creation (not deletion) is what must succeed, so a leftover directory from a crashed
/// run cannot make a test fail.
#[cfg(test)]
pub(crate) fn test_dir(name: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let unique = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("strike-lab-{name}-{}-{unique}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}
