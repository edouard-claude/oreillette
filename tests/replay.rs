use serde_json::Value;
use std::process::Command;

#[test]
fn annotated_meeting() {
    let result = Command::new(env!("CARGO_BIN_EXE_oreillette"))
        .args([
            "replay",
            "--input",
            "tests/fixtures/meeting.jsonl",
            "--clock",
            "virtual",
            "--provider",
            "fixture",
        ])
        .output()
        .unwrap();
    assert!(result.status.success());
    let events: Vec<Value> = result
        .stdout
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_slice(l).unwrap())
        .collect();
    let shows: Vec<_> = events
        .iter()
        .filter_map(|e| Some((e["display"].as_f64()? as usize, e["show"].as_str()?)))
        .collect();
    assert_eq!(
        shows,
        [
            (115, "refocus"),
            (160, "challenge"),
            (330, "refocus"),
            (385, "challenge"),
            (675, "link"),
            (975, "challenge"),
            (1065, "challenge"),
            (1385, "example"),
            (1525, "challenge")
        ]
    );
    assert_eq!(events.last().unwrap()["rejected"]["stale"], 1);
    assert_eq!(events.last().unwrap()["rejected"]["provider"], 1);
}
