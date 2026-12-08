//! Scenario files: what a lab run does and what must hold afterwards (contract AC-1).
//!
//! RON, like every other data file in the project (`strike-data`), so the lab needs no second
//! serialization format. Unknown fields are rejected and every value is range-checked. Two fields may be
//! omitted: `tick_hz` (defaults to the simulation's tick rate) and `network` (defaults to a clean link).
//! `network` also defaults *field by field*, so `network: Impairment(latency_ms: 90)` means no jitter, no
//! loss, no duplication and no reordering.
//!
//! ```ron
//! Scenario(
//!     scenario: "movement-8p",
//!     seed: 1234,
//!     clients: 8,
//!     duration_s: 10,
//!     network: Impairment(latency_ms: 60, jitter_ms: 20, loss_pct: 1.0),
//!     assert: [NoServerErrors, NoClaimedStateApplied, DeliveredPctAtLeast(95.0)],
//! )
//! ```

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::impair::{Impairment, ImpairmentError};
use crate::net::MAX_CLIENTS;

/// Schema version of a scenario file and of the reports produced from it.
pub const SCHEMA_VERSION: u32 = 1;

/// Longest run a scenario may ask for, in simulated seconds.
///
/// ponytail: the cap is generous (an hour at 240 Hz is 864 000 ticks, minutes of CPU inside a gate), so a
/// suite meant for a gate should stay in the tens of seconds; the bundled smoke scenarios use 10 s.
pub const MAX_DURATION_S: u32 = 3_600;

/// One lab run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    /// Name of the scenario; also the report directory, so `a-z`, `0-9`, `-` and `_` only.
    pub scenario: String,
    /// Seed for every random decision of the run: impairment and client intent.
    pub seed: u64,
    /// Simulated clients, `1..=8`.
    pub clients: u8,
    /// Simulated duration in seconds.
    pub duration_s: u32,
    /// Server tick rate; defaults to the simulation's own [`strike_sim::TICK_HZ`].
    #[serde(default = "default_tick_hz")]
    pub tick_hz: u32,
    /// Impairment applied to every link; defaults to [`Impairment::CLEAN`].
    #[serde(default)]
    pub network: Impairment,
    /// What must hold when the run ends. At least one.
    pub assert: Vec<Assertion>,
}

fn default_tick_hz() -> u32 {
    strike_sim::TICK_HZ
}

/// A condition checked against the finished run.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Assertion {
    /// The server loop recorded no internal error (e.g. a player state that went non-finite).
    NoServerErrors,
    /// No client-claimed state was applied — server authority held.
    NoClaimedStateApplied,
    /// At least this percentage of offered packets reached the far end.
    DeliveredPctAtLeast(f32),
    /// No delivery took longer than this many milliseconds.
    MaxDelayBelowMs(u32),
    /// The measured loss rate of every link is within `(target, tolerance)` percentage points of the
    /// configured `loss_pct` — the two-sided check that the impairment really did what the scenario asked.
    /// Pick the tolerance from the packet count: 3 sigma is `3 * sqrt(p * (1 - p) / n) * 100` points
    /// (docs/TESTING.md §2).
    LossPctWithin(f32, f32),
    /// Every client's player moved at least this many metres from its spawn.
    EveryClientMovedAtLeast(f32),
    /// No tick cost more than this many units of simulated work (see `runner::ServerStats`).
    MaxTickWorkBelow(u64),
}

impl Assertion {
    /// Stable name used in reports.
    pub fn name(&self) -> &'static str {
        match self {
            Self::NoServerErrors => "no_server_errors",
            Self::NoClaimedStateApplied => "no_claimed_state_applied",
            Self::DeliveredPctAtLeast(_) => "delivered_pct_at_least",
            Self::MaxDelayBelowMs(_) => "max_delay_below_ms",
            Self::LossPctWithin(_, _) => "loss_pct_within",
            Self::EveryClientMovedAtLeast(_) => "every_client_moved_at_least",
            Self::MaxTickWorkBelow(_) => "max_tick_work_below",
        }
    }

    fn validate(&self) -> Result<(), ScenarioError> {
        let finite = |v: f32| v.is_finite() && v >= 0.0;
        let ok = match *self {
            Self::DeliveredPctAtLeast(pct) => finite(pct) && pct <= 100.0,
            Self::LossPctWithin(target, tolerance) => {
                finite(target) && target <= 100.0 && finite(tolerance) && tolerance <= 100.0
            }
            Self::EveryClientMovedAtLeast(m) => finite(m),
            _ => true,
        };
        if ok {
            Ok(())
        } else {
            Err(ScenarioError::Assertion(self.name()))
        }
    }
}

