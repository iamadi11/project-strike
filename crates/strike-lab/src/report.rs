//! The JSON a run leaves behind (contract AC-5).
//!
//! One file per run: `<out>/<scenario>-seed<seed>/report.json`. The path and the content depend only on
//! the scenario and its seed — no timestamps, no host names, no map iteration order — so two runs of the
//! same scenario produce byte-identical reports and a diff between two reports shows a real change (AC-2).
//!
//! Field order is the declaration order of these structs; serde_json keeps it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::impair::LinkStats;
use crate::scenario::{Assertion, SCHEMA_VERSION, Scenario};

/// Verdict of a run: `pass` only if every assertion passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Pass,
    Fail,
}

/// What the simulated server did. `work_*` counts units of simulated work per tick — packets handled,
/// players stepped, snapshots sent — never host milliseconds: the lab runs faster than real time and must
/// not pretend to measure frame cost. Host timings come from G4.headless-bench (BACKLOG M2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct ServerStats {
    pub ticks: u64,
    pub intents_applied: u64,
    /// Intents dropped because one as new or newer had already been applied (reordered or duplicated).
    pub intents_stale: u64,
    /// Intents refused outright because the client's own tick was not one the server could accept
    /// (in the future, or older than the accept window) — hostile or broken clients.
    pub intents_rejected: u64,
    /// Packets that arrived after the last tick (still in flight when the run ended).
    pub packets_late: u64,
    pub claims_rejected: u64,
    /// Client-claimed state the server applied. Any value but 0 is a broken authority rule.
    pub claims_applied: u64,
    pub snapshots_sent: u64,
    /// Internal inconsistencies found while stepping (e.g. a non-finite player state).
    pub errors: u64,
    pub work_total: u64,
    pub work_mean: f64,
    pub work_p50: u64,
    pub work_p95: u64,
    pub work_max: u64,
}

impl ServerStats {
    /// Fills the `work_*` fields from the per-tick work of the run (nearest-rank percentiles).
    pub fn with_work(mut self, work: &[u64]) -> Self {
        self.work_total = work.iter().sum();
        self.work_mean = if work.is_empty() {
            0.0
        } else {
            self.work_total as f64 / work.len() as f64
        };
        let mut sorted = work.to_vec();
        sorted.sort_unstable();
        self.work_p50 = percentile(&sorted, 50);
        self.work_p95 = percentile(&sorted, 95);
        self.work_max = sorted.last().copied().unwrap_or(0);
        self
    }
}

/// Nearest-rank percentile of a sorted slice; 0 for an empty one.
fn percentile(sorted: &[u64], pct: u64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = (pct * sorted.len() as u64).div_ceil(100).max(1) as usize;
    sorted[rank - 1]
}

/// One direction of one client's link.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct LinkReport {
    pub client: u8,
    /// `"up"` (client to server) or `"down"` (server to client).
    pub direction: &'static str,
    pub delivered_pct: f64,
    pub mean_delay_ms: f64,
    pub stats: LinkStats,
}

impl LinkReport {
    pub fn new(client: u8, direction: &'static str, stats: LinkStats) -> Self {
        Self {
            client,
            direction,
            delivered_pct: stats.delivered_pct(),
            mean_delay_ms: stats.mean_delay_ms(),
            stats,
        }
    }
}

/// What happened to one simulated player, as the server saw it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PlayerReport {
    pub id: u32,
    pub spawn: [f32; 3],
    pub final_position: [f32; 3],
    pub distance_from_spawn_m: f32,
    pub intents_applied: u64,
    /// Snapshots this client received, so downlink impairment has a visible consequence.
    pub snapshots_received: u64,
    /// Tick of the newest snapshot the client received, or `null` if the downlink delivered nothing.
    pub last_snapshot_tick: Option<u64>,
}

/// One assertion of the scenario, checked.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AssertionResult {
    pub name: &'static str,
    pub assertion: Assertion,
    pub passed: bool,
    /// The measured value the verdict rests on, in words.
    pub detail: String,
}

/// Everything a run publishes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunReport {
    pub schema_version: u32,
    pub scenario: Scenario,
    pub server: ServerStats,
    pub players: Vec<PlayerReport>,
    pub links: Vec<LinkReport>,
    pub assertions: Vec<AssertionResult>,
    pub verdict: Verdict,
}

impl RunReport {
    /// Checks the scenario's assertions against the measurements and settles the verdict.
    pub fn new(
        scenario: Scenario,
        server: ServerStats,
        players: Vec<PlayerReport>,
        links: Vec<LinkReport>,
    ) -> Self {
        let mut report = Self {
            schema_version: SCHEMA_VERSION,
            scenario,
            server,
            players,
            links,
            assertions: Vec::new(),
            verdict: Verdict::Pass,
        };
        let assertions: Vec<Assertion> = report.scenario.assert.clone();
        report.assertions = assertions.iter().map(|a| report.check(a)).collect();
        report.verdict = if report.assertions.iter().all(|a| a.passed) {
            Verdict::Pass
        } else {
            Verdict::Fail
        };
        report
    }

