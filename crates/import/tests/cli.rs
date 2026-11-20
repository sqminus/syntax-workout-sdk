use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_syntax-import"))
}

fn fixture(rel: &str) -> String {
    format!("{}/tests/fixtures/{rel}", env!("CARGO_MANIFEST_DIR"))
}

fn roundtrip(rel: &str, extra: &[&str]) -> std::process::Output {
    let mut command = bin();
    command
        .arg("roundtrip")
        .arg(fixture(rel))
        .arg("--tz")
        .arg("Europe/London");
    command.args(extra);
    command.output().unwrap()
}

#[test]
fn roundtrip_accepts_the_six_valid_fixtures_and_rejects_the_lb_synthetic() {
    let strong_units = ["--weight-unit", "kg", "--distance-unit", "m"];
    let cases = [
        ("strong/strong-sample.csv", strong_units.as_slice(), true),
        ("strong/strong-sample-semicolon-metric.csv", &[], true),
        (
            "strong/strong-sample-comma-10col.csv",
            strong_units.as_slice(),
            true,
        ),
        ("strong/strong-c-setcodes-synthetic.csv", &[], true),
        ("hevy/hevy-sample.csv", &[], true),
        ("hevy/hevy-sample-descriptions.csv", &[], true),
        ("hevy/hevy-sample-lbs-synthetic.csv", &[], false),
    ];
    for (path, extra, ok) in cases {
        let output = roundtrip(path, extra);
        let status = output.status.code();
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        if ok {
            assert_eq!(status, Some(0), "{path}\n{stderr}");
            assert!(stdout.contains("roundtrip ok"), "{path}: {stdout}");
        } else {
            assert_eq!(status, Some(1), "{path}");
            assert!(
                stderr.contains("set_type"),
                "expected the rejection reason, got {stderr}"
            );
        }
    }
}
