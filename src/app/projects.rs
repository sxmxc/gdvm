use super::*;
use crate::core::{
    github,
    projects::{self, Project, Registry, Scan},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub struct Projects {
    pub registry: Registry,
    pub rows: Vec<Project>,
    pub current: Option<PathBuf>,
    pub readonly: bool,
    pub incomplete: bool,
    pub scan: Option<JoinHandle<Scan>>,
    stop: Arc<AtomicBool>,
    rescan: Option<bool>,
    load_known: bool,
    running_roots: bool,
    pub subject: Option<Project>,
    pub detected: Option<Project>,
    pub choice: usize,
    pub engine: Option<String>,
    pub locating: bool,
}
impl Projects {
    pub fn get(&self, path: &str) -> Option<&Project> {
        self.rows.iter().find(|p| p.path.to_str() == Some(path))
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed)
    }
    pub fn refresh(&mut self, roots: bool) {
        self.stop();
        self.rescan = Some(roots || self.running_roots || self.rescan == Some(true))
    }
    pub fn scanning(&self) -> bool {
        self.scan.is_some() || self.rescan.is_some()
    }
    fn sort(&mut self) {
        self.rows
            .sort_by_cached_key(|p| (p.meta.name.to_lowercase(), p.path.clone()))
    }
    pub fn dependencies(&self, id: &str) -> Vec<&Project> {
        self.rows
            .iter()
            .filter(|p| p.pin.as_ref().is_some_and(|(_, engine)| engine == id))
            .collect()
    }
}
impl App {
    pub fn init_projects(&mut self) {
        let paths = &self.paths;
        match Registry::load(paths) {
            Ok(reg) => self.projects.registry = reg,
            Err(e) => {
                self.projects.readonly = true;
                self.report(
                    format!("Cannot read projects.toml · registry read-only · {e:#}"),
                    true,
                );
            }
        }
        let paths = &self.paths;
        for reg in &self.projects.registry.projects {
            let mut project = Project {
                path: reg.path.clone(),
                error: Some("Checking project…".into()),
                ..Default::default()
            };
            project.meta.name = reg
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            self.projects.rows.push(project);
        }
        self.projects.incomplete =
            !paths.settings.discovery.startup && !paths.settings.discovery.roots.is_empty();
        self.projects.load_known = !self.projects.rows.is_empty();
        self.add_current();
        self.projects.sort();
        self.projects.refresh(self.paths.settings.discovery.startup)
    }
    fn add_current(&mut self) {
        if let Some(dir) = &self.projects.current
            && !self.projects.registry.excluded(dir)
        {
            self.projects.rows.retain(|p| !projects::same(&p.path, dir));
            self.projects.rows.push(Project::inspect(&self.paths, dir));
        }
    }
    pub async fn poll_projects(&mut self) {
        if self.quitting {
            self.projects.stop();
            return;
        }
        if let Some(task) = &self.projects.scan {
            if !task.is_finished() {
                return;
            }
            let checked_roots = std::mem::take(&mut self.projects.running_roots);
            let result = self.projects.scan.take().unwrap().await;
            if !self.projects.stop.load(Ordering::Relaxed) {
                match result {
                    Err(e) => {
                        self.projects.incomplete = true;
                        self.report(format!("Discovery failed · {e}"), true)
                    }
                    Ok(scan) => {
                        let selected = self.selected().map(str::to_owned);
                        self.projects.incomplete =
                            scan.incomplete || (!checked_roots && self.projects.incomplete);
                        let dependent = if self.modal == Some(Modal::Dependencies) {
                            self.projects
                                .dependencies(self.dialog_id.as_deref().unwrap_or_default())
                                .get(self.projects.choice)
                                .map(|p| p.path.clone())
                        } else {
                            None
                        };
                        if self.projects.registry != scan.registry {
                            if !self.projects.readonly
                                && let Err(e) = scan.registry.save(&self.paths)
                            {
                                self.report(format!("Cannot save projects · {e:#}"), true)
                            }
                            self.projects.registry = scan.registry;
                        }
                        self.projects.rows = scan.projects;
                        self.projects.sort();
                        if let Some(path) = dependent {
                            self.projects.choice = self
                                .projects
                                .dependencies(self.dialog_id.as_deref().unwrap_or_default())
                                .iter()
                                .position(|p| p.path == path)
                                .unwrap_or(0);
                        }
                        if self.page == Page::Projects {
                            self.restore_row(selected.as_deref())
                        }
                    }
                }
            }
        }
        if let Some(roots) = self.projects.rescan.take() {
            let mut paths = self.paths.clone();
            let roots = if std::mem::take(&mut self.projects.load_known) {
                self.projects.rescan = Some(roots);
                paths.settings.discovery.godot = false;
                false
            } else {
                roots
            };
            self.projects.running_roots = roots;
            let registry = self.projects.registry.clone();
            let bins = self
                .builds
                .iter()
                .filter_map(|e| e.build.as_ref().map(|b| b.binary.clone()))
                .collect::<Vec<_>>();
            self.projects.stop = Arc::default();
            let stop = self.projects.stop.clone();
            self.projects.scan = Some(tokio::task::spawn_blocking(move || {
                let dirs = projects::godot_dirs(&paths, bins.into_iter());
                Scan::run(&paths, registry, dirs, roots, &stop)
            }))
        }
    }
    pub fn restore_row(&mut self, selected: Option<&str>) {
        let ids = self.ids();
        self.row = ids
            .iter()
            .position(|s| Some(*s) == selected)
            .unwrap_or_else(|| self.row.min(ids.len().saturating_sub(1)));
        self.scroll = self.scroll.min(self.row)
    }
    pub fn remember(&mut self, path: Option<PathBuf>) {
        if self.paths.settings.discovery.remember
            && let Some(path) = path
            && !self.projects.registry.excluded(&path)
        {
            self.change_registry(None, Some(path));
        }
    }
    fn change_registry(&mut self, old: Option<PathBuf>, new: Option<PathBuf>) -> bool {
        if self.projects.readonly {
            self.report(
                "Repair projects.toml and restart to change registrations.".into(),
                true,
            );
            return false;
        }
        let mut reg = self.projects.registry.clone();
        if let Some(path) = &old {
            reg.forget(path)
        }
        if let Some(path) = &new {
            reg.register(path)
        }
        if reg != self.projects.registry {
            if let Err(e) = reg.save(&self.paths) {
                self.report(format!("Cannot save projects.toml · {e:#}"), true);
                return false;
            }
            self.projects.registry = reg;
            if let Some(path) = old {
                self.projects.rows.retain(|p| p.path != path);
                self.cancel_launch(&path);
            }
            self.projects.refresh(false);
        }
        true
    }
    pub fn record_launch(&mut self, path: &std::path::Path, at: i64) {
        let Some(reg) = self
            .projects
            .registry
            .projects
            .iter_mut()
            .find(|r| projects::same(&r.path, path))
        else {
            return;
        };
        if reg.last_launch >= Some(at) {
            return;
        }
        reg.last_launch = Some(at);
        // A discovery snapshot started before the launch must not erase it.
        if self.projects.scanning() {
            self.projects.refresh(false);
        }
        if !self.projects.readonly
            && let Err(e) = self.projects.registry.save(&self.paths)
        {
            self.report(format!("Cannot save launch history · {e:#}"), true);
        }
    }
    pub fn last_launch(&self, p: &Project) -> String {
        self.projects
            .registry
            .projects
            .iter()
            .find(|r| projects::same(&r.path, &p.path))
            .and_then(|r| r.last_launch)
            .and_then(|s| time::OffsetDateTime::from_unix_timestamp(s).ok())
            .map(|t| format!("{} {:02}:{:02} UTC", t.date(), t.hour(), t.minute()))
            .unwrap_or_else(|| "Unknown".into())
    }
    pub fn selected_project(&self) -> Option<&Project> {
        self.projects.get(self.selected()?)
    }
    pub fn usable(&self, id: &str) -> bool {
        self.entry(id)
            .is_some_and(|e| e.problem.is_none() && e.build.is_some())
    }
    pub fn compatibility(&self, p: &Project, id: &str) -> Option<String> {
        p.meta.warning(
            id,
            self.entry(id)
                .and_then(|e| e.build.as_ref())
                .is_some_and(|b| b.custom),
        )
    }
    pub fn project_status(&self, p: &Project) -> String {
        if p.missing {
            return "Missing project".into();
        }
        if p.error.is_some() {
            return "Invalid project".into();
        }
        let Some(id) = p.engine(self.global.as_deref()) else {
            return "No engine".into();
        };
        if let Some(i) = self.downloads.find(id, false)
            && !self.usable(id)
        {
            return i.stage().into();
        }
        if self.entry(id).is_none() {
            return "Missing editor".into();
        }
        if !self.usable(id) {
            return "Unavailable".into();
        }
        if self.compatibility(p, id).is_some() {
            return "Mismatch".into();
        }
        "Ready".into()
    }
    pub fn choices(&self) -> Vec<&str> {
        self.builds
            .iter()
            .filter(|e| e.problem.is_none())
            .map(|e| e.id.as_str())
            .collect()
    }
    pub(super) fn project_key(&mut self, key: KeyCode) -> Option<Job> {
        match key {
            KeyCode::Char('f') => {
                if !self.projects.running_roots && self.projects.rescan != Some(true) {
                    self.projects.refresh(true)
                }
                return Some(Job::Refresh);
            }
            KeyCode::Char('r') => {
                self.projects.locating = false;
                self.projects.detected = None;
                self.open(Modal::ProjectPath);
                if let Some(dir) = &self.projects.current {
                    self.inputs[0] = InputState::new(dir.to_string_lossy())
                }
                return None;
            }
            _ => (),
        }
        let p = self.selected_project()?.clone();
        self.projects.subject = Some(p.clone());
        let id = p.engine(self.global.as_deref()).map(str::to_owned);
        match key {
            KeyCode::Char('P') => self.open(Modal::Paths),
            KeyCode::Enter
                if !p.missing
                    && (p.error.is_some()
                        || id
                            .as_deref()
                            .is_some_and(|s| self.entry(s).is_some() && !self.usable(s))) =>
            {
                self.open(Modal::Paths)
            }
            KeyCode::Char('d') => self.open(Modal::Forget),
            KeyCode::Enter | KeyCode::Char('L') if p.missing => {
                self.projects.locating = true;
                self.projects.detected = None;
                self.open(Modal::ProjectPath)
            }
            KeyCode::Char('o') => {
                return Some(Job::Directory {
                    path: p.path,
                    project: true,
                });
            }
            KeyCode::Char('O') if !p.missing => return Some(Job::Folder(self.desktop?, p.path)),
            _ if p.error.is_some() => self.report(p.error?, true),
            KeyCode::Char('u') if p.owns_pin() => self.open(Modal::ProjectUnpin),
            KeyCode::Char('l' | 'w') | KeyCode::Enter if id.is_none() || key != KeyCode::Enter => {
                let choices = self.choices();
                if choices.is_empty() {
                    self.report("Install or register a working editor first.".into(), true);
                    return None;
                }
                self.projects.choice = choices
                    .iter()
                    .position(|s| Some(*s) == id.as_deref())
                    .or_else(|| {
                        choices.iter().position(|s| {
                            self.compatibility(&p, s).is_none() && github::channel(s) != "CUSTOM"
                        })
                    })
                    .unwrap_or(0);
                self.open(if key == KeyCode::Char('l') {
                    Modal::ChoosePin
                } else {
                    Modal::OpenWith
                })
            }
            KeyCode::Char('t') => {
                let id = id?;
                if self.usable(&id) && self.entry(&id)?.build.as_ref().is_some_and(|b| !b.custom) {
                    return self.preview_download(id, true);
                }
                self.report("Templates require a working official editor.".into(), true)
            }
            KeyCode::Char('R' | 'g') | KeyCode::Enter => {
                let game = key == KeyCode::Char('g');
                let Some(id) = id else {
                    self.report("Choose a project pin or global default first.".into(), true);
                    return None;
                };
                if self.usable(&id) {
                    if key == KeyCode::Char('R') {
                        return None;
                    }
                    if self.compatibility(&p, &id).is_some() {
                        self.projects.engine = Some(id);
                        self.open(if game {
                            Modal::RunWarning
                        } else {
                            Modal::OpenWarning
                        })
                    } else {
                        return Some(Job::OpenProject {
                            project: Box::new(p),
                            id,
                            mode: if game { Mode::Game } else { Mode::Editor },
                        });
                    }
                } else if self.entry(&id).is_some() {
                    self.report(format!("{id} unavailable · check Installed [P]"), true)
                } else if game {
                    self.report(format!("Missing editor {id} · [Enter] Review setup"), true)
                } else if github::channel(&id) == "CUSTOM" || key == KeyCode::Char('R') {
                    self.open(Modal::Register);
                    self.inputs[0] = InputState::new(id);
                    self.focus = FocusState::intent(["dialog", REGISTER_FIELDS[1]]);
                } else {
                    let job = self.preview_download(id, false);
                    self.open_after = self
                        .compatibility(&p, p.engine(self.global.as_deref())?)
                        .is_none();
                    self.setup = Some(p);
                    return job;
                }
            }
            _ => (),
        }
        None
    }

