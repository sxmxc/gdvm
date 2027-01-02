use super::*;
use crate::core::{
    paths,
    storage::{Inventory, Kind, Part},
    version,
};
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
pub struct History {
    pub favorites: HashSet<String>,
    pub launches: HashMap<String, i64>,
}
impl History {
    fn file(paths: &Paths) -> PathBuf {
        paths.root.join("builds.json")
    }
    pub fn load(paths: &Paths) -> Result<Self> {
        let file = Self::file(paths);
        if !file.try_exists()? {
            return Ok(Self::default());
        }
        Ok(serde_json::from_slice(&std::fs::read(file)?)?)
    }
    fn save(&self, paths: &Paths) -> Result<()> {
        paths::save(&Self::file(paths), serde_json::to_vec(self)?)
    }
}

#[derive(Default)]
pub struct LibraryView {
    pub history: History,
    pub inventory: Inventory,
    pub choice: usize,
    pub extras: HashSet<char>,
    pub draft: Criteria,
    pub measuring: Option<JoinHandle<Result<Inventory>>>,
    pub measured: bool,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Default,
    Version,
    Installed,
    Launch,
    Size,
}
impl Sort {
    pub const ALL: [Self; 5] = [
        Self::Default,
        Self::Version,
        Self::Installed,
        Self::Launch,
        Self::Size,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Version => "Version",
            Self::Installed => "Install date",
            Self::Launch => "Last launch",
            Self::Size => "Size",
        }
    }
}
pub const STATES: [&str; 6] = [
    "Installed",
    "Missing templates",
    "Update available",
    "Custom",
    "Favorite",
    "No known project references",
];
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub struct Criteria {
    pub flags: [bool; 6],
    pub sort: Sort,
}
impl Criteria {
    pub fn summary(&self) -> String {
        let mut labels: Vec<_> = ["Installed", "No tpl", "Update", "Custom", "Fav", "No refs"]
            .into_iter()
            .zip(self.flags)
            .filter_map(|(name, on)| on.then_some(name))
            .collect();
        if self.sort != Sort::Default {
            labels.push(self.sort.label())
        }
        labels.join(" · ")
    }
    pub fn rows(&self) -> Vec<String> {
        STATES
            .iter()
            .zip(self.flags)
            .map(|(name, on)| format!("[{}] {name}", if on { "x" } else { " " }))
            .chain(Sort::ALL.map(|sort| {
                format!(
                    "({}) Sort · {}{}",
                    if self.sort == sort { "●" } else { " " },
                    sort.label(),
                    match sort {
                        Sort::Default => "",
                        Sort::Size => " · largest first",
                        _ => " · newest first",
                    }
                )
            }))
            .collect()
    }
}