/// Why a scenario was rejected. Every variant names the field at fault.
#[derive(Debug, Clone, PartialEq)]
pub enum ScenarioError {
    /// The file is not valid RON, or has a field the schema does not know.
    Syntax(String),
    /// `scenario` is empty, too long, or holds characters a directory name may not.
    Name,
    /// `clients` is 0 or above [`MAX_CLIENTS`].
    Clients,
    /// `duration_s` is 0 or above [`MAX_DURATION_S`].
    Duration,
    /// `tick_hz` is 0 or above 240.
    TickHz,
    /// `assert` is empty: a run that asserts nothing cannot fail, so it is not a test.
    NoAssertions,
    /// An assertion's parameter is out of range.
    Assertion(&'static str),
    /// `network` was rejected.
    Network(ImpairmentError),
}

impl fmt::Display for ScenarioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(msg) => write!(f, "not a valid scenario: {msg}"),
            Self::Name => write!(f, "scenario: 1..=64 characters of [a-z0-9_-]"),
            Self::Clients => write!(f, "clients: 1..={MAX_CLIENTS}"),
            Self::Duration => write!(f, "duration_s: 1..={MAX_DURATION_S}"),
            Self::TickHz => write!(f, "tick_hz: 1..=240"),
            Self::NoAssertions => write!(f, "assert: at least one assertion required"),
            Self::Assertion(name) => write!(f, "assert: {name} has an out-of-range parameter"),
            Self::Network(err) => write!(f, "network: {err}"),
        }
    }
}

impl std::error::Error for ScenarioError {}

impl Scenario {
    /// Parses `text` and validates it. The only way to get a [`Scenario`] from a file.
    pub fn parse(text: &str) -> Result<Self, ScenarioError> {
        let scenario: Self =
            ron::from_str(text).map_err(|e| ScenarioError::Syntax(e.to_string()))?;
        scenario.validate()?;
        Ok(scenario)
    }

    /// Rejects values the runner cannot honour.
    pub fn validate(&self) -> Result<(), ScenarioError> {
        let name_ok = (1..=64).contains(&self.scenario.len())
            && self
                .scenario
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
        if !name_ok {
            return Err(ScenarioError::Name);
        }
        if self.clients == 0 || self.clients > MAX_CLIENTS {
            return Err(ScenarioError::Clients);
        }
        if self.duration_s == 0 || self.duration_s > MAX_DURATION_S {
            return Err(ScenarioError::Duration);
        }
        if self.tick_hz == 0 || self.tick_hz > 240 {
            return Err(ScenarioError::TickHz);
        }
        self.network.validate().map_err(ScenarioError::Network)?;
        if self.assert.is_empty() {
            return Err(ScenarioError::NoAssertions);
        }
        for assertion in &self.assert {
            assertion.validate()?;
        }
        Ok(())
    }

    /// Total number of server ticks the run simulates.
    pub fn ticks(&self) -> u64 {
        u64::from(self.duration_s) * u64::from(self.tick_hz)
    }

