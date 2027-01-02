use super::paths::{Paths, save};
use anyhow::{Context, Result, bail, ensure};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    time::{Duration, SystemTime},
};

const BUILDS: &str = "https://api.github.com/repos/godotengine/godot-builds/releases";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    #[default]
    Stable,
    Rc,
    Beta,
    Dev,
}

impl Channel {
    pub fn for_id(id: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.label().eq_ignore_ascii_case(channel(id)))
    }
    pub const ALL: [Self; 4] = [Self::Stable, Self::Rc, Self::Beta, Self::Dev];
    pub fn label(self) -> &'static str {
        match self {
            Self::Stable => "Stable",
            Self::Rc => "RC",
            Self::Beta => "Beta",
            Self::Dev => "DEV",
        }
    }
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }
}

pub fn channel(id: &str) -> &'static str {
    if !id.contains('-') {
        return "CUSTOM";
    }
    super::version::Version::parse(id).map_or("CUSTOM", |v| v.channel())
}
pub fn preview(id: &str) -> bool {
    matches!(channel(id), "RC" | "BETA" | "DEV" | "ALPHA")
}

const API: &str = "https://api.github.com/repos/godotengine/godot/releases";
#[derive(Deserialize, Serialize)]
pub struct Release {
    pub tag_name: String,
    pub assets: Vec<Asset>,
    #[serde(flatten)]
    pub notes: Notes,
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Notes {
    pub name: Option<String>,
    pub published_at: Option<String>,
    pub body: Option<String>,
    pub html_url: Option<String>,
}

impl Notes {
    // Never pass arbitrary cached text to the system URL handler.
    pub fn page(&self, id: &str) -> Option<String> {
        let tag = id.strip_suffix("-mono").unwrap_or(id);
        Channel::for_id(tag)?;
        let builds = format!("https://github.com/godotengine/godot-builds/releases/tag/{tag}");
        if preview(tag) || self.html_url.as_ref() == Some(&builds) {
            Some(builds)
        } else {
            Some(format!(
                "https://github.com/godotengine/godot/releases/tag/{tag}"
            ))
        }
    }
    pub fn text(&self, id: &str) -> String {
        let title = self
            .name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(id);
        let date = self
            .published_at
            .as_deref()
            .unwrap_or("Publication date unknown");
        let body = self
            .body
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("No release notes in this catalog. Refresh with [f] or open GitHub.");
        format!(
            "{title} · {date}\n{}\n\n{body}",
            self.page(id).unwrap_or_default()
        )
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect()
    }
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
    let builder = Client::builder();
    #[cfg(test)]
    let builder = builder.no_proxy();
    Ok(builder
        .user_agent(concat!("gdvm/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(90))
        .build()?)
}
fn get(paths: &Paths, client: &Client, url: &str) -> reqwest::RequestBuilder {
    let mut req = client.get(url);
    if !url.starts_with("https://api.github.com/") {
        return req;
    }
    if let Some(token) = std::env::var("GITHUB_TOKEN")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| paths.settings.github_token.clone())
    {
        req = req.bearer_auth(token)
    }
    req
}

fn cached<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Option<(T, SystemTime)> {
    Some((
        serde_json::from_slice(&fs::read(path).ok()?).ok()?,
        path.metadata().ok()?.modified().ok()?,
    ))
}

fn fresh(timestamp: SystemTime) -> bool {
    timestamp.elapsed().is_ok_and(|age| age.as_secs() < 3600)
}

fn source(prerelease: bool) -> (&'static str, &'static str) {
    if prerelease {
        (BUILDS, "pre-releases.json")
    } else {
        (API, "releases.json")
    }
}

async fn exact(
    paths: &Paths,
    api: &str,
    tag: &str,
    force: bool,
    client: &Client,
) -> Result<Release> {
    super::paths::validate(tag)?;
    let path = paths.cache().join(format!("{tag}.json"));
    let hit = cached::<Release>(&path).filter(|(r, _)| r.tag_name == tag);
    if !force && hit.as_ref().is_some_and(|(_, t)| fresh(*t)) {
        return Ok(hit.unwrap().0);
    }
    // Catalog rows also contain release assets. Reuse complete, fresh
    // metadata when previewing a download without an exact-tag cache.
    if !force
        && hit.is_none()
        && let Some((row, timestamp)) = catalog_entry(paths, tag)
        && fresh(timestamp)
        && row.asset("SHA512-SUMS.txt").is_ok()
        && row.assets.iter().all(|asset| asset.size.is_some())
    {
        return Ok(row);
    }
    let response: Result<Release> = async {
        let release: Release = get(paths, client, &format!("{api}/tags/{tag}"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        ensure!(release.tag_name == tag, "Unexpected release tag");
        save(&path, serde_json::to_vec(&release)?)?;
        Ok(release)
    }
    .await;
    if force || response.is_ok() {
        return response;
    }
    if let Some((release, _)) = hit {
        return Ok(release);
    }
    if let Some((release, _)) = catalog_entry(paths, tag) {
        return Ok(release);
    }
    response
}

pub async fn release(paths: &Paths, tag: &str) -> Result<Release> {
    exact(paths, source(preview(tag)).0, tag, false, &client()?).await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinState {
    Unknown,
    Checking,
    Official,
    Catalog,
    Custom,
    NotFound,
    Unavailable,
    Failed,
}

fn availability(release: &Release, id: &str) -> Result<PinState> {
    Ok(if release.asset(&filename(id, false)?).is_ok() {
        PinState::Official
    } else {
        PinState::Unavailable
    })
}

fn catalog_entry(paths: &Paths, tag: &str) -> Option<(Release, SystemTime)> {
    let (pages, timestamp) = cached::<Pages>(&paths.cache().join(source(preview(tag)).1))?;
    let release = pages.releases().into_iter().find(|r| r.tag_name == tag)?;
    Some((release, timestamp))
}

pub fn cached_pin(paths: &Paths, id: &str) -> PinState {
    if channel(id) == "CUSTOM" {
        return PinState::Custom;
    }
    let tag = id.strip_suffix("-mono").unwrap_or(id);
    let cache = paths.cache();
    if let Some((release, _)) = cached::<Release>(&cache.join(format!("{tag}.json")))
        && release.tag_name == tag
    {
        return availability(&release, id).unwrap_or(PinState::Unknown);
    }
    match catalog_entry(paths, tag).and_then(|(r, _)| availability(&r, id).ok()) {
        Some(PinState::Official) => PinState::Catalog,
        Some(state) => state,
        None => PinState::Unknown,
    }
}

pub async fn lookup(paths: &Paths, id: &str) -> Result<PinState> {
    lookup_at(paths, id, source(preview(id)).0, &client()?).await
}

async fn lookup_at(paths: &Paths, id: &str, api: &str, client: &Client) -> Result<PinState> {
    let tag = id.strip_suffix("-mono").unwrap_or(id);
    match exact(paths, api, tag, true, client).await {
        Ok(r) => availability(&r, id),
        Err(e)
            if e.downcast_ref::<reqwest::Error>().and_then(|e| e.status())
                == Some(reqwest::StatusCode::NOT_FOUND) =>
        {
            Ok(PinState::NotFound)
        }
        Err(e) => Err(e),
    }
}

pub fn cached_catalog(paths: &Paths, selected: Channel) -> Option<Catalog> {
    let (pages, time) =
        cached::<Pages>(&paths.cache().join(source(selected != Channel::Stable).1))?;
    let incomplete = pages.incomplete();
    filtered(selected, pages.releases(), time, None, incomplete).ok()
}

impl Catalog {
    pub fn stale(&self) -> bool {
        self.warning.is_some() || self.incomplete || !fresh(self.timestamp)
    }
    pub fn notes(&self, id: &str) -> Notes {
        self.notes
            .get(id.strip_suffix("-mono").unwrap_or(id))
            .cloned()
            .unwrap_or_default()
    }
}

pub struct Catalog {
    pub sizes: HashMap<String, [Option<u64>; 2]>,
    pub notes: HashMap<String, Notes>,
    pub ids: Vec<String>,
    pub timestamp: SystemTime,
    pub warning: Option<String>,
    pub incomplete: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Pages {
    Complete { releases: Vec<Release> },
    Legacy(Vec<Release>),
}
impl Pages {
    fn incomplete(&self) -> bool {
        matches!(self, Self::Legacy(rows) if rows.len() >= 100)
    }
    fn releases(self) -> Vec<Release> {
        match self {
            Self::Legacy(rows) | Self::Complete { releases: rows } => rows,
        }
    }
}

// Only take the page number from Link. Never send credentials to a URL
// supplied by a response, including GitHub's alternate repository URLs.
fn next_page(headers: &reqwest::header::HeaderMap) -> Result<Option<u32>> {
    for value in headers.get_all(reqwest::header::LINK) {
        for link in value.to_str()?.split(',') {
            let mut parts = link.split(';');
            let url = parts.next().unwrap().trim();
            if parts.any(|p| matches!(p.trim(), "rel=\"next\"" | "rel=next")) {
                let url = reqwest::Url::parse(url.trim_matches(['<', '>']))?;
                let page = url
                    .query_pairs()
                    .find(|(key, _)| key == "page")
                    .context("Missing next page number")?
                    .1
                    .parse()?;
                return Ok(Some(page));
            }
        }
    }
    Ok(None)
}

pub async fn available(paths: &Paths, selected: Channel, force: bool) -> Result<Catalog> {
    let (api, key) = source(selected != Channel::Stable);
    catalog(paths, selected, force, api, key).await
}

async fn catalog(
    paths: &Paths,
    selected: Channel,
    force: bool,
    api: &str,
    key: &str,
) -> Result<Catalog> {
    let path = paths.cache().join(key);
    let hit = cached::<Pages>(&path);
    if !force
        && hit
            .as_ref()
            .is_some_and(|(pages, t)| fresh(*t) && !pages.incomplete())
    {
        let (pages, t) = hit.unwrap();
        return filtered(selected, pages.releases(), t, None, false);
    }
    let client = client()?;
    let mut rows = vec![];
    let mut page = 1;
    let request: Result<()> = async {
        // Bound even a malicious sequence of increasing page numbers.
        for _ in 0..100 {
            let response = get(paths, &client, &format!("{api}?per_page=100&page={page}"))
                .send()
                .await?
                .error_for_status()?;
            let next = next_page(response.headers());
            rows.extend(response.json::<Vec<Release>>().await?);
            let Some(n) = next? else {
                return Ok(());
            };
            ensure!(n > page, "Repeated GitHub page {n}");
            page = n;
        }
        bail!("GitHub pagination limit exceeded")
    }
    .await;
    if let Err(err) = request {
        let err = err.context(format!("GitHub releases page {page}"));
        let warning = Some(format!("{err:#}"));
        if let Some((pages, t)) = hit {
            let incomplete = pages.incomplete();
            return filtered(selected, pages.releases(), t, warning, incomplete);
        }
        if rows.is_empty() {
            return Err(err);
        }
        return filtered(selected, rows, SystemTime::now(), warning, true);
    }
    // Publish atomically only once the entire source has been retrieved.
    let pages = Pages::Complete { releases: rows };
    save(&path, serde_json::to_vec(&pages)?)?;
    filtered(selected, pages.releases(), SystemTime::now(), None, false)
}

fn filtered(
    selected: Channel,
    releases: Vec<Release>,
    timestamp: SystemTime,
    warning: Option<String>,
    incomplete: bool,
) -> Result<Catalog> {
    let mut sizes = HashMap::new();
    let mut ids = Vec::new();
    let mut notes = HashMap::new();
    for r in releases {
        if r.tag_name.ends_with("-mono")
            || !channel(&r.tag_name).eq_ignore_ascii_case(selected.label())
        {
            continue;
        }
        for id in [r.tag_name.clone(), format!("{}-mono", r.tag_name)] {
            if let Ok(editor) = r.metadata(&filename(&id, false)?) {
                let export = r.metadata(&filename(&id, true)?).ok();
                sizes.insert(id.clone(), [editor.size, export.and_then(|a| a.size)]);
                ids.push(id)
            }
        }
        notes.insert(r.tag_name, r.notes);
    }
    ids.sort_by(|a, b| super::version::compare(a, b, true));
    ids.dedup();
    Ok(Catalog {
        sizes,
        ids,
        notes,
        timestamp,
        warning,
        incomplete,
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
    ids.sort_by(|a, b| super::version::compare(a, b, true));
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

#[cfg(test)]
mod tests;
