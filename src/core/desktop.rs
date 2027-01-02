use anyhow::{Context, Result, ensure};
use std::{
    path::Path,
    process::{Command, Stdio},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Desktop {
    Explorer,
    Finder,
    Linux,
    Wsl,
}

fn available(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| {
            let path = dir.join(name);
            if !path.is_file() {
                return false;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                path.metadata()
                    .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
            }
            #[cfg(not(unix))]
            true
        })
    })
}

impl Desktop {
    pub fn detect() -> Option<Self> {
        if cfg!(windows) {
            return Some(Self::Explorer);
        }
        if cfg!(target_os = "macos") {
            return available("open").then_some(Self::Finder);
        }
        if std::env::var_os("WSL_INTEROP").is_some_and(|p| Path::new(&p).exists())
            && available("wslpath")
            && available("explorer.exe")
        {
            return Some(Self::Wsl);
        }
        let graphical = ["DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .any(|key| std::env::var_os(key).is_some_and(|s| !s.is_empty()));
        (graphical && available("xdg-open")).then_some(Self::Linux)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Explorer | Self::Wsl => "Explorer",
            Self::Finder => "Finder",
            Self::Linux => "File manager",
        }
    }

    pub fn open(self, path: &Path) -> Result<()> {
        ensure!(path.is_dir(), "Project directory missing");
        let target = if self == Self::Wsl {
            let output = Command::new("wslpath").arg("-w").arg(path).output()?;
            ensure!(
                output.status.success(),
                "Cannot convert project path for Explorer"
            );
            let text = String::from_utf8(output.stdout)?;
            let converted = text.trim_end_matches(['\r', '\n']);
            ensure!(!converted.is_empty(), "Empty Windows path");
            Path::new(converted).to_owned()
        } else {
            path.to_owned()
        };
        let program = match self {
            Self::Explorer | Self::Wsl => "explorer.exe",
            Self::Finder => "open",
            Self::Linux => "xdg-open",
        };
        let status = Command::new(program)
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .with_context(|| format!("Cannot start {}", self.label()))?;
        // Explorer can return 1 when it hands the request to an existing window.
        ensure!(
            status.success()
                || (matches!(self, Self::Explorer | Self::Wsl) && status.code() == Some(1)),
            "{} failed ({status})",
            self.label()
        );
        Ok(())
    }
}
