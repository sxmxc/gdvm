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

#[cfg(unix)]
#[test]
fn optional_command_forwards_arguments_and_exit_status() -> anyhow::Result<()> {
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };
    let tmp = tempfile::tempdir_in("target")?;
    let home = tmp.path();
    let root = home.join(".gdvm");
    let child = home.join("project/child");
    fs::create_dir_all(&child)?;
    fs::create_dir_all(root.join("bin"))?;
    let command = root.join("bin/godot");
    symlink(GDVM, &command)?;
    let launch = || {
        Command::new(&command)
            .current_dir(&child)
            .env("HOME", home)
            .args(["--help", "--version", "--headless", "a b", ""])
            .output()
    };
    assert!(!launch()?.status.success());
    fs::write(
        root.join("config.toml"),
        "default = 'one'\n[godot_command]\nidentity = 'test'\nchanges = []\n",
    )?;
    for (id, code) in [("one", 13), ("two", 37)] {
        let dir = root.join("versions").join(id);
        fs::create_dir_all(&dir)?;
        let binary = dir.join("editor");
        fs::write(
            &binary,
            format!("#!/bin/sh\nprintf '%s\\n' \"$@\"\nexit {code}\n"),
        )?;
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755))?;
        let manifest = serde_json::json!({"id":id,"binary":binary,"templates":child,"custom":true,
            "engine":{"archive":null,"sha512":"","installed":""}});
        fs::write(dir.join("manifest.json"), manifest.to_string())?;
        if id == "two" {
            fs::write(home.join("project/.godot-version"), "two\n")?;
        }
        let out = launch()?;
        assert_eq!(out.status.code(), Some(code));
        assert_eq!(out.stdout, b"--help\n--version\n--headless\na b\n\n");
    }
    fs::write(child.join(".godot-version"), "missing")?;
    assert!(!launch()?.status.success());
    Ok(())
}
