use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub struct Paths {
    pub root: PathBuf,
    pub templates: PathBuf,
    pub cwd: PathBuf,
}
#[derive(Default, Deserialize, Serialize)]
struct Config {
    default: Option<String>,
}

pub fn validate(id: &str) -> Result<()> {
    ensure!(
        id.starts_with(|c: char| c.is_ascii_alphanumeric())
            && !id.ends_with('.')
            && id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c)),
        "Invalid version ID: {id}"
    );
    Ok(())
}
pub fn normalize(raw: &str) -> String {
    let (base, mono) = raw
        .strip_suffix("-mono")
        .map_or((raw, ""), |v| (v, "-mono"));
    let stable = if base.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        "-stable"
    } else {
        ""
    };
    format!("{base}{stable}{mono}")
}

pub fn save(path: &Path, data: impl AsRef<[u8]>) -> Result<()> {
    let parent = path.parent().context("Missing parent")?;
    fs::create_dir_all(parent)?;
    let tmp = tempfile::NamedTempFile::new_in(parent)?;
    fs::write(tmp.path(), data)?;
    tmp.persist(path)?;
    Ok(())
}
fn optional(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| path.display().to_string()),
    }
}
impl Paths {
    pub fn new() -> Result<Self> {
        let root = dirs::home_dir()
            .context("Missing home directory")?
            .join(".gdvm");
        let templates = dirs::data_dir()
            .context("Missing data directory")?
            .join(if cfg!(target_os = "linux") {
                "godot"
            } else {
                "Godot"
            })
            .join("export_templates");
        Ok(Self {
            root,
            templates,
            cwd: std::env::current_dir()?,
        })
    }
    pub fn setup_shim(&self) -> Result<PathBuf> {
        let bin = self.root.join("bin");
        fs::create_dir_all(&bin)?;
        let target = bin.join(if cfg!(windows) { "godot.exe" } else { "godot" });
        let exe = std::env::current_exe()?.canonicalize()?;
        #[cfg(unix)]
        if target.canonicalize().ok().as_ref() != Some(&exe) {
            std::os::unix::fs::symlink(&exe, &target).with_context(|| {
                format!(
                    "Cannot link {}. Check for an existing launcher",
                    target.display()
                )
            })?;
        }
        #[cfg(windows)]
        {
            ensure!(
                !target.is_symlink(),
                "Refusing to overwrite a linked launcher"
            );
            let tmp = tempfile::NamedTempFile::new_in(&bin)?;
            fs::copy(exe, tmp.path())?;
            tmp.persist(target)?;
        }
        Ok(bin)
    }
    pub fn versions(&self) -> PathBuf {
        self.root.join("versions")
    }
    pub fn downloads(&self) -> PathBuf {
        self.root.join("cache/downloads")
    }
    pub fn folder(&self, id: &str) -> PathBuf {
        self.templates.join(normalize(id).replace('-', "."))
    }
    pub fn global(&self) -> Result<Option<String>> {
        let Some(s) = optional(&self.root.join("config.toml"))? else {
            return Ok(None);
        };
        Ok(toml::from_str::<Config>(&s)?.default)
    }
    pub fn local(&self) -> Result<Option<String>> {
        for dir in self.cwd.ancestors() {
            if let Some(s) = optional(&dir.join(".godot-version"))? {
                let id = s.trim();
                validate(id)?;
                return Ok(Some(id.to_owned()));
            }
        }
        Ok(None)
    }
    pub fn set_global(&self, default: Option<String>) -> Result<()> {
        save(
            &self.root.join("config.toml"),
            toml::to_string(&Config { default })?,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        for (id, folder) in [
            ("4.4-stable", "4.4.stable"),
            ("4.4-mono", "4.4.stable.mono"),
            ("4.4.1-stable-mono", "4.4.1.stable.mono"),
            ("4.5-rc1", "4.5.rc1"),
        ] {
            assert_eq!(normalize(id).replace('-', "."), folder);
        }
        for bad in ["", "..", "/root", "a/b", "a\\b", "C:", "x."] {
            assert!(validate(bad).is_err())
        }
    }
}
