//! Running a directory of scenarios as one suite (contract AC-6).
//!
//! A suite is a directory under `crates/strike-lab/scenarios/`; every `*.ron` file in it is one run,
//! executed in file-name order. Each run writes its own report. The suite passes only if every scenario
//! ran and every assertion passed — a scenario that cannot even be parsed is a failed scenario, not a
//! skipped one, and the remaining files still run so one typo does not hide the rest.
//!
//! Gates call suites by name (`G3.bot-scenarios`, `G3.netsim` in `quality/gates.yaml`), which is why an
//! unknown or empty suite is an error and never an empty success.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::runner;
use crate::scenario::Scenario;

/// Where the bundled scenarios live, independent of the current directory.
pub fn scenario_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("scenarios")
}

/// Where reports go by default (git-ignored; CI uploads them as artifacts).
pub const DEFAULT_REPORT_ROOT: &str = "reports/striketestlab";

/// Default report root as a path, for the binary and for gates.
pub fn default_report_root() -> PathBuf {
    PathBuf::from(DEFAULT_REPORT_ROOT)
}

/// Why a suite could not run at all. A suite that cannot run is never a pass.
#[derive(Debug)]
pub enum SuiteError {
    /// No such suite directory. Lists what there is, so a typo in a gate is obvious.
    UnknownSuite {
        suite: String,
        available: Vec<String>,
    },
    /// The suite directory holds no `*.ron` scenario.
    Empty(String),
    /// Listing the suites, reading a scenario or writing a report failed. Fails closed (AGENTS.md §10).
    Io(io::Error),
}

impl fmt::Display for SuiteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSuite { suite, available } => write!(
                f,
                "unknown suite '{suite}'; available: {}",
                available.join(", ")
            ),
            Self::Empty(suite) => write!(f, "suite '{suite}' has no *.ron scenario"),
            Self::Io(err) => write!(f, "io: {err}"),
        }
    }
}

impl std::error::Error for SuiteError {}

impl From<io::Error> for SuiteError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

/// One scenario's result inside a suite.
#[derive(Debug, Clone, PartialEq)]
pub struct ScenarioOutcome {
    pub file: String,
    pub passed: bool,
    /// Assertions that failed, for a scenario that ran.
    pub failures: Vec<&'static str>,
    /// Why the scenario could not run (rejected file), if that is what happened.
    pub error: Option<String>,
    /// Where the report was written; `None` for a scenario that never ran.
    pub report_path: Option<PathBuf>,
}

impl fmt::Display for ScenarioOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let verdict = if self.passed { "PASS" } else { "FAIL" };
        write!(f, "  {verdict} {}", self.file)?;
        if let Some(error) = &self.error {
            return write!(f, " — rejected: {error}");
        }
        if !self.failures.is_empty() {
            write!(f, " — failed: {}", self.failures.join(", "))?;
        }
        match &self.report_path {
            Some(path) => write!(f, " ({})", path.display()),
            None => Ok(()),
        }
    }
}

/// A finished suite.
#[derive(Debug, Clone, PartialEq)]
pub struct SuiteOutcome {
    pub suite: String,
    pub scenarios: Vec<ScenarioOutcome>,
    pub passed: bool,
}

