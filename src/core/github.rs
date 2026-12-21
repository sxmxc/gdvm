use super::paths::{Paths, save};
use anyhow::{Context, Result, bail, ensure};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    fs,
    time::{Duration, SystemTime},
};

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
    #[serde(default)]
    pub size: Option<u64>,
    pub browser_download_url: String,
}
impl Release {
    pub fn asset(&self, name: &str) -> Result<&str> {
        Ok(&self.metadata(name)?.browser_download_url)
    }
    pub fn metadata(&self, name: &str) -> Result<&Asset> {
        self.assets
            .iter()
            .find(|a| a.name == name)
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
struct Response<T> {
    data: T,
    timestamp: SystemTime,
    warning: Option<String>,
}

async fn fetch<T: serde::de::DeserializeOwned>(
    paths: &Paths,
    url: &str,
    key: &str,
    force: bool,
) -> Result<Response<T>> {
    let path = paths.cache().join(format!("{key}.json"));
    let cached = (|| {
        let data = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
        let timestamp = path.metadata().ok()?.modified().ok()?;
        Some(Response {
            data,
            timestamp,
            warning: None,
        })
    })();
    if !force
        && let Some(ref hit) = cached
        && hit.timestamp.elapsed().is_ok_and(|d| d.as_secs() < 3600)
    {
        return Ok(cached.unwrap());
    }
    let request = async {
        let mut req = client()?.get(url);
        if let Some(token) = std::env::var("GITHUB_TOKEN")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| paths.settings.github_token.clone())
        {
            req = req.bearer_auth(token)
        }
        let bytes = req.send().await?.error_for_status()?.bytes().await?;
        let data = serde_json::from_slice(&bytes)?;
        save(&path, bytes)?;
        Ok::<_, anyhow::Error>(Response {
            data,
            timestamp: SystemTime::now(),
            warning: None,
        })
    };
    request.await.or_else(|err| {
        if let Some(mut hit) = cached {
            hit.warning = Some(format!("{err:#}"));
            Ok(hit)
        } else {
            Err(err)
        }
    })
}
pub async fn release(paths: &Paths, tag: &str) -> Result<Release> {
    super::paths::validate(tag)?;
    let api = if preview(tag) { BUILDS } else { API };
    let r: Release = fetch(paths, &format!("{api}/tags/{tag}"), tag, false)
        .await?
        .data;
    ensure!(r.tag_name == tag, "Unexpected release tag");
    Ok(r)
}
pub struct Catalog {
    pub ids: Vec<String>,
    pub timestamp: SystemTime,
    pub warning: Option<String>,
}

// Godot omits a zero patch and numbers its prereleases (rc10 follows rc9).
fn version_key(id: &str) -> (u32, u32, u32, u8, u32) {
    let tag = id.strip_suffix("-mono").unwrap_or(id);
    let (version, stage) = tag.split_once('-').unwrap_or((tag, "stable"));
    let mut parts = version.split('.').map(|n| n.parse().unwrap_or(0));
    let rank = match stage.trim_end_matches(|c: char| c.is_ascii_digit()) {
        "stable" => 4,
        "rc" => 3,
        "beta" => 2,
        "alpha" => 1,
        _ => 0,
    };
    let number = stage
        .trim_start_matches(|c: char| c.is_ascii_alphabetic())
        .parse()
        .unwrap_or(0);
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        rank,
        number,
    )
}

// A release-like name is insufficient evidence that a custom pin can be
// repaired via GitHub. Require the matching platform and edition as well.
pub fn cached_official(paths: &Paths, id: &str) -> bool {
    let key = match channel(id) {
        "STABLE" => "releases.json",
        "RC" | "BETA" => "pre-releases.json",
        _ => return false,
    };
    let tag = id.strip_suffix("-mono").unwrap_or(id);
    let Ok(name) = filename(id, false) else {
        return false;
    };
    fs::read(paths.cache().join(key))
        .ok()
        .and_then(|data| serde_json::from_slice::<Vec<Release>>(&data).ok())
        .is_some_and(|releases| {
            releases
                .iter()
                .any(|r| r.tag_name == tag && r.asset(&name).is_ok())
        })
}

pub async fn available(paths: &Paths, selected: Channel, force: bool) -> Result<Catalog> {
    let (api, key) = if selected != Channel::Stable {
        (BUILDS, "pre-releases")
    } else {
        (API, "releases")
    };
    let releases: Response<Vec<Release>> =
        fetch(paths, &format!("{api}?per_page=100"), key, force).await?;
    let mut ids = Vec::new();
    for r in releases.data {
        if !channel(&r.tag_name).eq_ignore_ascii_case(selected.label()) {
            continue;
        }
        for id in [r.tag_name.clone(), format!("{}-mono", r.tag_name)] {
            if super::paths::validate(&id).is_ok() && r.asset(&filename(&id, false)?).is_ok() {
                ids.push(id)
            }
        }
    }
    ids.sort_by_key(|id| (Reverse(version_key(id)), id.ends_with("-mono")));
    Ok(Catalog {
        ids,
        timestamp: releases.timestamp,
        warning: releases.warning,
    })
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

#[test]
fn semantic_release_order() {
    let mut ids = [
        "4.5.2-stable",
        "4.6-rc9",
        "4.6-beta2",
        "4.6.1-stable",
        "4.6-rc10",
        "4.6.2-stable",
        "4.6-stable",
        "4.10-stable",
    ];
    ids.sort_by_key(|id| Reverse(version_key(id)));
    assert_eq!(
        ids,
        [
            "4.10-stable",
            "4.6.2-stable",
            "4.6.1-stable",
            "4.6-stable",
            "4.6-rc10",
            "4.6-rc9",
            "4.6-beta2",
            "4.5.2-stable"
        ]
    );
}
