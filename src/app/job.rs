use crate::core::{
    github,
    installer::{self, Progress},
    launch::Mode,
    paths::{Paths, PinReferences, free_space},
    projects::{Project, expand},
    verifier,
};
use anyhow::{Context, Result};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::mpsc::Sender;

#[derive(Clone)]
pub(super) enum Job {
    Refresh,
    Storage,
    Lookup(String),
    Releases(github::Channel, bool),
    Preview {
        id: String,
        templates: bool,
        cancel: installer::Cancel,
    },
    InspectRemoval {
        id: String,
        cancelled: Arc<AtomicBool>,
        known: Vec<PathBuf>,
        incomplete: bool,
    },
    Unpin,
    Clear(Vec<crate::core::storage::Part>),
    Launch(String),
    InspectProject(String),
    InspectRoot(String),
    OpenProject {
        project: Box<Project>,
        id: String,
        mode: Mode,
    },
    ProjectPin {
        project: Box<Project>,
        id: Option<String>,
    },
    Directory {
        path: PathBuf,
        project: bool,
    },
    Folder(crate::core::desktop::Desktop, PathBuf),
    Browser(String),
    UpdateDefault {
        id: String,
        previous: Option<String>,
    },
    Select {
        id: String,
        local: bool,
    },
    Register {
        id: String,
        binary: PathBuf,
        templates: Option<PathBuf>,
    },
    Verify(String),
    Remove(String, Vec<crate::core::storage::Part>),
}

pub(super) enum Outcome {
    Storage(crate::core::storage::Inventory),
    Releases(github::Catalog),
    Preview(Box<Preview>),
    Project(Box<Project>),
    Root(PathBuf),
    OpenedFolder,
    Removal {
        global: Option<String>,
        references: PinReferences,
        affected: Vec<Project>,
        inventory: crate::core::storage::Inventory,
    },
    Pin(github::PinState),
    Changed(Box<Library>),
    Spawned(crate::core::launch::Editor),
}

pub(super) struct Library {
    pub builds: Vec<crate::core::library::Entry>,
    pub global: Option<String>,
    pub current_project: Option<PathBuf>,
    pub pin: Result<Option<(PathBuf, String)>>,
    pub local: Option<String>,
    pub state: github::PinState,
    pub cache: Result<u64>,
    pub freed: Option<u64>,
}
impl Library {
    pub fn read(paths: &Paths) -> Result<Self> {
        let builds = paths.list()?;
        let global = paths.global()?.map(|id| paths.resolve_id(&id));
        let pin = paths.project_pin();
        let local = pin
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .map(|(_, id)| paths.resolve_id(id));
        let state = local
            .as_deref()
            .filter(|id| !builds.iter().any(|b| b.id == *id))
            .map_or(github::PinState::Unknown, |id| {
                github::cached_pin(paths, id)
            });
        Ok(Self {
            builds,
            global,
            current_project: paths.nearest_project().and_then(|p| p.canonicalize().ok()),
            pin,
            local,
            state,
            cache: paths.cache_size(),
            freed: None,
        })
    }
}

pub struct Archive {
    pub bytes: Option<u64>,
    pub cached: bool,
    pub free: Option<u64>,
}
pub struct Preview {
    pub id: String,
    pub templates: bool,
    pub cache_free: u64,
    pub template_target: PathBuf,
    pub editor: Option<Archive>,
    pub export: Option<Archive>,
}

impl Preview {
    fn inspect(
        paths: &Paths,
        id: String,
        templates: bool,
        release: github::Release,
        sums: Option<String>,
        cancel: installer::Cancel,
    ) -> Result<Self> {
        cancel.check()?;
        let template_target = if templates {
            paths.load(&id)?.templates
        } else {
            paths.folder(&id)
        };
        let inspect = |tpl: bool, target: PathBuf| -> Result<Archive> {
            let name = github::filename(&id, tpl)?;
            let asset = release.metadata(&name)?;
            let file = paths.downloads().join(&name);
            let cached = file.is_file()
                && sums
                    .as_ref()
                    .and_then(|s| verifier::checksum(s, &name).ok())
                    .is_some_and(|expected| {
                        verifier::hash_checked(&file, &mut |_, _, _| {}, || cancel.check())
                            .is_ok_and(|actual| actual == expected)
                    });
            Ok(Archive {
                bytes: asset.size,
                cached,
                free: free_space(&target).ok(),
            })
        };
        let editor = if templates {
            None
        } else {
            Some(inspect(false, paths.versions().join(&id))?)
        };
        let export = inspect(true, template_target.clone());
        let export = if templates {
            Some(export?)
        } else {
            export.ok()
        };
        cancel.check()?;
        Ok(Self {
            id,
            templates,
            cache_free: free_space(&paths.downloads())?,
            editor,
            export,
            template_target,
        })
    }
}

