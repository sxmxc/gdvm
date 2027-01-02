//! Read-only Godot discovery and GDVM's separate path registry.
use super::{
    paths::{Paths, save},
    version::Version,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub godot: bool,
    pub remember: bool,
    pub startup: bool,
    pub roots: Vec<PathBuf>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            godot: true,
            remember: true,
            startup: true,
            roots: vec![],
        }
    }
}

pub fn expand(paths: &Paths, text: &str) -> Result<PathBuf> {
    let text = text.trim();
    ensure!(!text.is_empty(), "Enter a path");
    let path = if let Some(rel) = text.strip_prefix("~/").or_else(|| text.strip_prefix("~\\")) {
        paths
            .root
            .parent()
            .context("Missing home directory")?
            .join(rel)
    } else {
        paths.cwd.join(text)
    };
    path.canonicalize()
        .with_context(|| format!("Cannot open {}", path.display()))
}

pub fn same(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        fn key(path: &Path) -> String {
            let s = path.to_string_lossy().replace('/', "\\").to_lowercase();
            if let Some(p) = s.strip_prefix(r"\\?\unc\") {
                format!(r"\\{p}")
            } else {
                s.trim_start_matches(r"\\?\").to_owned()
            }
        }
        key(a) == key(b)
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Registration {
    pub path: PathBuf,
    #[serde(default)]
    pub manual: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_launch: Option<i64>,
    #[serde(default)]
    godot: bool,
    #[serde(default)]
    roots: Vec<PathBuf>,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Registry {
    version: u32,
    #[serde(default)]
    pub projects: Vec<Registration>,
    #[serde(default)]
    pub excluded: Vec<PathBuf>,
}
impl Default for Registry {
    fn default() -> Self {
        Self {
            version: 1,
            projects: vec![],
            excluded: vec![],
        }
    }
}
impl Registry {
    pub fn load(paths: &Paths) -> Result<Self> {
        let file = paths.root.join("projects.toml");
        let contents = match fs::read_to_string(&file) {
            Err(e) if e.kind() == ErrorKind::NotFound && !file.is_symlink() => {
                return Ok(Self::default());
            }
            other => other?,
        };
        let registry: Self = toml::from_str(&contents)?;
        ensure!(
            registry.version == 1
                && registry.projects.iter().all(|p| p.path.is_absolute())
                && registry.excluded.iter().all(|p| p.is_absolute()),
            "Invalid or unsupported projects.toml"
        );
        Ok(registry)
    }
    pub fn save(&self, paths: &Paths) -> Result<()> {
        // A registry corrupted after startup must not be silently replaced.
        Self::load(paths)?;
        save(&paths.root.join("projects.toml"), toml::to_string(self)?)
    }
    pub fn excluded(&self, path: &Path) -> bool {
        self.excluded.iter().any(|p| same(p, path))
    }
    pub fn forget(&mut self, path: &Path) {
        self.projects.retain(|p| !same(&p.path, path));
        if !self.excluded(path) {
            self.excluded.push(path.to_owned())
        }
    }
    pub fn register(&mut self, path: &Path) {
        self.excluded.retain(|p| !same(p, path));
        self.add(path).manual = true;
    }
    fn add(&mut self, path: &Path) -> &mut Registration {
        if let Some(i) = self.projects.iter().position(|p| same(&p.path, path)) {
            return &mut self.projects[i];
        }
        self.projects.push(Registration {
            path: path.into(),
            ..Default::default()
        });
        self.projects.last_mut().unwrap()
    }
    pub fn retain_roots(&mut self, roots: &[PathBuf]) {
        self.projects.retain_mut(|p| {
            if p.roots.is_empty() {
                return true;
            }
            p.roots.retain(|r| roots.iter().any(|d| same(r, d)));
            p.manual || p.godot || !p.roots.is_empty()
        })
    }
}

// Parse only the string and string-array subset of Godot Variant text that
// we consume. Quotes protect delimiters and comments across physical lines.
fn strings(value: &str) -> Result<Vec<String>> {
    let mut out = vec![];
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '"' {
            continue;
        }
        let mut word = String::new();
        loop {
            match chars.next().context("Unterminated Godot string")? {
                '"' => break,
                '\\' => match chars.next().context("Incomplete escape")? {
                    'n' | 'r' | 't' => word.push(' '),
                    c @ ('u' | 'U') => {
                        let digits = chars
                            .by_ref()
                            .take(if c == 'u' { 4 } else { 6 })
                            .collect::<String>();
                        word.push(
                            char::from_u32(u32::from_str_radix(&digits, 16)?)
                                .context("Invalid Unicode escape")?,
                        )
                    }
                    c => word.push(c),
                },
                c if c.is_control() => word.push(' '),
                c => word.push(c),
            }
        }
        out.push(word)
    }
    Ok(out)
}
fn read_text(file: &Path) -> Result<String> {
    let mut text = String::new();
    ensure!(file.metadata()?.is_file(), "Expected a file");
    let input = fs::File::open(file).with_context(|| format!("Cannot read {}", file.display()))?;
    ensure!(input.metadata()?.is_file(), "Expected a file");
    input.take(16 * 1024 * 1024 + 1).read_to_string(&mut text)?;
    ensure!(
        text.len() <= 16 * 1024 * 1024,
        "Godot settings file too large"
    );
    Ok(text)
}

#[derive(Default, Clone)]
pub struct Metadata {
    pub name: String,
    pub hint: Option<String>,
    pub mono: bool,
    pub renderer: Option<String>,
}
impl Metadata {
    fn parse(text: &str) -> Result<Self> {
        let mut meta = Self::default();
        let mut section = String::new();
        let mut pending = String::new();
        let (mut quoted, mut escaped, mut depth) = (false, false, 0i32);
        for line in text.trim_start_matches('\u{feff}').lines() {
            for ch in line.chars() {
                if escaped {
                    escaped = false
                } else if quoted && ch == '\\' {
                    escaped = true
                } else if ch == '"' {
                    quoted = !quoted
                } else if !quoted {
                    match ch {
                        ';' | '#' => break,
                        '(' | '[' | '{' => depth += 1,
                        ')' | ']' | '}' => depth -= 1,
                        _ => (),
                    }
                }
                pending.push(ch)
            }
            pending.push(' ');
            if quoted || depth > 0 {
                continue;
            }
            ensure!(depth == 0, "Unbalanced project configuration");
            let item = std::mem::take(&mut pending);
            let item = item.trim();
            if item.is_empty() {
                continue;
            }
            if let Some(header) = item.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                section = header.trim().to_owned();
                continue;
            }
            let (key, value) = item
                .split_once('=')
                .context("Invalid project.godot entry")?;
            let value = value.trim();
            ensure!(!value.is_empty(), "Missing project setting value");
            match (section.as_str(), key.trim()) {
                ("application", "config/name") => {
                    meta.name = strings(value)?
                        .into_iter()
                        .next()
                        .context("Invalid project name")?
                }
                ("application", "config/features") => {
                    for feature in strings(value)? {
                        match feature.as_str() {
                            "C#" | ".NET" => meta.mono = true,
                            "Mobile" | "GL Compatibility" | "Forward Plus" => {
                                meta.renderer = Some(feature)
                            }
                            _ if Version::parse(&feature).is_some() => meta.hint = Some(feature),
                            _ => (),
                        }
                    }
                }
                ("rendering", "renderer/rendering_method") => {
                    meta.renderer = strings(value)?.into_iter().next()
                }
                _ => (),
            }
        }
        ensure!(!quoted && depth == 0, "Incomplete project.godot value");
        Ok(meta)
    }
    pub fn warning(&self, id: &str, custom: bool) -> Option<String> {
        if custom {
            return None;
        }
        let version = Version::parse(id)?;
        let mut notes = vec![];
        if let Some(hint) = &self.hint
            && Version::parse(hint).is_some_and(|v| v.series() != version.series())
        {
            notes.push(format!("Project declares Godot {hint}"))
        }
        if self.mono && !id.ends_with("-mono") {
            notes.push("Project requires .NET".into())
        }
        (!notes.is_empty()).then(|| notes.join(" · "))
    }
}

#[derive(Clone, Default)]
pub struct Project {
    pub path: PathBuf,
    pub meta: Metadata,
    pub error: Option<String>,
    pub missing: bool,
    pub pin: Option<(PathBuf, String)>,
    pub parent: Option<(PathBuf, String)>,
    pub parent_error: Option<String>,
}
impl Project {
    pub fn inspect(paths: &Paths, path: &Path) -> Self {
        let mut local = paths.clone();
        local.cwd = path.to_owned();
        let mut project = Self {
            path: path.into(),
            ..Default::default()
        };
        let file = path.join("project.godot");
        let result = (|| -> Result<()> {
            project.missing = true;
            ensure!(file.try_exists()?, "Missing project.godot");
            project.missing = false;
            let resolve = |p: &Paths| -> Result<_> {
                Ok(p.project_pin()?.map(|(dir, id)| (dir, p.resolve_id(&id))))
            };
            project.pin = resolve(&local)?;
            if project.owns_pin() && local.cwd.pop() {
                // A malformed shadowed parent does not invalidate the local pin.
                match resolve(&local) {
                    Ok(pin) => project.parent = pin,
                    Err(e) => project.parent_error = Some(format!("{e:#}")),
                }
            }
            project.meta = Metadata::parse(&read_text(&file)?)?;
            Ok(())
        })();
        project.error = result.err().map(|e| format!("{e:#}"));
        if project.meta.name.trim().is_empty() {
            project.meta.name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        }
        project
    }
    pub fn validate(paths: &Paths, text: &str) -> Result<Self> {
        let mut path = expand(paths, text)?;
        if path.is_file() && path.file_name().is_some_and(|s| s == "project.godot") {
            path.pop();
        }
        ensure!(path.is_dir(), "Choose a directory or project.godot");
        let project = Self::inspect(paths, &path);
        if let Some(e) = &project.error {
            anyhow::bail!("{e}")
        }
        Ok(project)
    }
    pub fn engine<'a>(&'a self, global: Option<&'a str>) -> Option<&'a str> {
        self.pin.as_ref().map(|(_, id)| id.as_str()).or(global)
    }
    pub fn owns_pin(&self) -> bool {
        self.pin
            .as_ref()
            .is_some_and(|(dir, _)| same(dir, &self.path))
    }
    pub fn source(&self, global: Option<&str>) -> &'static str {
        if self.owns_pin() {
            "Project pin"
        } else if self.pin.is_some() {
            "Inherited pin"
        } else if global.is_some() {
            "Global default"
        } else {
            "No engine"
        }
    }
}

