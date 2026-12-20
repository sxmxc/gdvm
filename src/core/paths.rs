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
    pub settings: Settings,
}
#[derive(Default, Deserialize, Serialize)]
struct Config {
    default: Option<String>,
    #[serde(flatten)]
    settings: Settings,
}
#[derive(Default, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    pub versions_dir: Option<PathBuf>,
    pub cache_dir: Option<PathBuf>,
    pub templates_dir: Option<PathBuf>,
    pub include_prereleases: bool,
    pub github_token: Option<String>,
}

fn config(root: &Path) -> Result<Config> {
    match optional(&root.join("config.toml"))? {
        Some(s) => toml::from_str(&s)
            .map_err(|_| anyhow::anyhow!("Invalid config.toml in {}", root.display())),
        None => Ok(Config::default()),
    }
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
            settings: config(&root)?.settings,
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
            ensure!(
                !target.exists() || target.is_symlink(),
                "A regular file already exists at {}",
                target.display()
            );
            let stage = tempfile::tempdir_in(&bin)?;
            let link = stage.path().join("godot");
            std::os::unix::fs::symlink(&exe, &link)?;
            fs::rename(link, target)?;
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
        self.settings
            .versions_dir
            .clone()
            .unwrap_or_else(|| self.root.join("versions"))
    }
    pub fn cache(&self) -> PathBuf {
        self.settings
            .cache_dir
            .clone()
            .unwrap_or_else(|| self.root.join("cache"))
    }
    pub fn template_root(&self) -> &Path {
        self.settings
            .templates_dir
            .as_deref()
            .unwrap_or(&self.templates)
    }
    pub fn shim_status(&self) -> String {
        let exe = if cfg!(windows) { "godot.exe" } else { "godot" };
        let bin = self.root.join("bin");
        let shim = bin.join(exe);
        let mut status = if shim.is_file() {
            "Installed"
        } else {
            "Missing"
        };
        #[cfg(unix)]
        if shim.is_file()
            && shim.canonicalize().ok()
                != std::env::current_exe().and_then(|p| p.canonicalize()).ok()
        {
            status = "Needs repair"
        }
        let dirs = std::env::var_os("PATH").unwrap_or_default();
        let on_path = std::env::split_paths(&dirs).any(|d| d == bin);
        let first = std::env::split_paths(&dirs).find(|d| d.join(exe).is_file());
        let path = if !on_path {
            "off PATH"
        } else if first.is_some_and(|d| d != bin) {
            "shadowed on PATH"
        } else {
            "on PATH"
        };
        format!("{status} · {path}")
    }

    pub fn save_settings(&mut self, settings: Settings) -> Result<()> {
        for path in [
            &settings.versions_dir,
            &settings.cache_dir,
            &settings.templates_dir,
        ]
        .into_iter()
        .flatten()
        {
            ensure!(
                path.is_absolute(),
                "Enter absolute paths or use ~/ for your home"
            );
            ensure!(
                !path.try_exists()? || path.is_dir(),
                "Expected a directory at {}",
                path.display()
            );
        }
        self.write_config(&Config {
            default: self.global()?,
            settings: settings.clone(),
        })?;
        self.settings = settings;
        Ok(())
    }

    // The cache root is configurable. Never recursively delete a user-chosen directory.
    pub fn archives(&self) -> Result<Vec<PathBuf>> {
        let dir = self.downloads();
        if !dir.try_exists()? {
            return Ok(Vec::new());
        }
        ensure!(!dir.is_symlink(), "Refusing a linked downloads directory");
        let mut files = vec![];
        for entry in dir.read_dir()? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if entry.file_type()?.is_file()
                && name.starts_with("Godot_v")
                && (name.ends_with(".zip") || name.ends_with(".tpz"))
            {
                files.push(entry.path());
            }
        }
        Ok(files)
    }
    pub fn clear_downloads(&self) -> Result<()> {
        for path in self.archives()? {
            fs::remove_file(path)?;
        }
        Ok(())
    }
    pub fn downloads(&self) -> PathBuf {
        self.cache().join("downloads")
    }
    pub fn folder(&self, id: &str) -> PathBuf {
        self.template_root().join(normalize(id).replace('-', "."))
    }
    pub fn global(&self) -> Result<Option<String>> {
        Ok(config(&self.root)?.default)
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
        let mut cfg = config(&self.root)?;
        cfg.default = default;
        self.write_config(&cfg)
    }
    fn write_config(&self, cfg: &Config) -> Result<()> {
        save(&self.root.join("config.toml"), toml::to_string(cfg)?)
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