impl Job {
    pub fn label(&self) -> String {
        match self {
            Self::Refresh => "Refresh installations".into(),
            Self::Storage => "Measure storage".into(),
            Self::Lookup(id) => format!("Look up {id} on GitHub"),
            Self::Preview { id, .. } => format!("Check archive for {id}"),
            Self::InspectRemoval { .. } => "Check project pins".into(),
            Self::Unpin => "Unpin this folder".into(),
            Self::Releases(..) => "Fetch GitHub releases".into(),
            Self::Clear(_) => "Clear download cache".into(),
            Self::Launch(id) => format!("Launch {id}"),
            Self::InspectProject(_) => "Check project".into(),
            Self::InspectRoot(_) => "Check directory".into(),
            Self::Browser(_) => "Open release in browser".into(),
            Self::Directory { project, .. } => if *project {
                "Set working directory"
            } else {
                "Restore startup directory"
            }
            .into(),
            Self::Folder(desktop, _) => format!("Open in {}", desktop.label()),
            Self::OpenProject {
                id,
                project,
                mode: Mode::Game,
            } => format!("Run {} with {id}", project.meta.name),
            Self::OpenProject { id, project, .. } => {
                format!("Launch {} with {id}", project.meta.name)
            }
            Self::ProjectPin { .. } => "Change project pin".into(),
            Self::Select { id, local: true } => format!("Pin {id} in .godot-version"),
            Self::Select { id, local: false } | Self::UpdateDefault { id, .. } => {
                format!("Set global default to {id}")
            }
            Self::Register { id, .. } => format!("Register {id}"),
            Self::Verify(id) => format!("Verify SHA-512 for {id}"),
            Self::Remove(id, _) => format!("Clean up {id}"),
        }
    }
    pub async fn run(self, paths: Paths, tx: Sender<Progress>) -> Result<Outcome> {
        let library_paths = paths.clone();
        let mut freed = None;

        match self {
            Self::Refresh => (),
            Self::Storage => {
                return tokio::task::spawn_blocking(move || {
                    Ok(Outcome::Storage(crate::core::storage::Inventory::scan(
                        &paths,
                    )?))
                })
                .await?;
            }
            Self::Lookup(id) => return Ok(Outcome::Pin(github::lookup(&paths, &id).await?)),
            Self::Clear(parts) => {
                freed = Some(
                    tokio::task::spawn_blocking(move || {
                        crate::core::storage::cleanup(&paths, &parts)
                    })
                    .await??,
                );
            }
            Self::Launch(id) => {
                return Ok(Outcome::Spawned(paths.launch(&id)?));
            }
            Self::InspectRemoval {
                id,
                cancelled,
                known,
                incomplete,
            } => {
                return tokio::task::spawn_blocking(move || {
                    let mut references =
                        paths.references(&id, || cancelled.load(Ordering::Relaxed));
                    references.incomplete |= incomplete;
                    let global = paths.global()?.map(|raw| paths.resolve_id(&raw));
                    let mut affected = vec![];
                    for path in known {
                        if cancelled.load(Ordering::Relaxed) {
                            break;
                        }
                        let p = Project::inspect(&paths, &path);
                        references.incomplete |= p.error.is_some();
                        if p.engine(global.as_deref()) == Some(&id) {
                            affected.push(p)
                        }
                    }
                    Ok(Outcome::Removal {
                        inventory: crate::core::storage::Inventory::scan(&paths)?,
                        global,
                        references,
                        affected,
                    })
                })
                .await?;
            }
            Self::Unpin => std::fs::remove_file(paths.cwd.join(".godot-version"))?,
            Self::Preview {
                id,
                templates,
                cancel,
            } => {
                let tag = id.strip_suffix("-mono").unwrap_or(&id);
                let release = cancel.network(github::release(&paths, tag)).await?;
                let mut sums = None;
                for tpl in [templates, true] {
                    let name = github::filename(&id, tpl)?;
                    if paths.downloads().join(&name).is_file() && release.metadata(&name).is_ok() {
                        sums = installer::checksums(&paths, &release, &name, &cancel)
                            .await
                            .ok();
                        break;
                    }
                }
                return tokio::task::spawn_blocking(move || {
                    Ok(Outcome::Preview(Box::new(Preview::inspect(
                        &paths, id, templates, release, sums, cancel,
                    )?)))
                })
                .await?;
            }
            Self::InspectProject(text) => {
                return tokio::task::spawn_blocking(move || {
                    Ok(Outcome::Project(Box::new(Project::validate(
                        &paths, &text,
                    )?)))
                })
                .await?;
            }
            Self::InspectRoot(text) => {
                return tokio::task::spawn_blocking(move || {
                    let dir = expand(&paths, &text)?;
                    anyhow::ensure!(dir.is_dir(), "Choose a directory");
                    Ok(Outcome::Root(dir))
                })
                .await?;
            }
            Self::Directory { path, project } => {
                return tokio::task::spawn_blocking(move || {
                    std::fs::read_dir(&path)
                        .with_context(|| format!("Cannot access {}", path.display()))?;
                    if project {
                        anyhow::ensure!(
                            path.join("project.godot").is_file() && path.canonicalize()? == path,
                            "Project missing or moved at {}",
                            path.display()
                        );
                    }
                    let mut local = paths;
                    local.cwd = path;
                    Ok(Outcome::Changed(Box::new(Library::read(&local)?)))
                })
                .await?;
            }
            Self::Folder(desktop, path) => {
                return tokio::task::spawn_blocking(move || {
                    desktop.open(&path)?;
                    Ok(Outcome::OpenedFolder)
                })
                .await?;
            }
            Self::Browser(path) => {
                return tokio::task::spawn_blocking(move || {
                    let program = if cfg!(windows) {
                        "explorer.exe"
                    } else if cfg!(target_os = "macos") {
                        "open"
                    } else {
                        "xdg-open"
                    };
                    let status = std::process::Command::new(program)
                        .arg(path)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status()
                        .context("Cannot open system handler")?;
                    anyhow::ensure!(
                        status.success() || cfg!(windows),
                        "System handler unavailable"
                    );
                    Ok(Outcome::OpenedFolder)
                })
                .await?;
            }
            Self::OpenProject { project, id, mode } => {
                return tokio::task::spawn_blocking(move || {
                    let actual = Project::inspect(&paths, &project.path);
                    let global = paths.global()?.map(|g| paths.resolve_id(&g));
                    anyhow::ensure!(
                        actual.error.is_none()
                            && actual.path.canonicalize()? == project.path
                            && actual.meta.name == project.meta.name,
                        "Launch cancelled. Project unavailable or moved."
                    );
                    anyhow::ensure!(
                        mode == Mode::OpenWith
                            || (actual.pin == project.pin
                                && actual.engine(global.as_deref()) == Some(&id)),
                        "Launch cancelled. Project requirement changed."
                    );
                    anyhow::ensure!(
                        actual.meta.warning(&id, false) == project.meta.warning(&id, false),
                        "Launch cancelled. Compatibility changed."
                    );
                    Ok(Outcome::Spawned(paths.launch_at(
                        &id,
                        Some(&actual.path),
                        mode,
                    )?))
                })
                .await?;
            }
            Self::ProjectPin { project, id } => {
                tokio::task::spawn_blocking(move || -> Result<()> {
                    let mut paths = paths;
                    let actual = Project::inspect(&paths, &project.path);
                    anyhow::ensure!(
                        actual.error.is_none()
                            && actual.path.canonicalize()? == project.path
                            && actual.pin == project.pin
                            && actual.parent == project.parent,
                        "Project or pin changed. Refresh and retry."
                    );
                    paths.cwd = actual.path.clone();
                    let file = paths.cwd.join(".godot-version");
                    anyhow::ensure!(!file.is_symlink(), "Refusing to modify a linked pin");
                    if let Some(id) = id {
                        paths.select(&id, true)
                    } else {
                        anyhow::ensure!(actual.owns_pin(), "Inherited pins cannot be removed here");
                        std::fs::remove_file(file)?;
                        Ok(())
                    }
                })
                .await??
            }
            Self::Releases(channel, force) => {
                return Ok(Outcome::Releases(
                    github::available(&paths, channel, force).await?,
                ));
            }
            Self::UpdateDefault { id, previous } => {
                anyhow::ensure!(
                    paths.global()?.map(|raw| paths.resolve_id(&raw)) == previous,
                    "Global default changed during installation. Select the new default manually."
                );
                anyhow::ensure!(
                    !paths.load(&id)?.custom,
                    "Update replaced by a custom build"
                );
                paths.select(&id, false)?;
            }
            Self::Select { id, local } => paths.select(&id, local)?,
            Self::Register {
                id,
                binary,
                templates,
            } => {
                let _ = tx.try_send(Progress::Stage("Hashing custom files"));
                tokio::task::spawn_blocking(move || {
                    paths.register(&id, &binary, templates.as_deref())
                })
                .await??;
            }
            Self::Verify(id) => {
                let _ = tx.try_send(Progress::Stage("Checking archives and installed files"));
                tokio::task::spawn_blocking(move || {
                    verifier::verify(&paths, &paths.load(&id)?, installer::hash_progress(&tx))
                })
                .await??;
            }
            Self::Remove(id, parts) => {
                freed = Some(
                    tokio::task::spawn_blocking(move || {
                        if parts.is_empty() {
                            anyhow::ensure!(paths.load(&id)?.custom, "Registration changed");
                            paths.remove(&id)?;
                            Ok(0)
                        } else {
                            crate::core::storage::cleanup(&paths, &parts)
                        }
                    })
                    .await??,
                );
            }
        }
        Ok(Outcome::Changed(
            tokio::task::spawn_blocking(move || {
                Library::read(&library_paths).map(|mut l| {
                    l.freed = freed;
                    Box::new(l)
                })
            })
            .await?
            .context("Could not refresh installations")?,
        ))
    }
}