    fn check(&self, assertion: &Assertion) -> AssertionResult {
        let (passed, detail) = match *assertion {
            Assertion::NoServerErrors => (
                self.server.errors == 0,
                format!("{} server errors", self.server.errors),
            ),
            Assertion::NoClaimedStateApplied => (
                self.server.claims_applied == 0,
                format!(
                    "{} claims rejected, {} applied",
                    self.server.claims_rejected, self.server.claims_applied
                ),
            ),
            Assertion::DeliveredPctAtLeast(required) => {
                let worst = self
                    .links
                    .iter()
                    .min_by(|a, b| a.delivered_pct.total_cmp(&b.delivered_pct));
                match worst {
                    Some(link) => (
                        link.delivered_pct >= f64::from(required),
                        format!(
                            "worst link {}/{} delivered {:.2}%, required >= {required}%",
                            link.client, link.direction, link.delivered_pct
                        ),
                    ),
                    None => (false, "no links".to_string()),
                }
            }
            Assertion::LossPctWithin(target, tolerance) => {
                let worst = self
                    .links
                    .iter()
                    .map(|l| (l, (l.stats.loss_pct() - f64::from(target)).abs()))
                    .max_by(|a, b| a.1.total_cmp(&b.1));
                match worst {
                    Some((link, deviation)) => (
                        deviation <= f64::from(tolerance),
                        format!(
                            "link {}/{} lost {:.2}% ({deviation:.2} points from {target}%), tolerance {tolerance} points",
                            link.client,
                            link.direction,
                            link.stats.loss_pct()
                        ),
                    ),
                    None => (false, "no links".to_string()),
                }
            }
            Assertion::MaxDelayBelowMs(limit) => {
                let max = self
                    .links
                    .iter()
                    .map(|l| l.stats.delay_max_ms)
                    .max()
                    .unwrap_or(0);
                (
                    max < u64::from(limit),
                    format!("slowest delivery {max} ms, limit {limit} ms"),
                )
            }
            Assertion::EveryClientMovedAtLeast(metres) => {
                let least = self
                    .players
                    .iter()
                    .min_by(|a, b| a.distance_from_spawn_m.total_cmp(&b.distance_from_spawn_m));
                match least {
                    Some(player) => (
                        player.distance_from_spawn_m >= metres,
                        format!(
                            "player {} moved {:.2} m, required >= {metres} m",
                            player.id, player.distance_from_spawn_m
                        ),
                    ),
                    None => (false, "no players".to_string()),
                }
            }
            Assertion::MaxTickWorkBelow(limit) => (
                self.server.work_max < limit,
                format!(
                    "busiest tick {} units, limit {limit} (p95 {})",
                    self.server.work_max, self.server.work_p95
                ),
            ),
        };
        AssertionResult {
            name: assertion.name(),
            assertion: *assertion,
            passed,
            detail,
        }
    }

    /// `true` if every assertion passed.
    pub fn passed(&self) -> bool {
        self.verdict == Verdict::Pass
    }

