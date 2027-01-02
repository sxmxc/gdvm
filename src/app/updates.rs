use super::*;
use crate::core::{
    github::{Catalog, Notes},
    version::{Upgrade, Version},
};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Updates {
    pub catalogs: HashMap<Channel, Catalog>,
    pub choice: usize,
    pub target: Option<String>,
    pub make_default: bool,
    pub notes: String,
    pub url: Option<String>,
}

impl App {
    pub fn update_channel(&self, id: &str) -> Option<Channel> {
        let entry = self.entry(id)?;
        if entry.problem.is_some() || entry.build.as_ref()?.custom {
            return None;
        }
        Channel::for_id(id)
    }

    pub fn update_catalog(&self, id: &str) -> Option<&Catalog> {
        self.updates.catalogs.get(&self.update_channel(id)?)
    }

    pub fn candidates(&self, id: &str) -> Vec<(Upgrade, &str)> {
        let Some(catalog) = self.update_catalog(id) else {
            return vec![];
        };
        let Some(current) = Version::parse(id) else {
            return vec![];
        };
        // The platform-filtered catalog is newest first. Keep a maintenance
        // release visible even when a newer series or major version exists.
        let mut best = BTreeMap::new();
        for next in &catalog.ids {
            if next.ends_with("-mono") == id.ends_with("-mono")
                && let Some(kind) = Version::parse(next).and_then(|v| current.upgrade(v))
                && !best.contains_key(&kind)
                && self.entry(next).is_none()
            {
                best.insert(kind, next.as_str());
            }
        }
        best.into_iter().collect()
    }

    pub fn update_summary(&self, id: &str) -> String {
        let Some(catalog) = self.update_catalog(id) else {
            return "[U] Check for updates".into();
        };
        match self.candidates(id).first() {
            Some((_, next)) if catalog.stale() => format!("[U] stale · {next}"),
            None if catalog.stale() => "[U] Refresh stale catalog".into(),
            Some((kind, next)) => format!("[U] {kind:?} {next}"),
            None => "[U] No new builds".into(),
        }
    }

    pub(super) fn show_updates(&mut self, force: bool) -> Option<Job> {
        let id = self.selected()?.to_owned();
        let Some(channel) = self.update_channel(&id) else {
            self.report("Updates require a working official editor.".into(), true);
            return None;
        };
        self.updates.choice = 0;
        self.updates.target = None;
        if self.modal.is_none() {
            self.open(Modal::Updates);
        }
        (force || self.update_catalog(&id).is_none_or(Catalog::stale))
            .then_some(Job::Releases(channel, force))
    }

    pub(super) fn show_notes(&mut self, id: &str) {
        let notes: Notes = Channel::for_id(id)
            .and_then(|c| self.updates.catalogs.get(&c))
            .map(|catalog| catalog.notes(id))
            .unwrap_or_default();
        self.updates.notes = notes.text(id);
        self.updates.url = notes.page(id);
        if self.modal.is_some() {
            self.close();
        }
        self.open(Modal::Notes);
    }

    pub(super) fn choose_update(&mut self, notes: bool) {
        let Some(id) = self.dialog_id.as_deref() else {
            return;
        };
        let Some(&(_, target)) = self.candidates(id).get(self.updates.choice) else {
            return;
        };
        let target = target.to_owned();
        if notes {
            self.show_notes(&target);
        } else {
            self.updates.target = Some(target);
            self.close();
            self.open(Modal::ReviewUpdate);
        }
    }

    pub fn update_review(&self) -> String {
        let id = self.dialog_id.as_deref().unwrap_or_default();
        let next = self.updates.target.as_deref().unwrap_or_default();
        let global = self.global.as_deref().unwrap_or("None");
        let mut text = format!(
            "{id} → {next}\nKeep both editors. All pins stay unchanged.\nGlobal default · {global} (optional change on the next screen)"
        );
        if self.update_catalog(id).is_some_and(Catalog::stale) {
            text.push_str("\nWarning · stale or incomplete release catalog.");
        }
        let pins = self.projects.dependencies(id);
        text.push_str(&format!(
            "\n\nKnown projects pinned to {id} · {}",
            pins.len()
        ));
        for p in pins {
            text.push_str(&format!(
                "\n{} · {} · {}",
                p.meta.name,
                p.source(None),
                self.paths.display_path(&p.path)
            ));
        }
        if self.local.as_deref() == Some(id)
            && let Some(dir) = &self.pin_dir
        {
            text.push_str(&format!(
                "\nCurrent pin · {}",
                self.paths.display_path(&dir.join(".godot-version"))
            ));
        }
        let unpinned: Vec<_> = self
            .projects
            .rows
            .iter()
            .filter(|p| p.pin.is_none() && p.error.is_none())
            .collect();
        text.push_str(&format!(
            "\n\nKnown projects following the global default · {}",
            unpinned.len()
        ));
        for p in unpinned {
            text.push_str(&format!(
                "\n{} · {}",
                p.meta.name,
                self.paths.display_path(&p.path)
            ));
        }
        if self.projects.incomplete || self.projects.scanning() || self.projects.readonly {
            text.push_str("\nProject list may be incomplete.");
        }
        text
    }
}
