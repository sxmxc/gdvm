use crate::core::paths::{Paths, Settings};
use anyhow::{Context, Result};
use ratcn::InputState;
use std::path::PathBuf;

pub const FIELDS: [&str; 4] = [
    "Versions install directory",
    "Download cache directory",
    "Godot export templates directory",
    "GitHub API token",
];

pub struct Form {
    pub fields: [InputState; 4],
    pub previews: bool,
    pub shim: String,
}

impl Form {
    pub fn new(paths: &Paths) -> Self {
        let values = [
            paths.versions(),
            paths.cache(),
            paths.template_root().to_owned(),
        ];
        Self {
            fields: std::array::from_fn(|i| {
                InputState::new(if i == 3 {
                    paths.settings.github_token.clone().unwrap_or_default()
                } else {
                    values[i].display().to_string()
                })
            }),
            previews: paths.settings.include_prereleases,
            shim: paths.shim_status(),
        }
    }

    pub fn save(&self, paths: &mut Paths) -> Result<()> {
        let directory = |i: usize, default: PathBuf| -> Result<Option<PathBuf>> {
            let text = self.fields[i].value().trim();
            if text.is_empty() {
                return Ok(None);
            }
            let path = if let Some(rel) = text.strip_prefix("~/") {
                dirs::home_dir()
                    .context("Missing home directory")?
                    .join(rel)
            } else {
                PathBuf::from(text)
            };
            Ok((path != default).then_some(path))
        };
        let token = self.fields[3].value().trim();
        paths.save_settings(Settings {
            versions_dir: directory(0, paths.root.join("versions"))?,
            cache_dir: directory(1, paths.root.join("cache"))?,
            templates_dir: directory(2, paths.templates.clone())?,
            include_prereleases: self.previews,
            github_token: (!token.is_empty()).then(|| token.to_owned()),
        })
    }
}
