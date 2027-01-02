//! Inventory is a preview. Recheck ownership and contents before cleanup.
use super::{
    Build, github,
    paths::{self, Paths},
    projects, verifier,
    version::Version,
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Editor,
    Templates,
    Zip,
    Tpz,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Editor => "Editor",
            Self::Templates => "Templates",
            Self::Zip => "Editor ZIP",
            Self::Tpz => "Template TPZ",
        }
    }
    pub fn key(self) -> char {
        match self {
            Self::Editor => 'e',
            Self::Templates => 't',
            Self::Zip => 'z',
            Self::Tpz => 'p',
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Part {
    pub id: String,
    pub kind: Kind,
    pub path: PathBuf,
    pub bytes: Option<u64>,
    pub orphan: bool,
    pub protected: bool,
    digest: Option<String>,
}
#[derive(Default)]
pub struct Inventory {
    pub parts: Vec<Part>,
    pub sizes: HashMap<String, u64>,
    pub incomplete: bool,
}

fn measure(path: &Path) -> Result<u64> {
    let meta = path.symlink_metadata()?;
    if meta.is_file() {
        return Ok(meta.len());
    }
    ensure!(meta.is_dir(), "Unexpected link or special file");
    let mut bytes = 0;
    for entry in path.read_dir()? {
        let entry = entry?;
        ensure!(!projects::linked(&entry)?, "Linked path");
        bytes += measure(&entry.path())?;
    }
    Ok(bytes)
}

fn retained(paths: &Paths, id: &str) -> PathBuf {
    paths
        .versions()
        .join(".retained")
        .join(format!("{id}.json"))
}

// Keep proof outside the editor directory when templates survive removal.
pub(super) fn remember(paths: &Paths, build: &Build) -> Result<()> {
    if !build.custom && build.template_receipt.is_some() && build.templates.try_exists()? {
        let file = retained(paths, &build.id);
        ensure!(
            !file.parent().unwrap().is_symlink(),
            "Linked receipt directory"
        );
        paths::save(&file, serde_json::to_vec(build)?)?;
    }
    Ok(())
}

fn template_id(name: &str) -> Option<String> {
    let base = name.strip_suffix(".mono").unwrap_or(name);
    let (v, stage) = base.rsplit_once('.')?;
    let id = format!("{v}-{stage}{}", if name == base { "" } else { "-mono" });
    Version::parse(&id)?;
    Some(id)
}

fn archive_id(name: &str) -> Option<String> {
    let (tag, suffix) = name.strip_prefix("Godot_v")?.split_once('_')?;
    let id = format!(
        "{tag}{}",
        if suffix.starts_with("mono_") {
            "-mono"
        } else {
            ""
        }
    );
    Version::parse(&id)?;
    (github::filename(&id, name.ends_with(".tpz")).ok()? == name).then_some(id)
}

impl Inventory {
    pub fn archives(&self) -> Vec<Part> {
        self.parts
            .iter()
            .filter(|p| matches!(p.kind, Kind::Zip | Kind::Tpz) && !p.protected)
            .cloned()
            .collect()
    }
    pub fn scan(paths: &Paths) -> Result<Self> {
        let entries = paths.list()?;
        let mut inv = Self::default();

        let mut shared = HashSet::new();
        let mut templates = HashMap::new();
        let mut receipts = HashMap::new();
        let mut installed = HashSet::new();
        let mut protected_paths = Vec::new();
        let unknown = entries.iter().any(|e| e.build.is_none());
        inv.incomplete = unknown;
        for entry in entries {
            let Some(b) = entry.build else { continue };
            installed.insert(b.id.clone());
            if b.custom {
                protected_paths.extend([b.binary, b.templates]);
                continue;
            }
            let path = paths.versions().join(&b.id);
            let bytes = measure(&path).ok();
            inv.parts.push(Part {
                id: b.id.clone(),
                kind: Kind::Editor,
                path,
                bytes,
                orphan: false,
                protected: false,
                digest: Some(b.engine.installed.clone()),
            });
            if b.templates.exists() {
                if templates
                    .insert(b.templates.clone(), b.id.clone())
                    .is_some()
                {
                    shared.insert(b.templates.clone());
                }
                if b.template_receipt.is_none() {
                    protected_paths.push(b.templates.clone());
                }
            }
            receipts.insert(b.id.clone(), b);
        }
        let root = paths.template_root();
        if root.try_exists()? {
            for entry in root.read_dir()? {
                let entry = entry?;
                if !entry.file_type()?.is_dir() || projects::linked(&entry)? {
                    continue;
                }
                let Some(id) = template_id(&entry.file_name().to_string_lossy()) else {
                    continue;
                };
                templates.entry(entry.path()).or_insert(id);
            }
        }
        for (path, id) in templates {
            let adopted = receipts.get(&id);
            let orphan = adopted.is_none_or(|b| b.templates != path);
            let retained: Option<Build> = if orphan
                && !installed.contains(&id)
                && !paths.versions().join(".retained").is_symlink()
            {
                fs::read(retained(paths, &id))
                    .ok()
                    .and_then(|data| serde_json::from_slice(&data).ok())
            } else {
                None
            };
            let digest = retained
                .as_ref()
                .or(adopted)
                .filter(|b| {
                    !b.custom && b.id == id && b.templates == path && paths.folder(&id) == path
                })
                .and_then(|b| b.template_receipt.as_ref())
                .filter(|r| r.archive == github::filename(&id, true).ok())
                .map(|r| r.installed.clone());
            let protected =
                unknown || root.is_symlink() || shared.contains(&path) || digest.is_none();
            inv.parts.push(Part {
                id,
                kind: Kind::Templates,
                bytes: measure(&path).ok(),
                path,
                orphan,
                protected,
                digest,
            });
        }
        for path in paths.archives()? {
            let name = path.file_name().unwrap().to_string_lossy();
            let Some(id) = archive_id(&name) else {
                continue;
            };
            let tag = id.strip_suffix("-mono").unwrap_or(&id);
            let tpl = name.ends_with(".tpz");
            let digest = receipts
                .get(&id)
                .and_then(|b| {
                    if tpl {
                        b.template_receipt.as_ref()
                    } else {
                        Some(&b.engine)
                    }
                })
                .filter(|r| r.archive.as_deref() == Some(&name) && r.sha512.len() == 128)
                .map(|r| r.sha512.clone())
                .or_else(|| {
                    fs::read_to_string(paths.cache().join(format!("{tag}-SHA512-SUMS.txt")))
                        .ok()
                        .and_then(|s| verifier::checksum(&s, &name).ok())
                });
            inv.parts.push(Part {
                orphan: !installed.contains(&id),
                id,
                kind: if tpl { Kind::Tpz } else { Kind::Zip },
                bytes: measure(&path).ok(),
                path,
                protected: unknown || digest.is_none(),
                digest,
            });
        }
        inv.parts.sort_by(|a, b| {
            super::version::compare(&a.id, &b.id, true)
                .then((a.kind as u8).cmp(&(b.kind as u8)))
                .then(a.path.cmp(&b.path))
        });
        let protected_paths: Vec<_> = protected_paths
            .iter()
            .filter_map(|p| p.canonicalize().ok())
            .collect();
        // Configurable roots can overlap. Count the outer path once and
        // protect both sides, including aliases through a parent directory.
        let mut canonical: Vec<_> = inv
            .parts
            .iter_mut()
            .enumerate()
            .filter_map(|(i, part)| match part.path.canonicalize() {
                Ok(path) => Some((path, i)),
                Err(_) => {
                    part.bytes = None;
                    None
                }
            })
            .collect();
        canonical.sort();
        let mut parent: Option<(PathBuf, usize)> = None;
        for (path, i) in canonical {
            if protected_paths
                .iter()
                .any(|p| path.starts_with(p) || p.starts_with(&path))
            {
                inv.parts[i].protected = true;
            }
            if let Some((outer, first)) = &parent
                && path.starts_with(outer)
            {
                inv.parts[*first].protected = true;
                inv.parts[i].bytes = None;
            } else {
                parent = Some((path, i));
            }
        }
        let mut missing = HashSet::new();
        for part in &mut inv.parts {
            if let Some(bytes) = part.bytes {
                *inv.sizes.entry(part.id.clone()).or_default() += bytes;
            } else {
                inv.incomplete = true;
                part.protected = true;
                missing.insert(part.id.clone());
            }
        }
        inv.sizes.retain(|id, _| !missing.contains(id));
        Ok(inv)
    }
}

pub fn cleanup(paths: &Paths, parts: &[Part]) -> Result<u64> {
    let fresh = Inventory::scan(paths)?;
    for part in parts {
        ensure!(
            !part.protected && fresh.parts.contains(part),
            "Storage changed. Review cleanup again."
        );
        match part.kind {
            Kind::Editor => {
                let b = paths.removable(&part.id)?;
                ensure!(!b.custom, "Editor registration changed");
                let engine = part.path.join("engine");
                if engine.try_exists()? {
                    ensure!(
                        verifier::tree(&engine)? == b.engine.installed,
                        "Editor files changed. Move modified files aside before removal"
                    );
                }
            }
            Kind::Templates => ensure!(
                Some(verifier::tree(&part.path)?) == part.digest,
                "Modified templates left in place"
            ),
            _ => ensure!(
                Some(verifier::file(&part.path)?) == part.digest,
                "Modified archive left in place"
            ),
        }
    }
    let mut freed = 0;
    for part in parts {
        // Measure immediately before removal, since deleting templates
        // first can shrink the editor manifest within the same request.
        let bytes = measure(&part.path)?;
        match part.kind {
            Kind::Editor => paths.remove(&part.id)?,
            Kind::Templates => {
                if part.orphan {
                    fs::remove_dir_all(&part.path)?;
                    let _ = fs::remove_file(retained(paths, &part.id));
                } else {
                    let mut b = paths.manifest(&part.id)?;
                    ensure!(
                        b.templates == part.path && !b.custom,
                        "Template registration changed"
                    );
                    let staging =
                        tempfile::tempdir_in(part.path.parent().context("Missing template root")?)?;
                    let moved = staging.path().join("templates");
                    fs::rename(&part.path, &moved)?;
                    b.template_receipt = None;
                    b.template_files = None;
                    if let Err(e) = b.write(&paths.versions().join(&part.id)) {
                        let backup = staging.keep();
                        fs::rename(&moved, &part.path).with_context(|| {
                            format!("Restore templates from {}", backup.display())
                        })?;
                        let _ = fs::remove_dir(backup);
                        return Err(e);
                    }
                    staging.close()?;
                }
            }
            _ => fs::remove_file(&part.path)?,
        }
        freed += bytes;
    }
    Ok(freed)
}

pub fn discard_archive(paths: &Paths, b: &Build, templates: bool) -> Result<()> {
    let name = github::filename(&b.id, templates)?;
    let receipt = if templates {
        b.template_receipt.as_ref()
    } else {
        Some(&b.engine)
    }
    .context("Missing receipt")?;
    ensure!(
        !b.custom && receipt.archive.as_ref() == Some(&name),
        "Unknown archive"
    );
    let file = paths.downloads().join(name);
    if !file.try_exists()? {
        return Ok(());
    }
    let archives = Inventory::scan(paths)?.archives();
    ensure!(
        archives.iter().any(|p| p.path == file) && verifier::file(&file)? == receipt.sha512,
        "Archive changed"
    );
    fs::remove_file(file)?;
    Ok(())
}
