use crate::core::{
    github::Channel,
    paths::{LayoutChoice, Paths, Settings, ThemeChoice},
};
use anyhow::{Context, Result};
use ratcn::InputState;
use std::path::PathBuf;

pub const FIELDS: [&str; 5] = [
    "Versions install directory",
    "Download cache directory",
    "Godot export templates directory",
    "GitHub API token",
    "Download limit (KiB/s)",
];

pub const CATEGORIES: [&str; 6] = [
    "Appearance",
    "Projects",
    "Directories",
    "Downloads",
    "GitHub",
    "Integration",
];
pub const CONTROLS: [&[&str]; 6] = [
    &["layout", "theme"],
    &["j"],
    &[FIELDS[0], FIELDS[1], FIELDS[2]],
    &["channel", FIELDS[4], "cleanup", "c"],
    &[FIELDS[3]],
    &["command"],
];

pub struct Form {
    pub category: usize,
    pub picker: Option<&'static str>,
    pub cursor: usize,
    pub layout: LayoutChoice,
    pub discard_archives: bool,
    pub discovery: crate::core::projects::Preferences,
    original: [String; 5],
    pub error: Option<(usize, String)>,
    pub fields: [InputState; 5],
    pub command: bool,
    pub status: String,
    pub channel: Channel,
    pub theme: ThemeChoice,
}

impl Form {
    pub fn new(paths: &Paths) -> Self {
        let values = [
            paths.versions(),
            paths.cache(),
            paths.template_root().to_owned(),
        ];
        let original = std::array::from_fn(|i| match i {
            3 => paths.settings.github_token.clone().unwrap_or_default(),
            4 if paths.settings.download_limit_kib == 0 => String::new(),
            4 => paths.settings.download_limit_kib.to_string(),
            _ => paths.display_path(&values[i]),
        });
        Self {
            discard_archives: paths.settings.discard_archives,
            discovery: paths.settings.discovery.clone(),
            fields: original.each_ref().map(InputState::new),
            original,
            error: None,
            command: paths.settings.godot_command.is_some(),
            status: paths.command_status(),
            channel: paths.settings.channel,
            category: 0,
            picker: None,
            cursor: 0,
            layout: paths.settings.layout,
            theme: paths.settings.theme,
        }
    }

    pub fn directories_changed(&self) -> bool {
        (0..3).any(|i| self.fields[i].value() != self.original[i])
    }
    pub fn dirty(&self, paths: &Paths) -> bool {
        self.discard_archives != paths.settings.discard_archives
            || self.command != paths.settings.godot_command.is_some()
            || self.discovery != paths.settings.discovery
            || self.channel != paths.settings.channel
            || self.layout != paths.settings.layout
            || self.theme != paths.settings.theme
            || self
                .fields
                .iter()
                .zip(&self.original)
                .any(|(field, old)| field.value() != old)
    }

    pub fn save(&mut self, paths: &mut Paths) -> Result<()> {
        let limit = self.fields[4].value().trim();
        let download_limit_kib = if limit.is_empty() {
            0
        } else {
            limit.parse::<u32>().map_err(|_| {
                let message = "Enter a whole number or 0";
                self.error = Some((4, message.into()));
                anyhow::anyhow!("{message}")
            })?
        };
        let directory = |i: usize, default: PathBuf| -> Result<Option<PathBuf>> {
            let text = self.fields[i].value().trim();
            if text.is_empty() {
                return Ok(None);
            }
            let path = if let Some(rel) = text.strip_prefix("~/") {
                paths
                    .root
                    .parent()
                    .context("Missing home directory")?
                    .join(rel)
            } else {
                PathBuf::from(text)
            };
            Ok((path != default).then_some(path))
        };
        let token = self.fields[3].value().trim();
        paths.save_settings(
            Settings {
                download_limit_kib,
                discard_archives: self.discard_archives,
                discovery: self.discovery.clone(),
                godot_command: None,
                versions_dir: directory(0, paths.root.join("versions"))?,
                cache_dir: directory(1, paths.root.join("cache"))?,
                templates_dir: directory(2, paths.templates.clone())?,
                channel: self.channel,
                layout: self.layout,
                theme: self.theme,
                github_token: (!token.is_empty()).then(|| token.to_owned()),
            },
            self.command,
        )
    }
}