/// Suite names available under `root`, sorted. An unreadable root is an error, not an empty list.
pub fn available(root: &Path) -> io::Result<Vec<String>> {
    let mut names: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        if entry.path().is_dir() {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    Ok(names)
}

/// Runs every scenario of `suite` under `root`, writing reports under `out`.
pub fn run_suite(root: &Path, suite: &str, out: &Path) -> Result<SuiteOutcome, SuiteError> {
    let dir = root.join(suite);
    if !dir.is_dir() {
        return Err(SuiteError::UnknownSuite {
            suite: suite.to_string(),
            available: available(root)?,
        });
    }
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "ron") {
            files.push(path);
        }
    }
    files.sort();
    if files.is_empty() {
        return Err(SuiteError::Empty(suite.to_string()));
    }

    let mut scenarios = Vec::with_capacity(files.len());
    for path in files {
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = std::fs::read_to_string(&path)?;
        match Scenario::parse(&text) {
            Err(error) => scenarios.push(ScenarioOutcome {
                file,
                passed: false,
                failures: Vec::new(),
                error: Some(error.to_string()),
                report_path: None,
            }),
            Ok(scenario) => {
                let report = runner::run(&scenario);
                let report_path = report.write_to(out)?;
                scenarios.push(ScenarioOutcome {
                    file,
                    passed: report.passed(),
                    failures: report.failures(),
                    error: None,
                    report_path: Some(report_path),
                });
            }
        }
    }
    let passed = scenarios.iter().all(|s| s.passed);
    Ok(SuiteOutcome {
        suite: suite.to_string(),
        scenarios,
        passed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, text: &str) {
        std::fs::create_dir_all(dir).expect("suite dir");
        std::fs::write(dir.join(name), text).expect("scenario file");
    }

    // AC-6: the scenarios shipped with the crate must pass, or the suite is not a usable baseline.
    #[test]
    fn bundled_smoke_suite_passes() {
        let out = crate::test_dir("suite-smoke");
        let outcome = run_suite(&scenario_root(), "smoke", &out).expect("smoke suite runs");
        assert!(outcome.passed, "{:?}", outcome.scenarios);
        assert_eq!(outcome.scenarios.len(), 2, "{:?}", outcome.scenarios);
        for scenario in &outcome.scenarios {
            assert!(scenario.failures.is_empty() && scenario.error.is_none());
            assert!(
                scenario.report_path.as_ref().is_some_and(|p| p.is_file()),
                "{scenario:?}"
            );
        }
        // File-name order, so a suite's output is stable.
        let files: Vec<&str> = outcome.scenarios.iter().map(|s| s.file.as_str()).collect();
        assert_eq!(files, vec!["lossy-4p.ron", "movement-8p.ron"]);
        assert!(
            available(&scenario_root())
                .expect("list suites")
                .contains(&"smoke".to_string())
        );
    }

    // AC-6: fail closed on anything that would otherwise look like an empty success.
    #[test]
    fn unknown_empty_and_unreadable_suites_are_errors() {
        let root = crate::test_dir("suite-unknown");
        std::fs::create_dir_all(root.join("empty")).expect("empty suite");
        let err = run_suite(&root, "nope", &root.join("out")).expect_err("unknown");
        match &err {
            SuiteError::UnknownSuite { suite, available } => {
                assert_eq!(suite, "nope");
                assert_eq!(available, &vec!["empty".to_string()]);
            }
            other => panic!("{other:?}"),
        }
        assert!(err_text(run_suite(&root, "empty", &root.join("out"))).contains("no *.ron"));
        // A root that cannot be listed is an IO error, not "no suites available".
        let missing = root.join("does-not-exist");
        assert!(available(&missing).is_err());
        assert!(matches!(
            run_suite(&missing, "smoke", &root.join("out")),
            Err(SuiteError::Io(_))
        ));
    }

    // AC-6: a scenario that fails its assertions and one that cannot be parsed both fail the suite, and
    // neither stops the other scenarios from running.
    #[test]
    fn failing_and_malformed_scenarios_fail_the_suite() {
        let root = crate::test_dir("suite-failing");
        let out = root.join("out");
        let suite = root.join("mixed");
        write(
            &suite,
            "a-impossible.ron",
            r#"Scenario(scenario: "impossible", seed: 1, clients: 1, duration_s: 1,
                 assert: [MaxTickWorkBelow(1)])"#,
        );
        write(&suite, "b-broken.ron", "clients: 1");
        write(
            &suite,
            "c-fine.ron",
            r#"Scenario(scenario: "fine", seed: 1, clients: 1, duration_s: 1,
                 assert: [NoServerErrors])"#,
        );
        let outcome = run_suite(&root, "mixed", &out).expect("runs");
        assert!(!outcome.passed);
        assert_eq!(outcome.scenarios.len(), 3);
        assert_eq!(outcome.scenarios[0].failures, vec!["max_tick_work_below"]);
        assert!(
            outcome.scenarios[0]
                .report_path
                .as_ref()
                .is_some_and(|p| p.is_file()),
            "a failing scenario still writes its report"
        );
        let broken = &outcome.scenarios[1];
        assert!(!broken.passed && broken.report_path.is_none());
        assert!(
            broken
                .error
                .as_ref()
                .is_some_and(|e| e.contains("not a valid scenario")),
            "{broken:?}"
        );
        assert!(
            outcome.scenarios[2].passed,
            "a broken file must not stop later scenarios"
        );
        assert!(outcome.scenarios[1].to_string().contains("rejected"));
    }

    fn err_text(result: Result<SuiteOutcome, SuiteError>) -> String {
        match result {
            Ok(outcome) => panic!("expected an error, got {outcome:?}"),
            Err(err) => err.to_string(),
        }
    }
}
