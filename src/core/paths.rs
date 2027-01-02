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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayoutChoice {
    #[default]
    Split,
    Stacked,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    Terminal,
    Nord,
    Light,
    #[serde(rename = "tokyo-night")]
    TokyoNight,
    Gruvbox,
    Dracula,
    #[serde(rename = "solarized-dark")]
    SolarizedDark,
    #[serde(rename = "solarized-light")]
    SolarizedLight,
}
impl ThemeChoice {
    pub const ALL: [Self; 8] = [
        Self::Terminal,
        Self::Nord,
        Self::Light,
        Self::TokyoNight,
        Self::Gruvbox,
        Self::Dracula,
        Self::SolarizedDark,
        Self::SolarizedLight,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Terminal => "Terminal",
            Self::Nord => "Nord",
            Self::Light => "Light",
            Self::TokyoNight => "Tokyo Night",
            Self::Gruvbox => "Gruvbox",
            Self::Dracula => "Dracula",
            Self::SolarizedDark => "Solarized Dark",
            Self::SolarizedLight => "Solarized Light",
        }
    }
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }
}

#[derive(Default, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    pub download_limit_kib: u32,
    pub discard_archives: bool,
    pub discovery: super::projects::Preferences,
    pub godot_command: Option<super::command::Installation>,
    pub versions_dir: Option<PathBuf>,
    pub cache_dir: Option<PathBuf>,
    pub templates_dir: Option<PathBuf>,
    pub channel: super::github::Channel,
    pub layout: LayoutChoice,
    pub theme: ThemeChoice,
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
#[derive(Debug)]
pub struct DirectoryField(pub usize);
impl std::fmt::Display for DirectoryField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Invalid {} directory",
            ["versions", "cache", "templates"][self.0]
        )
    }
}

fn validate_directory(path: &Path) -> Result<()> {
    ensure!(path.is_absolute(), "Use an absolute path or ~/");
    for parent in path.ancestors() {
        if parent.try_exists()? {
            ensure!(parent.is_dir(), "Expected a directory");
            break;
        }
    }
    Ok(())
}

pub fn free_space(path: &Path) -> Result<u64> {
    let dir = path
        .ancestors()
        .find(|p| p.is_dir())
        .context("Cannot find destination volume")?;
    #[cfg(unix)]
    {
        let stats = rustix::fs::statvfs(dir)?;
        Ok(stats.f_bavail * stats.f_frsize)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let path: Vec<_> = dir.as_os_str().encode_wide().chain([0]).collect();
        let mut free = 0;
        // SAFETY: path is NUL-terminated and the only requested output points to a live u64.
        if unsafe {
            GetDiskFreeSpaceExW(
                path.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(free)
    }
}

#[derive(Default)]
pub struct PinReferences {
    pub files: Vec<PathBuf>,
    pub incomplete: bool,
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
    pub fn display_path(&self, path: &Path) -> String {
        if let Some(home) = self.root.parent()
            && let Ok(relative) = path.strip_prefix(home)
        {
            return format!("~/{}", relative.display());
        }
        path.display().to_string()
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
    pub fn save_settings(&mut self, mut settings: Settings, enabled: bool) -> Result<()> {
        for (index, path) in [
            &settings.versions_dir,
            &settings.cache_dir,
            &settings.templates_dir,
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(path) = path {
                validate_directory(path).context(DirectoryField(index))?;
            }
        }
        let default = self.global()?;
        self.configure_command(enabled, |command| {
            settings.godot_command = command;
            self.write_config(&Config {
                default,
                settings: settings.clone(),
            })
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
    pub fn cache_size(&self) -> Result<u64> {
        self.archives()?
            .iter()
            .map(|p| Ok(p.metadata()?.len()))
            .sum()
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
        Ok(self.project_pin()?.map(|(_, id)| id))
    }
    pub fn project_pin(&self) -> Result<Option<(PathBuf, String)>> {
        for dir in self.cwd.ancestors() {
            if let Some(s) = optional(&dir.join(".godot-version"))? {
                let id = s.trim();
                validate(id)?;
                return Ok(Some((dir.to_owned(), id.to_owned())));
            }
        }
        Ok(None)
    }
    // Check inherited pins, including shadowed ones, and nested projects.
    // Skip directory symlinks and never claim the tree is clear after an I/O error.
    pub fn references(&self, id: &str, cancelled: impl Fn() -> bool) -> PinReferences {
        let mut refs = PinReferences::default();
        let mut check = |path: PathBuf| match optional(&path) {
            Ok(Some(raw)) if self.resolve_id(raw.trim()) == id => refs.files.push(path),
            Err(_) => refs.incomplete = true,
            _ => (),
        };
        for dir in self.cwd.ancestors().skip(1) {
            check(dir.join(".godot-version"));
        }
        let mut stack = vec![self.cwd.clone()];
        let mut unreadable = false;
        while let Some(dir) = stack.pop() {
            if cancelled() {
                break;
            }
            let Ok(entries) = dir.read_dir() else {
                unreadable = true;
                continue;
            };
            for entry in entries {
                if cancelled() {
                    break;
                }
                let Ok(entry) = entry else {
                    unreadable = true;
                    continue;
                };
                let Ok(kind) = entry.file_type() else {
                    unreadable = true;
                    continue;
                };
                if kind.is_dir() {
                    match super::projects::linked(&entry) {
                        Ok(false) => stack.push(entry.path()),
                        Err(_) => unreadable = true,
                        _ => (),
                    }
                } else if entry.file_name() == ".godot-version" {
                    if entry.path().is_file() {
                        check(entry.path());
                    } else {
                        unreadable = true;
                    }
                }
            }
        }
        refs.incomplete |= unreadable;
        refs
    }
    pub fn resolve_id(&self, raw: &str) -> String {
        if validate(raw).is_ok() && self.versions().join(raw).exists() {
            raw.to_owned()
        } else {
            normalize(raw)
        }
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