impl App {
    pub fn references_unknown(&self) -> bool {
        self.projects.incomplete
            || self.projects.scanning()
            || self.projects.readonly
            || self.pin_unknown
            || self.projects.rows.iter().any(|p| p.error.is_some())
    }
    pub fn no_references(&self, id: &str) -> bool {
        !self.references_unknown()
            && self.local.as_deref() != Some(id)
            && !self
                .projects
                .rows
                .iter()
                .any(|p| p.engine(self.global.as_deref()) == Some(id))
    }
    pub(super) fn filter_ids(&self, ids: &mut Vec<&str>) {
        let criteria = self.filter().criteria;
        if criteria == Criteria::default() {
            return;
        }
        let [installed, missing, updates, custom, favorite, unused] = criteria.flags;
        ids.retain(|&id| {
            let entry = self.entry(id);
            (!installed || entry.is_some())
                && (!missing
                    || entry.is_some_and(|e| e.build.as_ref().is_some_and(|b| !b.custom))
                        && self.templates(id) == TemplateStatus::Missing)
                && (!custom || entry.is_some_and(|e| e.build.as_ref().is_some_and(|b| b.custom)))
                && (!favorite || self.view.history.favorites.contains(id))
                && (!unused || entry.is_some() && self.no_references(id))
                && (!updates || !self.candidates(id).is_empty())
        });
        use std::cmp::Reverse;
        match criteria.sort {
            Sort::Default => (),
            Sort::Version => ids.sort_by(|a, b| version::compare(a, b, true)),
            Sort::Installed => ids.sort_by_key(|id| {
                Reverse(self.entry(id).and_then(|e| e.build.as_ref()?.installed_at))
            }),
            Sort::Launch => ids.sort_by_key(|id| Reverse(self.view.history.launches.get(*id))),
            Sort::Size => ids.sort_by_key(|id| Reverse(self.view.inventory.sizes.get(*id))),
        }
    }
    pub fn sort_value(&self, id: &str) -> Option<String> {
        let date = match self.filter().criteria.sort {
            Sort::Size => {
                return Some(
                    self.view
                        .inventory
                        .sizes
                        .get(id)
                        .map_or("—".into(), |n| ui::size(*n)),
                );
            }
            Sort::Installed => self.entry(id).and_then(|e| e.build.as_ref()?.installed_at),
            Sort::Launch => self.view.history.launches.get(id).copied(),
            _ => return None,
        };
        Some(
            date.and_then(|n| time::OffsetDateTime::from_unix_timestamp(n).ok())
                .map_or("—".into(), |t| t.date().to_string()),
        )
    }
    pub(super) fn change_history(&mut self, id: String, at: Option<i64>) {
        let selected = self.selected().map(str::to_owned);
        let result = (|| -> Result<History> {
            let mut history = History::load(&self.paths)?;
            if let Some(at) = at {
                let last = history.launches.entry(id).or_default();
                *last = (*last).max(at);
            } else if !history.favorites.remove(&id) {
                history.favorites.insert(id);
            }
            history.save(&self.paths)?;
            Ok(history)
        })();
        match result {
            Ok(h) => self.view.history = h,
            Err(e) => self.report(format!("Cannot save build history · {e:#}"), true),
        }
        self.restore_row(selected.as_deref());
    }
    pub(super) fn invalidate_sizes(&mut self) {
        self.view.measured = false;
        self.view.measuring = None;
    }
    pub(super) async fn poll_sizes(&mut self) {
        if self
            .view
            .measuring
            .as_ref()
            .is_some_and(|t| t.is_finished())
        {
            let result = self
                .view
                .measuring
                .take()
                .unwrap()
                .await
                .unwrap_or_else(|e| Err(e.into()));
            self.view.measured = true;
            match result {
                Ok(inv) => self.set_inventory(inv),
                Err(e) => self.report(format!("Cannot measure storage · {e:#}"), true),
            }
        }
        if !self.view.measured
            && self.view.measuring.is_none()
            && self.filter().criteria.sort == Sort::Size
            && self.progress.is_none()
        {
            let paths = self.paths.clone();
            self.view.measuring =
                Some(tokio::task::spawn_blocking(move || Inventory::scan(&paths)));
        }
    }
    pub(super) fn set_inventory(&mut self, inv: Inventory) {
        let selected = self.selected().map(str::to_owned);
        self.view.inventory = inv;
        self.view.measured = true;
        self.view.measuring = None;
        self.restore_row(selected.as_deref());
    }
    pub(super) fn inspect_removal(&mut self, id: String) -> Option<Job> {
        self.references = None;
        self.view.extras.clear();
        self.open(Modal::Delete);
        self.dialog_id = Some(id.clone());
        Some(Job::InspectRemoval {
            id,
            known: self.projects.rows.iter().map(|p| p.path.clone()).collect(),
            incomplete: self.references_unknown(),
            cancelled: Default::default(),
        })
    }
    pub fn components(&self) -> impl Iterator<Item = &Part> {
        self.view.inventory.parts.iter().filter(|p| {
            Some(&p.id) == self.dialog_id.as_ref()
                && p.kind != Kind::Editor
                && !p.protected
                && self
                    .entry(&p.id)
                    .and_then(|e| e.build.as_ref())
                    .is_some_and(|b| !b.custom)
        })
    }
    pub fn removal_parts(&self) -> Vec<Part> {
        let mut parts: Vec<_> = self
            .components()
            .filter(|p| self.view.extras.contains(&p.kind.key()))
            .cloned()
            .collect();
        if let Some(editor) = self
            .view
            .inventory
            .parts
            .iter()
            .find(|p| Some(&p.id) == self.dialog_id.as_ref() && p.kind == Kind::Editor)
        {
            parts.push(editor.clone());
        }
        parts
    }
    pub(super) fn review_storage(&mut self) -> Option<Job> {
        let part = self.view.inventory.parts.get(self.view.choice)?.clone();
        if part.protected || self.downloads.busy() {
            return None;
        }
        self.close();
        if part.kind == Kind::Editor {
            return self.inspect_removal(part.id);
        }
        self.open(Modal::Cleanup);
        self.dialog_id = Some(part.id);
        None
    }
}