    /// Names of the assertions that failed.
    pub fn failures(&self) -> Vec<&'static str> {
        self.assertions
            .iter()
            .filter(|a| !a.passed)
            .map(|a| a.name)
            .collect()
    }

    /// Pretty JSON, newline-terminated. Never fails: every field is a plain number, string or list.
    pub fn to_json(&self) -> String {
        let mut json = serde_json::to_string_pretty(self).expect("report is plain data");
        json.push('\n');
        json
    }

    /// Writes `<root>/<run id>/report.json` and returns its path.
    ///
    /// Revalidates the scenario first: `Scenario`'s fields are public, so a caller that built one by hand
    /// (the tests do) could otherwise put path characters in `scenario` and escape `root`.
    pub fn write_to(&self, root: &Path) -> io::Result<PathBuf> {
        self.scenario
            .validate()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
        let dir = root.join(self.scenario.run_id());
        fs::create_dir_all(&dir)?;
        let path = dir.join("report.json");
        fs::write(&path, self.to_json())?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scenario(asserts: Vec<Assertion>) -> Scenario {
        Scenario {
            scenario: "unit".to_string(),
            seed: 5,
            clients: 1,
            duration_s: 1,
            tick_hz: 30,
            network: crate::impair::Impairment::CLEAN,
            assert: asserts,
        }
    }

    fn player() -> PlayerReport {
        PlayerReport {
            id: 0,
            spawn: [0.0; 3],
            final_position: [3.0, 0.0, 4.0],
            distance_from_spawn_m: 5.0,
            intents_applied: 30,
            snapshots_received: 30,
            last_snapshot_tick: Some(29),
        }
    }

    fn link() -> LinkReport {
        LinkReport::new(
            0,
            "up",
            LinkStats {
                sent: 10,
                delivered: 9,
                lost: 1,
                delay_max_ms: 40,
                ..LinkStats::default()
            },
        )
    }

    fn report(asserts: Vec<Assertion>, server: ServerStats) -> RunReport {
        RunReport::new(scenario(asserts), server, vec![player()], vec![link()])
    }

    #[test]
    fn percentiles_use_nearest_rank() {
        let sorted: Vec<u64> = (1..=100).collect();
        assert_eq!(percentile(&sorted, 50), 50);
        assert_eq!(percentile(&sorted, 95), 95);
        assert_eq!(percentile(&[7], 95), 7);
        assert_eq!(percentile(&[], 95), 0);
        let stats = ServerStats::default().with_work(&[1, 5, 2]);
        assert_eq!(
            (stats.work_total, stats.work_max, stats.work_p50),
            (8, 5, 2)
        );
        assert!((stats.work_mean - 8.0 / 3.0).abs() < 1e-9);
    }

    // AC-5
    #[test]
    fn every_assertion_is_checked_against_the_measurements() {
        let passing = report(
            vec![
                Assertion::NoServerErrors,
                Assertion::NoClaimedStateApplied,
                Assertion::DeliveredPctAtLeast(90.0),
                Assertion::MaxDelayBelowMs(50),
                Assertion::LossPctWithin(10.0, 1.0),
                Assertion::EveryClientMovedAtLeast(4.0),
                Assertion::MaxTickWorkBelow(10),
            ],
            ServerStats {
                claims_rejected: 3,
                ..ServerStats::default()
            }
            .with_work(&[5, 9]),
        );
        assert!(passing.passed(), "{:?}", passing.failures());
        assert_eq!(passing.assertions.len(), 7);
        assert!(
            passing
                .assertions
                .iter()
                .all(|a| !a.detail.is_empty() && !a.name.is_empty())
        );

        let failing = report(
            vec![
                Assertion::NoServerErrors,
                Assertion::DeliveredPctAtLeast(95.0),
                Assertion::MaxDelayBelowMs(40),
                Assertion::LossPctWithin(3.0, 1.0),
                Assertion::EveryClientMovedAtLeast(6.0),
                Assertion::MaxTickWorkBelow(5),
            ],
            ServerStats {
                errors: 2,
                ..ServerStats::default()
            }
            .with_work(&[5, 9]),
        );
        assert_eq!(failing.verdict, Verdict::Fail);
        assert_eq!(
            failing.failures(),
            vec![
                "no_server_errors",
                "delivered_pct_at_least",
                "max_delay_below_ms",
                "loss_pct_within",
                "every_client_moved_at_least",
                "max_tick_work_below",
            ]
        );
    }

    // AC-3: a report that shows applied claims fails, whatever else passed.
    #[test]
    fn applied_claims_fail_the_run() {
        let broken = report(
            vec![Assertion::NoClaimedStateApplied],
            ServerStats {
                claims_rejected: 1,
                claims_applied: 1,
                ..ServerStats::default()
            },
        );
        assert_eq!(broken.verdict, Verdict::Fail);
        assert_eq!(broken.failures(), vec!["no_claimed_state_applied"]);
    }

    // AC-5
    #[test]
    fn report_json_has_the_required_fields_and_is_written_once_per_run() {
        let report = report(vec![Assertion::NoServerErrors], ServerStats::default());
        let json: serde_json::Value = serde_json::from_str(&report.to_json()).expect("valid json");
        for key in [
            "schema_version",
            "scenario",
            "server",
            "players",
            "links",
            "assertions",
            "verdict",
        ] {
            assert!(json.get(key).is_some(), "missing {key}");
        }
        assert_eq!(json["schema_version"], SCHEMA_VERSION);
        assert_eq!(json["verdict"], "pass");
        assert_eq!(json["scenario"]["seed"], 5);
        assert_eq!(json["server"]["claims_applied"], 0);
        assert_eq!(json["links"][0]["direction"], "up");
        assert_eq!(json["assertions"][0]["name"], "no_server_errors");

        let root = crate::test_dir("report-write");
        let path = report.write_to(&root).expect("write");
        assert_eq!(path, root.join("unit-seed5").join("report.json"));
        assert_eq!(fs::read_to_string(&path).expect("read"), report.to_json());
        // Deterministic path: a rerun replaces its own report instead of piling up directories.
        report.write_to(&root).expect("rewrite");
        assert_eq!(fs::read_dir(&root).expect("list").count(), 1);
    }

    // AC-5: a hand-built scenario name cannot write outside the report root.
    #[test]
    fn a_report_with_an_invalid_name_is_not_written() {
        let mut escaping = report(vec![Assertion::NoServerErrors], ServerStats::default());
        escaping.scenario.scenario = "../../etc".to_string();
        let root = crate::test_dir("report-escape");
        let err = escaping.write_to(&root).expect_err("must refuse");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(fs::read_dir(&root).expect("list").count(), 0);
    }
}