fn registered(text: &str, legacy: bool) -> impl Iterator<Item = PathBuf> + '_ {
    text.lines().filter_map(move |line| {
        let line = line.trim();
        let value = if legacy {
            let (key, value) = line.split_once('=')?;
            key.trim_matches([' ', '"']).strip_prefix("projects/")?;
            strings(value).ok()?.into_iter().next()?
        } else {
            line.strip_prefix('[')?
                .strip_suffix(']')?
                .replace(r"\]", "]")
        };
        let path = PathBuf::from(value);
        path.is_absolute().then_some(path)
    })
}

pub fn godot_dirs(paths: &Paths, binaries: impl Iterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut dirs = vec![];
    if let Some(data) = paths.templates.parent() {
        dirs.push(data.to_owned())
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(config) = dirs::config_dir() {
            dirs.push(config.join("godot"))
        }
        if let Some(home) = paths.root.parent() {
            for part in ["config", "data"] {
                dirs.push(
                    home.join(".var/app/org.godotengine.Godot")
                        .join(part)
                        .join("godot"),
                )
            }
        }
    }
    for bin in binaries {
        if let Some(parent) = bin.parent() {
            dirs.push(parent.join("editor_data"));
            #[cfg(target_os = "macos")]
            if parent.ends_with("Contents/MacOS")
                && let Some(outside) = parent.ancestors().nth(3)
            {
                dirs.push(outside.join("editor_data"))
            }
        }
    }
    dirs.sort();
    dirs.dedup();
    dirs
}

