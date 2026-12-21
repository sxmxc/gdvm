use crate::core::{
    github,
    installer::{self, Progress},
    paths::{Paths, PinReferences, free_space},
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
    Releases(github::Channel, bool),
    Preview {
        id: String,
        templates: bool,
    },
    InspectRemoval {
        id: String,
        cancelled: Arc<AtomicBool>,
    },
    Unpin,
    Clear,
    Launch(String),
    Engine(String),
    Templates(String),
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
    Remove(String),
}

pub(super) enum Outcome {
    Releases(github::Catalog),
    Preview(Preview),
    Removal {
        global: Option<String>,
        references: PinReferences,
    },
    Changed,
}

pub struct Preview {
    pub id: String,
    pub templates: bool,
    pub bytes: u64,
    pub cache_free: u64,
    pub target: PathBuf,
    pub target_free: u64,
}

impl Job {
    pub fn label(&self) -> String {
        match self {
            Self::Preview { id, .. } => format!("Check archive for {id}"),
            Self::InspectRemoval { .. } => "Check project pins".into(),
            Self::Unpin => "Unpin this folder".into(),
            Self::Releases(..) => "Fetch GitHub releases".into(),
            Self::Clear => "Clear download cache".into(),
            Self::Launch(id) => format!("Launch {id}"),
            Self::Engine(id) => format!("Install {id}"),
            Self::Templates(id) => format!("Templates for {id}"),
            Self::Select { id, local: true } => format!("Pin {id} in .godot-version"),
            Self::Select { id, local: false } => format!("Set global default to {id}"),
            Self::Register { id, .. } => format!("Register {id}"),
            Self::Verify(id) => format!("Verify SHA-512 for {id}"),
            Self::Remove(id) => format!("Remove {id}"),
        }
    }
    pub async fn run(self, paths: Paths, tx: Sender<Progress>) -> Result<Outcome> {
        let templates = matches!(self, Self::Templates(_));
        match self {
            Self::Clear => tokio::task::spawn_blocking(move || paths.clear_downloads()).await??,
            Self::Launch(id) => {
                let mut editor = paths.launch(&id)?;
                // Reap the editor without tying its lifetime to the terminal UI.
                std::thread::spawn(move || editor.wait());
            }
            Self::InspectRemoval { id, cancelled } => {
                return tokio::task::spawn_blocking(move || {
                    let references = paths.references(&id, || cancelled.load(Ordering::Relaxed));
                    let global = paths.global()?.map(|raw| paths.resolve_id(&raw));
                    Ok(Outcome::Removal { global, references })
                })
                .await?;
            }
            Self::Unpin => std::fs::remove_file(paths.cwd.join(".godot-version"))?,
            Self::Preview { id, templates } => {
                let target = if templates {
                    paths.load(&id)?.templates
                } else {
                    paths.versions().join(&id)
                };
                let tag = id.strip_suffix("-mono").unwrap_or(&id);
                let release = github::release(&paths, tag).await?;
                let bytes = release
                    .metadata(&github::filename(&id, templates)?)?
                    .size
                    .context("Archive size unavailable")?;
                return Ok(Outcome::Preview(Preview {
                    cache_free: free_space(&paths.downloads())?,
                    target_free: free_space(&target)?,
                    target,
                    bytes,
                    id,
                    templates,
                }));
            }
            Self::Releases(channel, force) => {
                return Ok(Outcome::Releases(
                    github::available(&paths, channel, force).await?,
                ));
            }
            Self::Engine(id) | Self::Templates(id) => {
                installer::install(paths, id, templates, tx).await?
            }
            Self::Select { id, local } => paths.select(&id, local)?,
            Self::Register {
                id,
                binary,
                templates,
            } => {
                let _ = tx.send(Progress::Stage("Hashing custom files")).await;
                tokio::task::spawn_blocking(move || {
                    paths.register(&id, &binary, templates.as_deref())
                })
                .await??;
            }
            Self::Verify(id) => {
                let _ = tx
                    .send(Progress::Stage("Checking archives and installed files"))
                    .await;
                tokio::task::spawn_blocking(move || {
                    verifier::verify(&paths, &paths.load(&id)?, installer::hash_progress(&tx))
                })
                .await??;
            }
            Self::Remove(id) => tokio::task::spawn_blocking(move || paths.remove(&id)).await??,
        }
        Ok(Outcome::Changed)
    }
}
