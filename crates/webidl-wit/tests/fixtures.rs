//! Snapshot tests: each `fixtures/<name>.webidl` is generated for `Window`
//! and compared with `fixtures/<name>.out`, which holds the diagnostics
//! followed by the WIT. Run with `BLESS=1` to update the snapshots.

use std::path::Path;

use webidl_wit::parse::Source;

const GLOBAL: &str = "[Global=Window, Exposed=Window] interface Window {};\n";

fn snapshot(idl: &str) -> String {
    let text = if idl.contains("interface Window") {
        idl.to_string()
    } else {
        format!("{GLOBAL}{idl}")
    };
    let output = webidl_wit::generate(
        &[Source {
            name: "test.webidl".into(),
            text,
        }],
        "Window",
    );
    let mut out = String::new();
    for d in &output.diagnostics.0 {
        out.push_str(&format!("// {d}\n"));
    }
    if let Some(package) = output.package {
        out.push_str(&package.to_string());
    }
    out
}

#[test]
fn fixtures() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let bless = std::env::var_os("BLESS").is_some();
    let mut failures = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "webidl"))
    {
        let actual = snapshot(&std::fs::read_to_string(path).unwrap());
        let expected_path = path.with_extension("out");
        if bless {
            std::fs::write(&expected_path, &actual).unwrap();
            continue;
        }
        let expected = std::fs::read_to_string(&expected_path).unwrap_or_default();
        if actual != expected {
            failures.push(format!("{}:\n{actual}", path.display()));
        }
    }
    assert!(
        failures.is_empty(),
        "snapshot mismatches (rerun with BLESS=1 to update):\n{}",
        failures.join("\n")
    );
}
