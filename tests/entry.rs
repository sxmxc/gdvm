use std::process::Command;

const GDVM: &str = env!("CARGO_BIN_EXE_gdvm");

#[test]
fn utilities_only() {
    let help = Command::new(GDVM).arg("--help").output().unwrap();
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(help.status.success() && text.contains("--setup-shim"));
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

#[cfg(unix)]
#[test]
fn setup_and_launch() -> anyhow::Result<()> {
    use std::{fs, os::unix::fs::PermissionsExt};
    let tmp = tempfile::tempdir_in("target")?;
    let home = tmp.path().canonicalize()?;
    let project = home.join("project");
    let child = project.join("child");
    fs::create_dir_all(&child)?;
    let root = home.join(".gdvm");
    let shim = root.join("bin/godot");
    for _ in 0..2 {
        let out = Command::new(GDVM)
            .env("HOME", &home)
            .arg("--setup-shim")
            .output()?;
        assert!(out.status.success());
    }
    for (id, code) in [("one", 13), ("two", 37)] {
        let dir = root.join("versions").join(id);
        fs::create_dir_all(&dir)?;
        let binary = project.join(id);
        fs::write(
            &binary,
            format!("#!/bin/sh\nprintf '%s\\n' \"$@\"\nexit {code}\n"),
        )?;
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755))?;
        let manifest = serde_json::json!({"id":id,"binary":binary,"templates":child,"custom":true,
            "engine":{"archive":null,"sha512":"","installed":""}});
        fs::write(dir.join("manifest.json"), manifest.to_string())?;
    }
    fs::write(root.join("config.toml"), "default = 'one'")?;
    for code in [13, 37] {
        if code == 37 {
            fs::write(project.join(".godot-version"), "two\n")?;
        }
        let out = Command::new(&shim)
            .current_dir(&child)
            .env("HOME", &home)
            .args(["--help", "--version", "--headless", "a b", ""])
            .output()?;
        assert_eq!(out.status.code(), Some(code));
        assert_eq!(out.stdout, b"--help\n--version\n--headless\na b\n\n");
    }
    Ok(())
}
