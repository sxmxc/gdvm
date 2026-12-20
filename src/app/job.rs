use crate::core::{
    github,
    installer::{self, Progress},
    paths::Paths,
    verifier,
};
use anyhow::Result;
use std::path::PathBuf;
use tokio::sync::mpsc::Sender;

#[derive(Clone)]
pub(super) enum Job {
    Releases(bool),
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
    Releases(Vec<String>, Option<String>),
    Changed,
}

impl Job {
    pub fn label(&self) -> String {
        match self {
            Self::Releases(_) => "Fetch GitHub releases".into(),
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
            Self::Releases(pre) => {
                let mut ids = vec![];
                let mut warning = None;
                for preview in [true, false] {
                    if preview && !pre {
                        continue;
                    }
                    let source = if preview { "godot-builds" } else { "godot" };
                    let _ = tx
                        .send(Progress::Stage(if preview {
                            "Fetching beta, RC and dev builds"
                        } else {
                            "Fetching stable releases"
                        }))
                        .await;
                    match github::available(&paths, preview).await {
                        Ok(list) => ids.extend(list),
                        Err(e) => warning = Some(format!("{source} unavailable · {e:#}")),
                    }
                }
                if ids.is_empty()
                    && let Some(error) = warning
                {
                    anyhow::bail!(error)
                }
                return Ok(Outcome::Releases(ids, warning));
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
