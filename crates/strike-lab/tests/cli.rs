//! The `lab` binary's observable contract: exit codes, summary lines and reproducibility across processes
//! (contract AC-2, AC-5, AC-6). These are the only checks that run the deliverable the gates will call.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

fn lab(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lab"))
        .args(args)
        .output()
        .expect("run the lab binary")
}

/// A fresh directory for one check: test name, process id and a counter, so concurrent runs cannot collide.
fn temp_dir(name: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let unique = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "strike-lab-cli-{name}-{}-{unique}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn scenario_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("scenarios")
}

fn write_suite(root: &Path, suite: &str, file: &str, text: &str) {
    let dir = root.join(suite);
    std::fs::create_dir_all(&dir).expect("suite dir");
    std::fs::write(dir.join(file), text).expect("scenario file");
}

// AC-5, AC-6
#[test]
fn the_smoke_suite_exits_zero_and_reports_every_scenario() {
    let out = temp_dir("smoke");
    let result = lab(&["--out", out.to_str().expect("utf-8"), "smoke"]);
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(result.status.success(), "{stdout}{:?}", result.status);
    assert!(stdout.contains("suite smoke: 2 scenario(s)"), "{stdout}");
    assert!(stdout.contains("PASS movement-8p.ron"), "{stdout}");
    assert!(stdout.contains("PASS lossy-4p.ron"), "{stdout}");
    assert!(stdout.contains("PASS: suite smoke"), "{stdout}");
    for run in ["movement-8p-seed1234", "lossy-4p-seed20251208"] {
        assert!(out.join(run).join("report.json").is_file(), "{run}");
    }
}

// AC-2: the same scenario in two separate processes must produce the same bytes.
#[test]
fn two_processes_write_byte_identical_reports() {
    let (first, second) = (temp_dir("proc-a"), temp_dir("proc-b"));
    for out in [&first, &second] {
        let result = lab(&["--out", out.to_str().expect("utf-8"), "smoke"]);
        assert!(result.status.success(), "{:?}", result.status);
    }
    for run in ["movement-8p-seed1234", "lossy-4p-seed20251208"] {
        let path = |root: &Path| std::fs::read(root.join(run).join("report.json")).expect("report");
        assert_eq!(
            path(&first),
            path(&second),
            "{run} differs between processes"
        );
    }
}

// AC-5, AC-6: a failed assertion is exit 1, and the failing assertion is named.
#[test]
fn a_failing_scenario_exits_one_and_names_the_assertion() {
    let root = temp_dir("failing");
    let out = root.join("reports");
    write_suite(
        &root,
        "bad",
        "impossible.ron",
        r#"Scenario(scenario: "impossible", seed: 1, clients: 1, duration_s: 1,
             assert: [MaxTickWorkBelow(1)])"#,
    );
    let result = lab(&[
        "--root",
        root.to_str().expect("utf-8"),
        "--out",
        out.to_str().expect("utf-8"),
        "bad",
    ]);
    assert_eq!(result.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.contains("FAIL impossible.ron"), "{stdout}");
    assert!(stdout.contains("max_tick_work_below"), "{stdout}");
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("FAIL: suite bad"),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

// AC-6: everything that is not a verdict is exit 2 — never a silent success.
#[test]
fn usage_and_configuration_errors_exit_two() {
    let root = scenario_root().to_str().expect("utf-8").to_string();
    let cases: Vec<(Vec<&str>, &str)> = vec![
        (vec!["--root", &root, "nosuch"], "unknown suite 'nosuch'"),
        (vec![], "usage: lab"),
        (vec!["--out"], "--out needs a directory"),
        (vec!["--nope", "smoke"], "unknown option --nope"),
        (vec!["smoke", "smoke"], "one suite at a time"),
        (
            vec!["--root", "/nonexistent-root", "--list"],
            "cannot list suites",
        ),
    ];
    for (args, expected) in cases {
        let result = lab(&args);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert_eq!(result.status.code(), Some(2), "{args:?} -> {stderr}");
        assert!(stderr.contains(expected), "{args:?} -> {stderr}");
    }
}

// AC-6
#[test]
fn list_prints_the_available_suites() {
    let result = lab(&["--list"]);
    assert!(result.status.success());
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "smoke");
}
