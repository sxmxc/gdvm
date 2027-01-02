pub mod command;
pub mod desktop;
pub mod github;
pub mod installer;
pub mod launch;
pub mod library;
pub mod paths;
pub mod projects;
pub mod storage;
pub mod templates;
pub mod verifier;
pub mod version;

use anyhow::{Context, Result, ensure};
use paths::{Paths, save, validate};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Build {
    #[serde(default)]
    pub installed_at: Option<i64>,
    pub id: String,
    pub binary: PathBuf,
    pub templates: PathBuf,
    pub custom: bool,
    pub engine: Receipt,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_files: Option<std::collections::BTreeMap<String, u64>>,
    pub template_receipt: Option<Receipt>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Receipt {
    pub archive: Option<String>,
    pub sha512: String,
    pub installed: String,
}
impl Build {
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
            installed_at: Some(time::OffsetDateTime::now_utc().unix_timestamp()),
            id: id.into(),
            engine: Receipt {
                archive: None,
                sha512: String::new(),
                installed: verifier::file(&binary).context(RegistrationField::Binary)?,
            },
            binary,
            custom: true,
            templates: templates.unwrap_or_else(|| self.folder(id)),
            template_files: None,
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
    pub fn select(&self, id: &str, local: bool) -> Result<()> {
        let build = self.load(id)?;
        build
            .check_binary()
            .with_context(|| format!("Cannot select {}", build.binary.display()))?;
        if local {
            save(&self.cwd.join(".godot-version"), format!("{}\n", build.id))
        } else {
            self.set_global(Some(build.id))
        }
    }
    fn removable(&self, id: &str) -> Result<Build> {
        let build = self.manifest(id)?;
        let dir = self.versions().join(id);
        if !build.custom {
            ensure!(
                version::Version::parse(id).is_some()
                    && build.engine.archive.as_deref()
                        == Some(github::filename(id, false)?.as_str()),
                "Cannot establish managed ownership of {id}"
            );
        }
        for item in fs::read_dir(&dir)? {
            let item = item?;
            ensure!(
                item.file_name() == "manifest.json"
                    || (!build.custom
                        && item.file_name() == "engine"
                        && item.file_type()?.is_dir()),
                "Unexpected files in {}. Move them aside before removing this editor",
                dir.display()
            );
        }
        Ok(build)
    }
    pub fn remove(&self, id: &str) -> Result<()> {
        let build = self.removable(id)?;
        let dir = self.versions().join(id);
        storage::remember(self, &build)?;
        let clear = self
            .global()?
            .is_some_and(|raw| self.resolve_id(&raw) == id);
        if !build.custom && dir.join("engine").try_exists()? {
            fs::remove_dir_all(dir.join("engine"))?;
        }
        fs::remove_file(dir.join("manifest.json"))?;
        fs::remove_dir(dir)?;
        if clear {
            self.set_global(None)?;
        }
        Ok(())
    }
}
