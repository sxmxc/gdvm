use std::process::Command;

const GDVM: &str = env!("CARGO_BIN_EXE_gdvm");

#[test]
fn utilities_only() {
    let help = Command::new(GDVM).arg("--help").output().unwrap();
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(help.status.success() && !text.contains("shim"));
    assert!(!text.contains("Commands:"));
    assert!(
        Command::new(GDVM)
            .arg("--version")
            .output()
            .unwrap()
            .status
            .success()
    );
    for name in [
        "--setup-shim",
        "install",
        "templates",
        "use",
        "register",
        "verify",
        "list",
        "remove",
    ] {
        let output = Command::new(GDVM).arg(name).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(!output.stdout.contains(&27));
    }
}
