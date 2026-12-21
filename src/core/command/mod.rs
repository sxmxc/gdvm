//! Optional terminal command. Never install it into a shared binary directory.
use super::paths::Paths;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{env, fs, io::ErrorKind, path::PathBuf, process::Command};

#[cfg(unix)]
#[path = "unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;

pub const NAME: &str = if cfg!(windows) { "godot.exe" } else { "godot" };

#[derive(Clone, Serialize, Deserialize)]
pub struct Installation {
    // The exact symlink destination on Unix or the installed copy's digest on Windows.
    identity: String,
    changes: platform::Changes,
}

pub fn run(paths: Paths) -> Result<()> {
    ensure!(
        paths.settings.godot_command.is_some(),
        "Enable the godot command in gdvm Settings first"
    );
    let id = match paths.local()? {
        Some(id) => id,
        None => paths
            .global()?
            .context("Open gdvm, select an installed editor and press g to set a default.")?,
    };
    let build = paths.load(&id)?;
    let binary = platform::executable(build.binary);
    ensure!(
        binary.canonicalize()? != env::current_exe()?.canonicalize()?,
        "Cannot run gdvm as a Godot editor"
    );
    let mut cmd = Command::new(binary);
    cmd.args(env::args_os().skip(1));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(cmd.exec().into())
    }
    #[cfg(windows)]
    std::process::exit(cmd.status()?.code().unwrap_or(1))
}

impl Paths {
    fn command_path(&self) -> PathBuf {
        self.root.join("bin").join(NAME)
    }

    pub fn other_command(&self) -> Option<PathBuf> {
        let path = env::var_os("PATH").unwrap_or_default();
        env::split_paths(&path)
            .find_map(|dir| platform::find(&dir))
            .and_then(|path| std::path::absolute(path).ok())
            .filter(|p| *p != self.command_path())
    }

    pub fn command_status(&self) -> String {
        let target = self.command_path();
        let enabled = self.settings.godot_command.is_some();
        if enabled && !target.is_file() {
            return "Missing · save to repair".into();
        }
        if let Some(old) = &self.settings.godot_command
            && !platform::matches(&target, &old.identity)
        {
            return "Command replaced outside gdvm · left unchanged".into();
        }
        if !enabled && fs::symlink_metadata(&target).is_ok() {
            return format!("Already exists at {}", target.display());
        }
        if let Some(other) = self.other_command() {
            return format!("Another godot command is on PATH · {}", other.display());
        }
        let path = env::var_os("PATH").unwrap_or_default();
        if !enabled {
            "Disabled"
        } else if env::split_paths(&path).any(|d| d.join(NAME) == target) {
            "Active"
        } else {
            "Enabled · open a new terminal"
        }
        .into()
    }

    pub fn maintain_command(&mut self) -> Result<()> {
        if let Some(old) = &self.settings.godot_command {
            let target = self.command_path();
            if platform::matches(&target, &old.identity)
                && platform::identity(&env::current_exe()?.canonicalize()?)? == old.identity
            {
                return Ok(());
            }
            self.save_settings(self.settings.clone(), true)?;
        }
        Ok(())
    }