    pub(super) fn accept_project(&mut self, modal: Modal) -> Option<Job> {
        match modal {
            Modal::ProjectPath => {
                let Some(p) = self.projects.detected.take() else {
                    return Some(Job::InspectProject(self.inputs[0].value().into()));
                };
                let old = if self.projects.locating {
                    Some(self.projects.subject.as_ref()?.path.clone())
                } else {
                    None
                };
                if self.change_registry(old, Some(p.path.clone())) {
                    self.close();
                    self.projects
                        .rows
                        .retain(|other| !projects::same(&other.path, &p.path));
                    let path = p.path.clone();
                    self.projects.rows.push(p);
                    self.projects.sort();
                    self.clear_filters();
                    self.restore_row(path.to_str());
                    self.report("Project registered".into(), false)
                }
            }
            Modal::Forget => {
                let path = self.projects.subject.as_ref()?.path.clone();
                self.close();
                if self.change_registry(Some(path), None) {
                    self.restore_row(None);
                    self.report("Project forgotten · files unchanged".into(), false)
                }
            }
            Modal::ChoosePin | Modal::OpenWith => {
                let id = self.choices().get(self.projects.choice)?.to_string();
                let p = self.projects.subject.clone()?;
                self.close();
                self.projects.engine = Some(id.clone());
                if modal == Modal::ChoosePin {
                    self.open(Modal::ProjectPin)
                } else if self.compatibility(&p, &id).is_some() {
                    self.open(Modal::OverrideWarning)
                } else {
                    return Some(Job::OpenProject {
                        project: Box::new(p),
                        id,
                        mode: Mode::OpenWith,
                    });
                }
            }
            Modal::OpenWarning | Modal::RunWarning | Modal::OverrideWarning => {
                self.close();
                return Some(Job::OpenProject {
                    project: Box::new(self.projects.subject.clone()?),
                    id: self.projects.engine.clone()?,
                    mode: match modal {
                        Modal::OverrideWarning => Mode::OpenWith,
                        Modal::RunWarning => Mode::Game,
                        _ => Mode::Editor,
                    },
                });
            }
            Modal::ProjectPin | Modal::ProjectUnpin => {
                let p = self.projects.subject.clone()?;
                self.close();
                self.cancel_launch(&p.path);
                return Some(Job::ProjectPin {
                    project: Box::new(p),
                    id: if modal == Modal::ProjectPin {
                        self.projects.engine.clone()
                    } else {
                        None
                    },
                });
            }
            Modal::Root => return Some(Job::InspectRoot(self.inputs[0].value().into())),
            Modal::Dependencies => {
                let path = self
                    .projects
                    .dependencies(self.selected()?)
                    .get(self.projects.choice)?
                    .path
                    .clone();
                self.close();
                self.update(Msg::Tab(Page::Projects));
                self.clear_filters();
                self.restore_row(path.to_str());
            }
            _ => self.close(),
        }
        None
    }
}
