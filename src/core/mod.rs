pub mod command;
pub mod github;
pub mod installer;
pub mod paths;
pub mod verifier;

use anyhow::{Context, Result, ensure};
use paths::{Paths, save, validate};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Build {
    pub id: String,
    pub binary: PathBuf,
    pub templates: PathBuf,
    pub custom: bool,
    pub engine: Receipt,
    pub template_receipt: Option<Receipt>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Receipt {
    pub archive: Option<String>,
    pub sha512: String,
    pub installed: String,
}
impl Build {
    pub fn has_templates(&self) -> bool {
        self.templates
            .read_dir()
            .is_ok_and(|mut d| d.next().is_some())
    }
    pub fn write(&self, dir: &Path) -> Result<()> {
        save(&dir.join("manifest.json"), serde_json::to_vec_pretty(self)?)
    }
}
#[derive(Debug)]
pub enum RegistrationField {
    Binary,
    Templates,
}
impl std::fmt::Display for RegistrationField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Binary => "Executable",
            Self::Templates => "Templates",
        })
    }
}

impl Paths {
    pub fn load(&self, id: &str) -> Result<Build> {
        validate(id)?;
        let id = self.resolve_id(id);
        let file = self.versions().join(&id).join("manifest.json");
        let mut build: Build = serde_json::from_slice(
            &fs::read(&file)
                .with_context(|| format!("No installation for {id} at {}", file.display()))?,
        )?;
        ensure!(build.id == id, "Manifest ID mismatch");
        if !build.custom && build.template_receipt.is_none() {
            build.templates = self.folder(&id);
        }
        Ok(build)
    }
    pub fn list(&self) -> Result<Vec<Build>> {
        let mut builds = Vec::new();
        if self.versions().exists() {
            for entry in fs::read_dir(self.versions())? {
                let path = entry?.path();
                if path.join("manifest.json").is_file()
                    && !path.file_name().unwrap().to_string_lossy().starts_with('.')
                {
                    builds.push(self.load(&path.file_name().unwrap().to_string_lossy())?);
                }
            }
        }
        builds.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(builds)
    }
    pub fn register(&self, id: &str, binary: &Path, templates: Option<&Path>) -> Result<()> {
        validate(id)?;
        let binary = binary.canonicalize().context(RegistrationField::Binary)?;
        if !binary.is_file() {
            return Err(anyhow::anyhow!("Expected a file")).context(RegistrationField::Binary);
        }
        let templates = templates
            .map(Path::canonicalize)
            .transpose()
            .context(RegistrationField::Templates)?;
        let template_receipt = templates
            .as_deref()
            .map(verifier::tree)
            .transpose()
            .context(RegistrationField::Templates)?
            .map(|sha512| Receipt {
                archive: None,
                sha512: String::new(),
                installed: sha512,
            });
        let build = Build {
            id: id.into(),
            engine: Receipt {
                archive: None,
                sha512: String::new(),
                installed: verifier::file(&binary).context(RegistrationField::Binary)?,
            },
            binary,
            custom: true,
            templates: templates.unwrap_or_else(|| self.folder(id)),
            template_receipt,
        };
        fs::create_dir_all(self.versions())?;
        let stage = tempfile::tempdir_in(self.versions())?;
        build.write(stage.path())?;
        self.publish(stage.path(), id)
    }
    pub fn publish(&self, stage: &Path, id: &str) -> Result<()> {
        let dest = self.versions().join(id);
        ensure!(!dest.try_exists()?, "Already installed: {id}");
        fs::rename(stage, dest)?;
        Ok(())
    }
    pub fn launch(&self, id: &str) -> Result<std::process::Child> {
        use std::process::{Command, Stdio};
        let build = self.load(id)?;
        ensure!(
            build
                .binary
                .canonicalize()
                .context("Missing editor executable")?
                != std::env::current_exe()?.canonicalize()?,
            "Cannot launch gdvm as an editor"
        );
        let mut command = Command::new(&build.binary);
        if let Some(project) = self
            .cwd
            .ancestors()
            .find(|dir| dir.join("project.godot").is_file())
        {
            command.current_dir(project).arg("--editor");
        } else {
            command.current_dir(&self.cwd).arg("--project-manager");
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("Could not start {}", build.binary.display()))
    }

    pub fn select(&self, id: &str, local: bool) -> Result<()> {
        let build = self.load(id)?;
        ensure!(build.binary.is_file(), "Missing executable");
        if local {
            save(&self.cwd.join(".godot-version"), format!("{}\n", build.id))
        } else {
            self.set_global(Some(build.id))
        }
    }
    pub fn remove(&self, id: &str) -> Result<()> {
        let build = self.load(id)?;
        let dir = self.versions().join(&build.id);
        ensure!(!dir.is_symlink(), "Refusing to delete a linked version");
        if self
            .global()?
            .is_some_and(|raw| self.resolve_id(&raw) == build.id)
        {
            self.set_global(None)?
        }
        if build.custom {
            fs::remove_file(dir.join("manifest.json"))?;
            fs::remove_dir(dir)?;
        } else {
            fs::remove_dir_all(dir)?;
        }
        Ok(())
    }
}
