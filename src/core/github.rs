use super::paths::{Paths, save};
use anyhow::{Context, Result, bail, ensure};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::{fs, time::Duration};

const BUILDS: &str = "https://api.github.com/repos/godotengine/godot-builds/releases";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    #[default]
    Stable,
    Rc,
    Beta,
}

impl Channel {
    pub const ALL: [Self; 3] = [Self::Stable, Self::Rc, Self::Beta];
    pub fn label(self) -> &'static str {
        match self {
            Self::Stable => "Stable",
            Self::Rc => "RC",
            Self::Beta => "Beta",
        }
    }
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }
}

pub fn channel(id: &str) -> &'static str {
    let tag = id.strip_suffix("-mono").unwrap_or(id);
    match tag.rsplit_once('-').map(|(_, s)| s) {
        Some("stable") => "STABLE",
        Some(s) if s.starts_with("beta") => "BETA",
        Some(s) if s.starts_with("rc") => "RC",
        Some(s) if s.starts_with("dev") => "DEV",
        _ => "CUSTOM",
    }
}
pub fn preview(id: &str) -> bool {
    matches!(channel(id), "RC" | "BETA" | "DEV")
}

const API: &str = "https://api.github.com/repos/godotengine/godot/releases";
#[derive(Deserialize, Serialize)]
pub struct Release {
    pub tag_name: String,
    pub assets: Vec<Asset>,
}
#[derive(Deserialize, Serialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
}
impl Release {
    pub fn asset(&self, name: &str) -> Result<&str> {
        self.assets
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.browser_download_url.as_str())
            .with_context(|| format!("Release {} lacks {name}", self.tag_name))
    }
}
pub fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(concat!("gdvm/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(90))
        .build()?)
}
async fn fetch<T: serde::de::DeserializeOwned>(paths: &Paths, url: &str, key: &str) -> Result<T> {
    let path = paths.cache().join(format!("{key}.json"));
    let cached = fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    if path
        .metadata()
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|d| d.as_secs() < 3600))
        && let Some(data) = cached
    {
        return Ok(data);
    }
    let mut req = client()?.get(url);
    if let Some(token) = std::env::var("GITHUB_TOKEN")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| paths.settings.github_token.clone())
    {
        req = req.bearer_auth(token)
    }
    let response = async { req.send().await?.error_for_status()?.bytes().await }.await;
    match response {
        Ok(bytes) => {
            let data = serde_json::from_slice(&bytes)?;
            save(&path, bytes)?;
            Ok(data)
        }
        Err(e) => cached.context(e),
    }
}
pub async fn release(paths: &Paths, tag: &str) -> Result<Release> {
    super::paths::validate(tag)?;
    let api = if preview(tag) { BUILDS } else { API };
    let r: Release = fetch(paths, &format!("{api}/tags/{tag}"), tag).await?;
    ensure!(r.tag_name == tag, "Unexpected release tag");
    Ok(r)
}
pub async fn available(paths: &Paths, selected: Channel) -> Result<Vec<String>> {
    let (api, key) = if selected != Channel::Stable {
        (BUILDS, "pre-releases")
    } else {
        (API, "releases")
    };
    let releases: Vec<Release> = fetch(paths, &format!("{api}?per_page=100"), key).await?;
    let mut ids = Vec::new();
    for r in releases {
        if !channel(&r.tag_name).eq_ignore_ascii_case(selected.label()) {
            continue;
        }
        for id in [r.tag_name.clone(), format!("{}-mono", r.tag_name)] {
            if super::paths::validate(&id).is_ok() && r.asset(&filename(&id, false)?).is_ok() {
                ids.push(id)
            }
        }
    }
    Ok(ids)
}
pub fn filename(id: &str, templates: bool) -> Result<String> {
    let mono = id.ends_with("-mono");
    let tag = id.strip_suffix("-mono").unwrap_or(id);
    let variant = if mono { "mono_" } else { "" };
    let prefix = format!("Godot_v{tag}_{variant}");
    if templates {
        return Ok(format!("{prefix}export_templates.tpz"));
    }
    let platform = match std::env::consts::OS {
        "linux" => format!(
            "linux{}{}",
            if mono { "_" } else { "." },
            match std::env::consts::ARCH {
                "aarch64" => "arm64",
                "arm" => "arm32",
                "x86" => "x86_32",
                a => a,
            }
        ),
        "windows" => format!(
            "{}{}",
            match std::env::consts::ARCH {
                "aarch64" => "windows_arm64",
                "x86" => "win32",
                _ => "win64",
            },
            if mono { "" } else { ".exe" }
        ),
        "macos" => "macos.universal".into(),
        _ => bail!("Unsupported platform"),
    };
    Ok(format!("{prefix}{platform}.zip"))
}