pub struct Scan {
    pub registry: Registry,
    pub projects: Vec<Project>,
    pub incomplete: bool,
}
pub(super) fn linked(entry: &fs::DirEntry) -> std::io::Result<bool> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if entry.metadata()?.file_attributes() & 0x400 != 0 {
            return Ok(true);
        }
    }
    Ok(entry.file_type()?.is_symlink())
}
impl Scan {
    pub fn run(
        paths: &Paths,
        mut registry: Registry,
        dirs: Vec<PathBuf>,
        roots: bool,
        cancel: &AtomicBool,
    ) -> Self {
        let prefs = &paths.settings.discovery;
        let mut incomplete = false;
        registry.retain_roots(&prefs.roots);
        let stop = || cancel.load(Ordering::Relaxed);
        // A drive may have returned since the last scan. Merge aliases only
        // when they resolve to the same location, never by display name.
        for record in std::mem::take(&mut registry.projects) {
            if stop() {
                break;
            }
            let path = record.path.canonicalize().unwrap_or(record.path);
            if registry.excluded(&path) {
                continue;
            }
            let existing = registry.add(&path);
            existing.last_launch = existing.last_launch.max(record.last_launch);
            existing.manual |= record.manual;
            existing.godot |= record.godot;
            for root in record.roots {
                if !existing.roots.contains(&root) {
                    existing.roots.push(root)
                }
            }
        }
        if prefs.godot {
            for dir in dirs {
                if stop() {
                    break;
                }
                let files = match dir.read_dir() {
                    Ok(files) => files,
                    Err(e) => {
                        incomplete |= e.kind() != ErrorKind::NotFound;
                        continue;
                    }
                };
                for entry in files.flatten() {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    let legacy = name.starts_with("editor_settings") && name.ends_with(".tres");
                    if !legacy && name != "projects.cfg" {
                        continue;
                    }
                    match read_text(&entry.path()) {
                        Ok(text) => {
                            for path in registered(&text, legacy) {
                                if stop() {
                                    break;
                                }
                                let path = path.canonicalize().unwrap_or(path);
                                if !registry.excluded(&path) {
                                    registry.add(&path).godot = true
                                }
                            }
                        }
                        Err(_) => incomplete = true,
                    }
                }
            }
        }
        if roots {
            let mut visited = HashSet::new();
            let roots: Vec<_> = prefs
                .roots
                .iter()
                .filter_map(|r| {
                    if !r.is_absolute() {
                        incomplete = true;
                        return None;
                    }
                    match r.canonicalize() {
                        Ok(dir) => Some((r.clone(), dir)),
                        Err(_) => {
                            incomplete = true;
                            None
                        }
                    }
                })
                .collect();
            let mut stack: Vec<_> = roots.iter().map(|(_, dir)| dir.clone()).collect();
            while let Some(dir) = stack.pop() {
                if stop() {
                    break;
                }
                let Ok(dir) = dir.canonicalize() else {
                    incomplete = true;
                    continue;
                };
                if !visited.insert(dir.clone()) {
                    continue;
                }
                match dir.join("project.godot").try_exists() {
                    Ok(true) => {
                        if !registry.excluded(&dir) {
                            let p = registry.add(&dir);
                            for (root, canonical) in &roots {
                                if dir.starts_with(canonical) && !p.roots.contains(root) {
                                    p.roots.push(root.clone())
                                }
                            }
                        }
                        continue;
                    }
                    Err(_) => {
                        incomplete = true;
                        continue;
                    }
                    _ => (),
                }
                let Ok(entries) = dir.read_dir() else {
                    incomplete = true;
                    continue;
                };
                for item in entries {
                    if stop() {
                        break;
                    }
                    let Ok(entry) = item else {
                        incomplete = true;
                        continue;
                    };
                    if matches!(
                        entry.file_name().to_str(),
                        Some(
                            ".godot"
                                | ".git"
                                | ".mono"
                                | ".import"
                                | "node_modules"
                                | "addons"
                                | "target"
                        )
                    ) {
                        continue;
                    }
                    match linked(&entry).and_then(|link| Ok(!link && entry.file_type()?.is_dir())) {
                        Ok(true) => stack.push(entry.path()),
                        Err(_) => incomplete = true,
                        _ => (),
                    }
                }
            }
        }
        let mut projects = vec![];
        for p in &registry.projects {
            if stop() {
                break;
            }
            let project = Project::inspect(paths, &p.path);
            incomplete |= project.error.is_some();
            projects.push(project)
        }
        if !stop()
            && let Some(cwd) = paths.nearest_project().and_then(|p| p.canonicalize().ok())
            && !registry.excluded(&cwd)
            && !projects.iter().any(|p| same(&p.path, &cwd))
        {
            projects.push(Project::inspect(paths, &cwd));
        }
        Self {
            registry,
            projects,
            incomplete,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Result<(tempfile::TempDir, Paths)> {
        let tmp = tempfile::tempdir_in("target")?;
        let home = tmp.path().canonicalize()?;
        let paths = Paths {
            root: home.join(".gdvm"),
            cwd: home.join("cwd"),
            templates: home.join("godot/templates"),
            settings: Default::default(),
        };
        fs::create_dir(&paths.cwd)?;
        Ok((tmp, paths))
    }
    fn create(path: &Path) -> Result<()> {
        fs::create_dir_all(path)?;
        fs::write(
            path.join("project.godot"),
            r#"
; Godot serialized Variant values
config_version=5
[application]
config/name="Café \"Runner\" ; \u2605" ; comment
config/features=PackedStringArray(
    "4.5", "C#",
    "Mobile")
[rendering]
renderer/rendering_method="mobile"
"#,
        )?;
        Ok(())
    }
    #[test]
    fn variants_and_compatibility() -> Result<()> {
        let (_tmp, paths) = fixture()?;
        create(&paths.cwd)?;
        let a = Project::validate(&paths, ".")?;
        let b = Project::validate(&paths, "project.godot")?;
        assert_eq!(a.path, b.path);
        assert_eq!(a.meta.name, "Café \"Runner\" ; ★");
        assert_eq!(a.meta.renderer.as_deref(), Some("mobile"));
        assert!(a.meta.warning("4.5.2-stable-mono", false).is_none());
        for id in ["3.6-stable-mono", "4.6-beta1-mono", "4.5-stable"] {
            assert!(a.meta.warning(id, false).is_some())
        }
        assert!(a.meta.warning("4.5-stable", true).is_none());
        assert!(
            Metadata::parse("[application]")?
                .warning("4.6", false)
                .is_none()
        );
        assert!(Metadata::parse("[application]\nconfig/name=\"unfinished").is_err());
        assert!(Metadata::parse("bogus").is_err());
        Ok(())
    }
    #[test]
    fn registries_are_read_only_and_deduplicated() -> Result<()> {
        let (_tmp, paths) = fixture()?;
        let dir = paths.templates.parent().unwrap();
        fs::create_dir(dir)?;
        let project = paths.root.join("A project Ω");
        let other = paths.root.join("duplicate name");
        create(&project)?;
        create(&other)?;
        let cfg = dir.join("projects.cfg");
        let data = format!(
            "bad\n[relative]\n[{}]\nfavorite=true\n[unterminated",
            project.display()
        );
        fs::write(&cfg, &data)?;
        let legacy = dir.join("editor_settings-3.tres");
        let settings = format!(
            "[resource]\nprojects/first = {:?}\nprojects/second = {:?}\nfavorite_projects/other = true\nprojects/bad = \"oops",
            project, other
        );
        fs::write(&legacy, &settings)?;
        let scan = Scan::run(
            &paths,
            Registry::default(),
            vec![dir.into(), dir.join("absent")],
            false,
            &AtomicBool::default(),
        );
        assert_eq!(scan.projects.len(), 2);
        assert_eq!(scan.projects[0].meta.name, scan.projects[1].meta.name);
        assert_eq!(fs::read_to_string(cfg)?, data);
        assert_eq!(fs::read_to_string(legacy)?, settings);
        assert!(!project.join(".godot-version").exists());
        assert!(scan.registry.projects.iter().all(|p| p.godot && !p.manual));
        assert!(
            godot_dirs(&paths, [dir.join("bin/godot")].into_iter())
                .contains(&dir.join("bin/editor_data"))
        );
        Ok(())
    }
    #[test]
    fn scan_boundaries_sources_and_disconnected_drive() -> Result<()> {
        let (_tmp, mut paths) = fixture()?;
        let root = paths.root.join("Games");
        let sub = root.join("subset");
        let game = sub.join("First");
        let nested = game.join("embedded demo");
        let other = paths.root.join("Jams/Second");
        create(&game)?;
        create(&nested)?;
        create(&other)?;
        for name in [".godot", ".git", "node_modules", "addons"] {
            create(&root.join(name).join("bad"))?
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, root.join("loop"))?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(&nested, root.join("link"))?;
        paths.settings.discovery.roots = vec![
            root.clone(),
            sub.clone(),
            paths.root.join("Jams"),
            paths.root.join("offline"),
            game.join("project.godot"),
        ];
        let scan = |paths: &Paths, reg| Scan::run(paths, reg, vec![], true, &AtomicBool::default());
        let mut first = scan(&paths, Registry::default());
        assert!(first.incomplete);
        assert_eq!(first.projects.len(), 2);
        assert_eq!(first.registry.add(&game).roots.len(), 2);
        first.registry.register(&nested);
        first.registry.register(&other);
        first.registry.save(&paths)?;
        paths.settings.discovery.roots = vec![sub];
        let mut next = scan(&paths, Registry::load(&paths)?);
        assert_eq!(next.projects.len(), 3);
        next.registry.forget(&game);
        next.registry.save(&paths)?;
        assert_eq!(scan(&paths, Registry::load(&paths)?).projects.len(), 2);
        next.registry.register(&game);
        assert!(!next.registry.excluded(&game));
        fs::rename(&game, root.join("moved"))?;
        let missing = scan(&paths, next.registry);
        assert_eq!(missing.projects.iter().filter(|p| p.missing).count(), 2);
        let mut reg = missing.registry;
        reg.retain_roots(&[]);
        assert_eq!(reg.projects.len(), 3);
        let mut root_only = Registry::default();
        root_only.add(&game).roots.push(root);
        root_only.retain_roots(&[]);
        assert!(root_only.projects.is_empty());
        Ok(())
    }
    #[test]
    fn invalid_or_missing_project_does_not_mask_valid_neighbors() -> Result<()> {
        let (_tmp, mut paths) = fixture()?;
        let good = paths.root.join("good");
        create(&good)?;
        let bad = paths.root.join("bad");
        create(&bad)?;
        fs::write(bad.join("project.godot"), [255])?;
        paths.settings.discovery.roots.push(paths.root.clone());
        assert!(Project::validate(&paths, bad.to_str().unwrap()).is_err());
        assert!(Project::validate(&paths, ".").is_err());
        let scan = Scan::run(
            &paths,
            Registry::default(),
            vec![],
            true,
            &AtomicBool::default(),
        );
        assert!(scan.incomplete);
        assert_eq!(scan.projects.len(), 2);
        assert_eq!(
            scan.projects.iter().filter(|p| p.error.is_none()).count(),
            1
        );
        fs::write(paths.root.join("projects.toml"), "version=42")?;
        assert!(Registry::load(&paths).is_err());
        assert!(scan.registry.save(&paths).is_err());
        assert_eq!(
            fs::read_to_string(paths.root.join("projects.toml"))?,
            "version=42"
        );
        Ok(())
    }
    #[test]
    fn nested_session_uses_project_root_then_parent_then_global() -> Result<()> {
        let (_tmp, mut paths) = fixture()?;
        let root = paths.cwd.join("game");
        create(&root)?;
        let parent = paths.cwd.join(".godot-version");
        let pin = root.join(".godot-version");
        paths.cwd = root.join("levels");
        fs::create_dir(&paths.cwd)?;
        let inspect = || Project::inspect(&paths, paths.nearest_project().unwrap());
        assert_eq!(inspect().engine(None), None);
        assert_eq!(inspect().engine(Some("studio")), Some("studio"));
        fs::write(&parent, "4.4-mono")?;
        assert_eq!(inspect().source(None), "Inherited pin");
        assert_eq!(inspect().engine(Some("other")), Some("4.4-stable-mono"));
        fs::write(&pin, "nightly")?;
        assert!(inspect().owns_pin());
        assert_eq!(inspect().engine(None), Some("nightly"));
        assert_eq!(inspect().parent.unwrap().1, "4.4-stable-mono");
        fs::write(&pin, "invalid pin")?;
        assert!(inspect().error.is_some());
        Ok(())
    }
    #[cfg(windows)]
    #[test]
    fn windows_aliases() {
        assert!(same(
            Path::new(r"C:\Games\House"),
            Path::new(r"\\?\c:\games\HOUSE")
        ));
        assert!(same(
            Path::new(r"\\Server\share\Game"),
            Path::new(r"\\?\UNC\server\Share\game")
        ));
    }
}