    pub(super) fn configure_command(
        &self,
        enabled: bool,
        commit: impl FnOnce(Option<Installation>) -> Result<()>,
    ) -> Result<()> {
        let target = self.command_path();
        let bin = target.parent().unwrap();
        let old = self.settings.godot_command.as_ref();
        if !enabled && old.is_none() {
            return commit(None);
        }
        ensure!(
            !bin.is_symlink(),
            "Refusing to modify a linked gdvm bin directory"
        );
        let exists = match fs::symlink_metadata(&target) {
            Ok(_) => true,
            Err(e) if e.kind() == ErrorKind::NotFound => false,
            Err(e) => return Err(e.into()),
        };
        let owned = exists && old.is_some_and(|i| platform::matches(&target, &i.identity));
        if !enabled {
            let changes = &old.unwrap().changes;
            // Leave a replacement executable untouched.
            let backup = if owned {
                let stage = tempfile::tempdir_in(bin)?;
                fs::rename(&target, stage.path().join(NAME))?;
                Some(stage)
            } else {
                None
            };
            let result = platform::remove_path(bin, changes).and_then(|_| {
                commit(None).inspect_err(|_| {
                    let _ = platform::restore_path(bin, changes);
                })
            });
            if result.is_err()
                && let Some(stage) = backup
            {
                fs::rename(stage.path().join(NAME), &target)?;
            }
            return result;
        }
        ensure!(
            !exists || owned,
            "Won't overwrite {}. Move the existing command first.",
            target.display()
        );
        let source = env::current_exe()?.canonicalize()?;
        let identity = platform::identity(&source)?;
        if owned
            && let Some(old) = old
            && old.identity == identity
        {
            return commit(Some(old.clone()));
        }
        fs::create_dir_all(bin)?;
        let stage = tempfile::tempdir_in(bin)?;
        let backup = stage.path().join(NAME);
        if owned {
            fs::rename(&target, &backup)?;
        }
        let install = || -> Result<()> {
            platform::install(&target, &source)?;
            let changes = match old {
                Some(old) => old.changes.clone(),
                None => platform::add_path(bin)?,
            };
            commit(Some(Installation {
                identity: identity.clone(),
                changes: changes.clone(),
            }))
            .inspect_err(|_| {
                if old.is_none() {
                    let _ = platform::remove_path(bin, &changes);
                }
            })
        };
        if let Err(err) = install() {
            if platform::matches(&target, &identity) {
                fs::remove_file(&target)?;
            }
            if owned {
                fs::rename(backup, target)?;
            }
            return Err(err);
        }
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn command_lifecycle() -> Result<()> {
        // Run with isolated shell environment variables, even under parallel cargo test.
        if env::var_os("GDVM_TEST_COMMAND_HOME").is_none() {
            let temp = tempfile::tempdir_in("target")?;
            let result = Command::new(env::current_exe()?)
                .args([
                    "--exact",
                    "core::command::tests::command_lifecycle",
                    "--nocapture",
                ])
                .env_clear()
                .env("HOME", temp.path())
                .env("GDVM_TEST_COMMAND_HOME", temp.path())
                .env("SHELL", "/bin/bash")
                .env("PATH", "/usr/bin:/bin")
                .output()?;
            ensure!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            return Ok(());
        }
        let mut paths = Paths::new()?;
        let home = PathBuf::from(env::var_os("GDVM_TEST_COMMAND_HOME").unwrap());
        assert_eq!(paths.root, home.join(".gdvm"));
        let file = home.join(".bashrc");
        let login = home.join(".profile");
        let target = paths.command_path();
        let original = "# existing profile";
        fs::write(&file, original)?;
        paths.maintain_command()?;
        assert!(!target.exists() && !login.exists());
        assert!(
            paths
                .configure_command(true, |_| anyhow::bail!("failed commit"))
                .is_err()
        );
        assert_eq!(fs::read_to_string(&file)?, original);
        assert!(!target.exists() && !login.exists());

        paths.save_settings(paths.settings.clone(), true)?;
        let mut paths = Paths::new()?;
        paths.maintain_command()?;
        assert_eq!(target.canonicalize()?, env::current_exe()?.canonicalize()?);
        let shell = Command::new("/bin/bash")
            .args(["-c", ". ~/.bashrc; . ~/.profile; command -v godot"])
            .output()?;
        assert_eq!(
            String::from_utf8(shell.stdout)?.trim(),
            target.to_str().unwrap()
        );
        let updated = fs::read_to_string(&file)?;
        assert_eq!(updated.matches("# gdvm: godot command").count(), 1);
        fs::write(&file, format!("{updated}\n# added later"))?;
        fs::remove_file(&target)?;
        paths.maintain_command()?;
        assert!(target.is_symlink());
        paths.save_settings(paths.settings.clone(), false)?;
        assert_eq!(
            fs::read_to_string(&file)?,
            format!("{original}\n# added later")
        );
        assert!(!target.exists() && !login.exists());
        paths.save_settings(paths.settings.clone(), true)?;
        fs::remove_file(&target)?;
        fs::write(&target, "another executable")?;
        paths.save_settings(paths.settings.clone(), false)?;
        assert!(paths.save_settings(paths.settings.clone(), true).is_err());
        assert_eq!(fs::read_to_string(&target)?, "another executable");
        Ok(())
    }
}
