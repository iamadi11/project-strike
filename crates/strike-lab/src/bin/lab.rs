//! `lab <suite>` — runs a StrikeTestLab suite and reports every scenario's verdict.
//!
//! Exit codes: 0 every assertion passed, 1 a scenario failed, 2 usage or a bad scenario file.
//! `quality/gates.yaml` calls suites through `just lab <suite>`; wiring that recipe to this binary is a
//! protected-path change (owner approval), so until then run it with cargo:
//!
//! ```text
//! cargo run -p strike-lab --bin lab -- smoke
//! cargo run -p strike-lab --bin lab -- --list
//! ```

use std::path::PathBuf;
use std::process::ExitCode;

use strike_lab::suite;

const USAGE: &str = "usage: lab [--out <dir>] [--root <dir>] <suite> | lab --list";

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut root = suite::scenario_root();
    let mut out = suite::default_report_root();
    let mut suite_name: Option<String> = None;
    let mut list = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--list" => list = true,
            "--out" | "--root" => {
                let Some(value) = args.next() else {
                    eprintln!("{arg} needs a directory\n{USAGE}");
                    return ExitCode::from(2);
                };
                if arg == "--out" {
                    out = PathBuf::from(value);
                } else {
                    root = PathBuf::from(value);
                }
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other if other.starts_with('-') => {
                eprintln!("unknown option {other}\n{USAGE}");
                return ExitCode::from(2);
            }
            other => {
                if suite_name.is_some() {
                    eprintln!("one suite at a time, got '{other}' as well\n{USAGE}");
                    return ExitCode::from(2);
                }
                suite_name = Some(other.to_string());
            }
        }
    }

    if list {
        match suite::available(&root) {
            Ok(names) => {
                for name in names {
                    println!("{name}");
                }
                return ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("FAIL: cannot list suites in {}: {err}", root.display());
                return ExitCode::from(2);
            }
        }
    }
    let Some(name) = suite_name else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };

    match suite::run_suite(&root, &name, &out) {
        Ok(outcome) => {
            println!(
                "suite {}: {} scenario(s)",
                outcome.suite,
                outcome.scenarios.len()
            );
            for scenario in &outcome.scenarios {
                println!("{scenario}");
            }
            if outcome.passed {
                println!("PASS: suite {}", outcome.suite);
                ExitCode::SUCCESS
            } else {
                eprintln!("FAIL: suite {}", outcome.suite);
                ExitCode::FAILURE
            }
        }
        Err(err) => {
            eprintln!("FAIL: {err}");
            ExitCode::from(2)
        }
    }
}