    /// Directory name for this run's report: deterministic, so a rerun overwrites its own report and
    /// nothing depends on the wall clock.
    pub fn run_id(&self) -> String {
        format!("{}-seed{}", self.scenario, self.seed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r#"Scenario(
        scenario: "movement-8p",
        seed: 1234,
        clients: 8,
        duration_s: 10,
        network: Impairment(latency_ms: 60, jitter_ms: 20, loss_pct: 1.5),
        assert: [NoServerErrors, DeliveredPctAtLeast(95.0), EveryClientMovedAtLeast(1.0)],
    )"#;

    // AC-1
    #[test]
    fn valid_scenario_parses_with_stated_defaults() {
        let s = Scenario::parse(VALID).expect("valid");
        assert_eq!(s.scenario, "movement-8p");
        assert_eq!((s.seed, s.clients, s.duration_s), (1234, 8, 10));
        assert_eq!(
            s.tick_hz,
            strike_sim::TICK_HZ,
            "tick_hz defaults to the sim"
        );
        assert_eq!(s.network.latency_ms, 60);
        assert_eq!(s.network.duplicate_pct, 0.0);
        assert_eq!(s.ticks(), 300);
        assert_eq!(s.run_id(), "movement-8p-seed1234");
        // Round trip: a report embeds the scenario, so it must survive serialization.
        let ron = ron::to_string(&s).expect("serialize");
        assert_eq!(Scenario::parse(&ron), Ok(s));
    }

    // AC-1: `network` may be omitted entirely.
    #[test]
    fn network_defaults_to_clean() {
        let s = Scenario::parse(
            r#"Scenario(scenario: "clean", seed: 0, clients: 1, duration_s: 1, assert: [NoServerErrors])"#,
        )
        .expect("valid");
        assert_eq!(s.network, Impairment::CLEAN);
    }

    // AC-1
    #[test]
    fn invalid_scenarios_are_rejected() {
        // One builder, so no case can accidentally set a field twice (which RON rejects as a syntax error
        // and would hide the validation this test is about).
        let scenario = |name: &str, clients: &str, duration: &str, extra: &str, asserts: &str| {
            format!(
                r#"Scenario(scenario: "{name}", seed: 0, clients: {clients}, duration_s: {duration},
                   {extra}assert: [{asserts}])"#
            )
        };
        let case = |field: &str, value: &str| {
            let extra = format!("{field}: {value}, ");
            scenario("ok", "1", "1", &extra, "NoServerErrors")
        };
        let bad_name = |name: &str| scenario(name, "1", "1", "", "NoServerErrors");
        let bad_count = |field: &str, value: &str| match field {
            "clients" => scenario("ok", value, "1", "", "NoServerErrors"),
            _ => scenario("ok", "1", value, "", "NoServerErrors"),
        };
        let cases: [(String, ScenarioError); 12] = [
            (bad_name(""), ScenarioError::Name),
            (bad_name("Movement"), ScenarioError::Name),
            (bad_name("../escape"), ScenarioError::Name),
            (bad_count("clients", "0"), ScenarioError::Clients),
            (bad_count("clients", "9"), ScenarioError::Clients),
            (bad_count("duration_s", "0"), ScenarioError::Duration),
            (bad_count("duration_s", "3601"), ScenarioError::Duration),
            (case("tick_hz", "0"), ScenarioError::TickHz),
            (case("tick_hz", "241"), ScenarioError::TickHz),
            (
                case("network", "Impairment(loss_pct: 101.0)"),
                ScenarioError::Network(ImpairmentError::Percentage("loss_pct")),
            ),
            (
                scenario("ok", "1", "1", "", "DeliveredPctAtLeast(150.0)"),
                ScenarioError::Assertion("delivered_pct_at_least"),
            ),
            (
                scenario("ok", "1", "1", "", "LossPctWithin(3.0, 200.0)"),
                ScenarioError::Assertion("loss_pct_within"),
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(Scenario::parse(&text), Err(expected), "{text}");
        }
    }

    // AC-1: a run with no assertion cannot fail, and a typo must not be ignored.
    #[test]
    fn empty_assertions_and_unknown_fields_are_rejected() {
        let empty = r#"Scenario(scenario: "x", seed: 0, clients: 1, duration_s: 1, assert: [])"#;
        assert_eq!(Scenario::parse(empty), Err(ScenarioError::NoAssertions));
        let typo = r#"Scenario(scenario: "x", seed: 0, clients: 1, duration_s: 1,
                     assert: [NoServerErrors], latency: 50)"#;
        assert!(matches!(
            Scenario::parse(typo),
            Err(ScenarioError::Syntax(_))
        ));
        // A typo inside `network` must be rejected too, not swallowed by the field defaults.
        let inner_typo = r#"Scenario(scenario: "x", seed: 0, clients: 1, duration_s: 1,
                     assert: [NoServerErrors], network: Impairment(latency: 50))"#;
        assert!(matches!(
            Scenario::parse(inner_typo),
            Err(ScenarioError::Syntax(_))
        ));
        let not_ron = "clients: 8";
        assert!(matches!(
            Scenario::parse(not_ron),
            Err(ScenarioError::Syntax(_))
        ));
    }
}
