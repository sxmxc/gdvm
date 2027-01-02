pub mod downloads;
mod job;
pub mod library;
pub mod palette;
mod projects;
pub mod settings;
mod updates;
use job::{Job, Outcome};

use crate::{
    core::{
        github::{Channel, PinState},
        installer::Progress,
        launch::Mode,
        library::Entry,
        paths::{LayoutChoice, Paths, PinReferences, ThemeChoice},
        projects::Project,
        templates::TemplateStatus,
    },
    ui,
};
use anyhow::Result;
use crossterm::{
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, Event as CtEvent, KeyCode, KeyEventKind,
    },
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{Terminal, backend::CrosstermBackend};
use ratcn::{
    InputState,
    runtime::{Event, EventResult, FocusState, ModalState, Ratcn},
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::stdout,
    time::{Duration, Instant},
};
use std::{path::PathBuf, time::SystemTime};
use tokio::{sync::mpsc, task::JoinHandle};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Installed,
    Available,
    Projects,
    Settings,
}
impl Page {
    fn next(self, forward: bool) -> Self {
        let pages = [
            Self::Installed,
            Self::Available,
            Self::Projects,
            Self::Settings,
        ];
        pages[(self as usize + if forward { 1 } else { 3 }) % 4]
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    #[default]
    All,
    Standard,
    Mono,
}
impl Flavor {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Standard => "Standard",
            Self::Mono => ".NET/Mono",
        }
    }
    fn next(self) -> Self {
        match self {
            Self::All => Self::Standard,
            Self::Standard => Self::Mono,
            Self::Mono => Self::All,
        }
    }
}

#[derive(Copy, Clone, PartialEq)]
pub enum Modal {
    Storage,
    Cleanup,
    Criteria,
    Palette,
    Global,
    Help,
    Notes,
    Updates,
    ReviewUpdate,
    Register,
    Clear,
    Delete,
    Filter,
    Conflict,
    Pin,
    Unpin,
    Paths,
    Download,
    Downloads,
    CancelDownload,
    Quit,
    Discovery,
    Root,
    ProjectPath,
    Forget,
    ChoosePin,
    OpenWith,
    ProjectPin,
    ProjectUnpin,
    OpenWarning,
    RunWarning,
    OverrideWarning,
    Dependencies,
}
impl Modal {
    pub fn confirmation(self) -> bool {
        matches!(
            self,
            Self::Delete
                | Self::Cleanup
                | Self::Clear
                | Self::Global
                | Self::Conflict
                | Self::Pin
                | Self::Unpin
                | Self::Download
                | Self::ReviewUpdate
                | Self::CancelDownload
                | Self::Quit
                | Self::Forget
                | Self::ProjectPin
                | Self::ProjectUnpin
                | Self::OpenWarning
                | Self::RunWarning
                | Self::OverrideWarning
        )
    }
}

pub enum Msg {
    Focus(FocusState),
    Toggle(char),
    DialogAction(char),
    Choice(usize),
    Tab(Page),
    Action(char),
    Setting(usize, InputState),
    Category(usize),
    CategoryCursor(usize),
    Picker(Option<&'static str>),
    Cursor(usize),
    Layout(usize),
    Menu(bool),
    MenuCursor(char),
    Execute(char),
    Channel(usize),
    Theme(usize),
    Command(bool),
    DiscardArchives(bool),
    Move(usize, usize),
    Edit(usize, InputState),
    ScrollDialog(u16),
    Close,
    Accept,
}
pub const REGISTER_FIELDS: [&str; 3] = [
    "Version ID",
    "Executable path",
    "Template directory (optional)",
];

#[derive(Default)]
pub struct Filter {
    pub criteria: library::Criteria,
    pub query: String,
    pub flavor: Flavor,
}

pub struct Notice {
    pub message: String,
    pub error: bool,
    since: Instant,
}

pub struct App {
    pub view: library::LibraryView,
    pub pin_unknown: bool,
    pub paths: Paths,
    pub startup_dir: PathBuf,
    pub desktop: Option<crate::core::desktop::Desktop>,
    pub builds: Vec<Entry>,
    pub releases: Vec<String>,
    pub page: Page,
    pub channel: Channel,
    pub form: settings::Form,
    pub row: usize,
    pub scroll: usize,
    filters: [Filter; 4],
    positions: [(Option<String>, usize, usize); 4],
    pub downloads: downloads::Downloads,
    pub projects: projects::Projects,
    pub updates: updates::Updates,
    pub install_editor: bool,
    pub install_templates: bool,
    pub open_after: bool,
    pub setup: Option<Project>,
    pub catalog_loading: bool,
    library_revision: u64,
    followups: VecDeque<(Project, String)>,
    pub dialog_id: Option<String>,
    pub catalog_time: Option<SystemTime>,
    pub catalog_failed: bool,
    pub pin_dir: Option<PathBuf>,
    pub pin_raw: Option<String>,
    pub pin_state: PinState,
    pub catalog_incomplete: bool,
    pub references: Option<PinReferences>,
    pub affected: Vec<Project>,
    pub conflict: Option<PathBuf>,
    pub preview: Option<job::Preview>,
    pub dialog_error: Option<(usize, String)>,
    pub dialog_scroll: u16,
    active: Option<Job>,
    editors: Vec<crate::core::launch::Editor>,
    pub quitting: bool,
    pub activity: VecDeque<String>,
    pub log_offset: Option<usize>,
    pub operation: String,
    pub damaged_templates: HashSet<String>,
    pub global: Option<String>,
    pub local: Option<String>,
    pub cache: u64,
    pub focus: FocusState,
    pub menu: bool,
    pub menu_cursor: Option<char>,
    pub install_paths: bool,
    pub modals: ModalState,
    pub modal: Option<Modal>,
    pub inputs: [InputState; 3],
    pub progress: Option<Progress>,
    pub checks: HashMap<String, String>,
    pub notice: Option<Notice>,
}
impl App {
    pub fn new(mut paths: Paths) -> Self {
        let command = paths.maintain_command();
        let mut app = Self {
            view: Default::default(),
            pin_unknown: false,
            form: settings::Form::new(&paths),
            channel: paths.settings.channel,
            startup_dir: paths.cwd.clone(),
            desktop: crate::core::desktop::Desktop::detect(),
            paths,
            builds: vec![],
            releases: vec![],
            page: Page::Installed,
            row: 0,
            scroll: 0,
            filters: Default::default(),
            positions: Default::default(),
            projects: Default::default(),
            updates: Default::default(),
            downloads: Default::default(),
            install_editor: false,
            install_templates: false,
            open_after: false,
            setup: None,
            catalog_loading: false,
            library_revision: 0,
            followups: Default::default(),
            dialog_id: None,
            catalog_time: None,
            catalog_failed: false,
            pin_dir: None,
            pin_raw: None,
            pin_state: PinState::Unknown,
            catalog_incomplete: false,
            references: None,
            affected: vec![],
            conflict: None,
            preview: None,
            dialog_error: None,
            dialog_scroll: 0,
            active: None,
            editors: vec![],
            quitting: false,
            activity: VecDeque::new(),
            log_offset: None,
            operation: String::new(),
            damaged_templates: Default::default(),
            global: None,
            local: None,
            cache: 0,
            focus: FocusState::intent(["builds"]),
            menu: false,
            menu_cursor: None,
            install_paths: false,
            modals: Default::default(),
            modal: None,
            inputs: Default::default(),
            progress: None,
            checks: Default::default(),
            notice: None,
        };
        app.refresh();
        match library::History::load(&app.paths) {
            Ok(h) => app.view.history = h,
            Err(e) => app.report(format!("Cannot read build history · {e:#}"), true),
        }
        for channel in Channel::ALL {
            if app
                .builds
                .iter()
                .any(|e| app.update_channel(&e.id) == Some(channel))
                && let Some(catalog) = crate::core::github::cached_catalog(&app.paths, channel)
            {
                app.updates.catalogs.insert(channel, catalog);
            }
        }
        app.select_preferred();
        app.init_projects();
        if let Err(err) = command {
            app.report(format!("Godot command · {err:#}"), true);
        }
        app
    }
    pub fn theme(&self) -> ThemeChoice {
        self.form.theme
    }
    pub fn stacked(&self) -> bool {
        self.form.layout == LayoutChoice::Stacked
    }
    pub fn filter(&self) -> &Filter {
        &self.filters[self.page as usize]
    }
    fn filter_mut(&mut self) -> &mut Filter {
        &mut self.filters[self.page as usize]
    }
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.builds.iter().find(|b| b.id == id)
    }
    pub fn templates(&self, id: &str) -> TemplateStatus {
        let status = self
            .entry(id)
            .map_or(TemplateStatus::Missing, |e| e.templates);
        if self.damaged_templates.contains(id)
            && matches!(status, TemplateStatus::Installed | TemplateStatus::Custom)
        {
            TemplateStatus::Damaged
        } else {
            status
        }
    }
    pub fn missing_pin(&self) -> bool {
        self.local
            .as_ref()
            .is_some_and(|id| self.entry(id).is_none_or(|e| e.problem.is_some()))
    }
    pub fn missing_custom(&self) -> bool {
        self.missing_pin() && matches!(self.pin_state, PinState::Custom | PinState::NotFound)
    }
    pub fn broken_pin(&self) -> bool {
        self.local
            .as_deref()
            .and_then(|id| self.entry(id))
            .is_some_and(|e| e.problem.is_some())
    }
    pub fn pin_hint(&self) -> &'static [(Option<char>, &'static str)] {
        if self.broken_pin() {
            return &[(
                None,
                "Pinned editor unavailable · Select its row and press P · [f] Refresh Installed",
            )];
        }
        match self.pin_state {
            PinState::Unknown => &[
                (Some('k'), "[k] Check pinned release on GitHub"),
                (Some('r'), "[r] Register custom"),
            ],
            PinState::Checking => &[(None, "Checking pinned release on GitHub…")],
            PinState::Catalog => &[
                (Some('k'), "[k] Install pin"),
                (None, "Matching build in Available Releases cache"),
            ],
            PinState::Official => &[
                (Some('k'), "[k] Install pin"),
                (None, "Exact release available"),
            ],
            PinState::Custom => &[
                (None, "Missing custom editor"),
                (Some('r'), "[r] Register again"),
            ],
            PinState::NotFound => &[
                (None, "Tag not found"),
                (Some('r'), "[r] Register again"),
                (Some('k'), "[k] Retry"),
            ],
            PinState::Unavailable => &[
                (None, "No platform/edition asset"),
                (Some('k'), "[k] Retry"),
                (Some('r'), "[r] Register again if custom"),
            ],
            PinState::Failed => &[
                (None, "Pin lookup failed"),
                (Some('k'), "[k] Retry"),
                (Some('a'), "[a] Activity"),
                (Some('r'), "[r] Register custom"),
            ],
        }
    }
    pub fn pin_message(&self) -> String {
        self.pin_hint()
            .iter()
            .map(|(_, label)| *label)
            .collect::<Vec<_>>()
            .join(" · ")
    }
    pub fn can_unpin(&self) -> bool {
        self.pin_dir.as_ref() == Some(&self.paths.cwd)
    }
    pub fn editing(&self) -> bool {
        self.page == Page::Settings
            && settings::FIELDS
                .iter()
                .any(|id| self.focus.contains_path([*id]))
    }
    fn settings_focus(&mut self) {
        self.focus = FocusState::intent([settings::CONTROLS[self.form.category][0]]);
    }
    fn traverse_settings(&mut self, forward: bool) {
        let mut fields = vec!["categories"];
        fields.extend_from_slice(settings::CONTROLS[self.form.category]);
        if self.progress.is_none() {
            fields.push("s");
        }
        if self.form.dirty(&self.paths) {
            fields.push("d");
        }
        let at = fields
            .iter()
            .position(|id| self.focus.contains_path([*id]))
            .unwrap_or(0);
        let step = if forward { 1 } else { fields.len() - 1 };
        self.focus = FocusState::intent([fields[(at + step) % fields.len()]]);
    }
    pub fn stage(&self, id: &str) -> Option<&'static str> {
        match self.active.as_ref()? {
            Job::Verify(target) if target == id => Some("Verifying…"),
            _ => None,
        }
    }
    fn select_preferred(&mut self) {
        let preferred = [self.local.as_deref(), self.global.as_deref()]
            .into_iter()
            .flatten()
            .find(|id| self.entry(id).is_some_and(|e| e.problem.is_none()));
        self.row = self
            .ids()
            .iter()
            .position(|id| Some(*id) == preferred)
            .or_else(|| {
                self.ids()
                    .iter()
                    .position(|id| self.entry(id).is_some_and(|e| e.problem.is_none()))
            })
            .unwrap_or(0);
    }
    fn refresh(&mut self) {
        match job::Library::read(&self.paths) {
            Ok(library) => self.apply_library(library),
            Err(err) => self.report(format!("Could not refresh builds · {err:#}"), true),
        }
    }
    fn apply_library(&mut self, library: job::Library) {
        let selected = self.selected().map(str::to_owned);
        for entry in &library.builds {
            if let Some(problem) = &entry.problem {
                self.log(format!(
                    "ERROR  {} · {} · {}",
                    entry.id, problem.label, problem.detail
                ));
            }
        }
        self.invalidate_sizes();
        self.pin_unknown = library.pin.is_err();
        self.builds = library.builds;
        self.downloads.reconcile(&self.paths, &self.builds);
        self.global = library.global;
        self.projects.current = library.current_project;
        (self.pin_dir, self.pin_raw) = library
            .pin
            .unwrap_or_else(|err| {
                self.report(format!("Could not read project pin · {err:#}"), true);
                None
            })
            .unzip();
        self.pin_state = library.state;
        self.local = library.local;
        match library.cache {
            Ok(size) => self.cache = size,
            Err(err) => self.report(format!("Cannot measure cache · {err:#}"), true),
        }
        self.restore_row(selected.as_deref());
    }
    pub fn ids(&self) -> Vec<&str> {
        if self.page == Page::Projects {
            let q = self.filter().query.to_lowercase();
            return self
                .projects
                .rows
                .iter()
                .filter_map(|p| {
                    let path = p.path.to_str()?;
                    (q.is_empty()
                        || path.to_lowercase().contains(&q)
                        || p.meta.name.to_lowercase().contains(&q))
                    .then_some(path)
                })
                .collect();
        }
        let mut ids: Vec<_> = if self.page == Page::Available {
            self.releases.iter().map(String::as_str).collect()
        } else {
            self.builds.iter().map(|b| b.id.as_str()).collect()
        };
        ids.retain(|id| {
            id.contains(&self.filter().query)
                && match self.filter().flavor {
                    Flavor::All => true,
                    Flavor::Standard => !id.ends_with("-mono"),
                    Flavor::Mono => id.ends_with("-mono"),
                }
        });
        self.filter_ids(&mut ids);
        ids
    }
    pub fn selected(&self) -> Option<&str> {
        self.ids().get(self.row).copied()
    }
    fn open(&mut self, modal: Modal) {
        self.install_paths = false;
        self.notice = None;
        self.inputs = Default::default();
        self.dialog_error = None;
        self.dialog_scroll = 0;
        if modal == Modal::Register && self.missing_pin() && !self.broken_pin() {
            self.inputs[0] = InputState::new(self.pin_raw.as_deref().unwrap_or_default());
        }
        if matches!(modal, Modal::Criteria | Modal::Palette) {
            self.view.choice = 0;
        }
        if modal == Modal::Criteria {
            self.view.draft = self.filter().criteria;
        }
        if modal == Modal::Filter {
            self.inputs[0] = InputState::new(&self.filter().query)
        }
        self.dialog_id = self.selected().map(str::to_owned);
        self.modal = Some(modal);
        self.modals
            .open("dialog", &mut self.focus)
            .expect("single dialog");
        self.focus = match modal {
            Modal::Register => FocusState::intent([
                "dialog",
                REGISTER_FIELDS[usize::from(self.missing_custom())],
            ]),
            Modal::Root => FocusState::intent(["dialog", "Directory"]),
            Modal::ProjectPath => FocusState::intent(["dialog", "Project path"]),
            Modal::Palette => FocusState::intent(["dialog", "Command"]),
            Modal::Criteria
            | Modal::Storage
            | Modal::Updates
            | Modal::ChoosePin
            | Modal::OpenWith
            | Modal::Downloads
            | Modal::Dependencies
            | Modal::Discovery => FocusState::intent(["dialog", "list"]),
            Modal::Filter if self.page == Page::Projects => {
                FocusState::intent(["dialog", "Name or path"])
            }
            Modal::Filter => FocusState::intent(["dialog", "Filter by version"]),
            Modal::Help | Modal::Paths | Modal::Notes => FocusState::intent(["dialog", "close"]),
            _ => FocusState::intent(["dialog", "cancel"]),
        };
    }
    fn close(&mut self) {
        if let Some(Job::Preview { cancel, .. }) = &self.active {
            cancel.stop()
        }
        self.modal = None;
        self.modals.close(&mut self.focus);
    }
    fn log(&mut self, line: String) {
        self.activity.push_front(line);
        self.activity.truncate(60);
    }
    fn report(&mut self, message: String, error: bool) {
        self.log(format!("{}  {message}", if error { "ERROR" } else { "OK" }));
        self.notice = Some(Notice {
            message,
            error,
            since: Instant::now(),
        });
    }
    fn begin(&mut self, job: &Job) {
        self.notice = None;
        if matches!(job, Job::Select { local: false, .. }) {
            self.cancel_default();
        }
        self.active = Some(job.clone());
        self.operation = job.label();
        if matches!(job, Job::Lookup(_)) {
            self.pin_state = PinState::Checking;
        }
        self.progress = Some(if matches!(job, Job::Releases(..)) {
            Progress::Releases
        } else {
            self.log(format!("…  {}", self.operation));
            Progress::Stage("Starting")
        });
    }
    fn finish(&mut self, job: Job, result: Result<Outcome>) {
        if !matches!(job, Job::Releases(..)) || matches!(self.active, Some(Job::Releases(..))) {
            self.progress = None;
            self.active = None;
        }
        if matches!(&job,Job::Preview{cancel,..} if cancel.stopped()) {
            return;
        }
        if let Job::Verify(id) = &job {
            if result
                .as_ref()
                .is_err_and(|e| e.is::<crate::core::verifier::TemplateFailure>())
            {
                self.damaged_templates.insert(id.clone());
            } else if result.is_ok() {
                self.damaged_templates.remove(id);
            }
            self.checks.insert(
                id.clone(),
                if result.is_ok() { "Verified" } else { "Failed" }.into(),
            );
        }
        match result {
            Err(e) => {
                match job {
                    Job::Releases(channel, _) => {
                        if channel == self.channel {
                            self.catalog_failed = true;
                        }
                        if let Some(catalog) = self.updates.catalogs.get_mut(&channel) {
                            catalog.warning = Some(e.to_string());
                        }
                    }
                    Job::Lookup(_) => self.pin_state = PinState::Failed,
                    Job::Register { .. } if self.modal == Some(Modal::Register) => {
                        use crate::core::RegistrationField;
                        let i = match e.downcast_ref::<RegistrationField>() {
                            Some(RegistrationField::Binary) => 1,
                            Some(RegistrationField::Templates) => 2,
                            None => 0,
                        };
                        self.registration_error(i, format!("{e:#}"));
                    }
                    Job::Preview { .. } if self.modal == Some(Modal::Download) => self.close(),
                    Job::InspectProject(ref text) | Job::InspectRoot(ref text)
                        if matches!(self.modal, Some(Modal::ProjectPath | Modal::Root))
                            && text == self.inputs[0].value() =>
                    {
                        self.dialog_error = Some((0, format!("{e:#}")))
                    }
                    Job::Storage if matches!(self.modal, Some(Modal::Storage | Modal::Clear)) => {
                        self.close()
                    }
                    Job::Remove(..) | Job::Clear(_) => self.refresh(),
                    Job::InspectRemoval { .. } if self.modal == Some(Modal::Delete) => self.close(),
                    _ => (),
                }
                let mut detail = format!("{} · {e:#}", job.label());
                if let Job::Preview { templates, .. } = job {
                    let retry = if templates {
                        "t"
                    } else if self.updates.target.is_some() {
                        "U"
                    } else if self.page == Page::Installed {
                        "k"
                    } else {
                        "Enter"
                    };
                    detail = format!("{retry} to retry · {detail}")
                }
                if matches!(job, Job::Register { .. } | Job::Releases(..)) {
                    // These errors already have a persistent inline message.
                    self.log(format!("ERROR  {detail}"));
                } else {
                    self.report(detail, true);
                }
            }
            Ok(outcome) => {
                let library = match outcome {
                    Outcome::OpenedFolder => return,
                    Outcome::Root(path) => {
                        if let Job::InspectRoot(ref text) = job
                            && self.modal == Some(Modal::Root)
                            && text == self.inputs[0].value()
                        {
                            if !self
                                .form
                                .discovery
                                .roots
                                .iter()
                                .any(|r| crate::core::projects::same(r, &path))
                            {
                                self.form.discovery.roots.push(path)
                            }
                            self.close();
                            self.open(Modal::Discovery);
                        }
                        return;
                    }
                    Outcome::Project(p) => {
                        if let Job::InspectProject(ref text) = job
                            && self.modal == Some(Modal::ProjectPath)
                            && text == self.inputs[0].value()
                        {
                            self.projects.detected = Some(*p);
                            self.focus = FocusState::intent(["dialog", "submit"]);
                        }
                        return;
                    }
                    Outcome::Spawned(editor) => {
                        let path = match &job {
                            Job::OpenProject { project, .. } => Some(project.path.clone()),
                            _ => self.projects.current.clone(),
                        };
                        self.remember(path);
                        self.log(format!("·  Created process for {}", editor.id));
                        self.editors.push(editor);
                        return;
                    }
                    Outcome::Pin(state) => {
                        self.pin_state = state;
                        self.log(format!("·  {}", self.pin_message()));
                        return;
                    }
                    Outcome::Storage(inventory) => {
                        self.set_inventory(inventory);
                        if self.modal == Some(Modal::Storage) {
                            self.view.choice = self
                                .view
                                .inventory
                                .parts
                                .iter()
                                .position(|p| Some(&p.id) == self.dialog_id.as_ref())
                                .unwrap_or(0);
                        }
                        return;
                    }
                    Outcome::Removal {
                        inventory,
                        global,
                        references,
                        affected,
                    } => {
                        if self.modal == Some(Modal::Delete) {
                            self.set_inventory(inventory);
                            self.global = global;
                            self.references = Some(references);
                            self.affected = affected;
                        }
                        return;
                    }
                    Outcome::Preview(preview) => {
                        if self.modal == Some(Modal::Download) {
                            self.preview = Some(*preview);
                        }
                        return;
                    }
                    Outcome::Releases(catalog) => {
                        let Job::Releases(channel, _) = job else {
                            return;
                        };
                        if let Some(error) = &catalog.warning {
                            self.log(format!("ERROR  Refresh releases · {error}"));
                        }
                        let selected = self.selected().map(str::to_owned);
                        if channel != self.channel {
                            self.updates.catalogs.insert(channel, catalog);
                            self.restore_row(selected.as_deref());
                            return;
                        }
                        self.catalog_failed = catalog.warning.is_some();
                        self.catalog_incomplete = catalog.incomplete;
                        self.catalog_time = Some(catalog.timestamp);
                        if self
                            .local
                            .as_ref()
                            .is_some_and(|id| catalog.ids.contains(id))
                        {
                            self.pin_state = PinState::Catalog;
                        }
                        self.releases.clone_from(&catalog.ids);
                        self.updates.catalogs.insert(channel, catalog);
                        self.restore_row(selected.as_deref());
                        return;
                    }
                    Outcome::Changed(library) => library,
                };
                let message = match &job {
                    Job::Select { id, local: true } => format!("Pinned {id} to this folder."),
                    Job::Unpin => "Removed this folder’s pin.".into(),
                    Job::Remove(..) | Job::Clear(_) => format!(
                        "Cleanup complete · {} bytes removed",
                        library.freed.unwrap_or_default()
                    ),
                    _ => format!("{} complete", job.label()),
                };
                if matches!(job, Job::Refresh) {
                    self.checks.clear();
                }
                if let Job::Remove(id, _) = &job {
                    self.checks.remove(id);
                    self.damaged_templates.remove(id);
                }
                self.report(message, false);
                if let Job::Directory { path, .. } = &job {
                    self.paths.cwd.clone_from(path);
                    self.update(Msg::Tab(Page::Installed));
                    self.clear_filters();
                    self.apply_library(*library);
                    self.select_preferred();
                    self.scroll = self.row;
                    return;
                }
                self.apply_library(*library);
                match &job {
                    Job::Select { local: true, .. } => self.remember(self.projects.current.clone()),
                    Job::ProjectPin {
                        project,
                        id: Some(_),
                    } => self.remember(Some(project.path.clone())),
                    _ => (),
                }
                if matches!(
                    job,
                    Job::ProjectPin { .. }
                        | Job::Unpin
                        | Job::Select { .. }
                        | Job::UpdateDefault { .. }
                        | Job::Register { .. }
                        | Job::Remove(..)
                ) {
                    self.projects.refresh(false)
                }
                if matches!(job, Job::Register { .. }) && self.modal != Some(Modal::Register) {
                    return;
                }
                if self.page == Page::Projects && matches!(job, Job::Register { .. }) {
                    self.close();
                    return;
                }
                if let Job::Register { id, .. } = job {
                    self.close();
                    self.focus = FocusState::intent(["builds"]);
                    self.page = Page::Installed;
                    self.clear_filters();
                    self.row = self.builds.iter().position(|b| b.id == id).unwrap_or(0);
                    self.scroll = self.row;
                }
            }
        }
    }
    fn poll_editors(&mut self) {
        use crate::core::launch::Event;
        for i in (0..self.editors.len()).rev() {
            let event = self.editors[i].poll();
            if matches!(event, Some(Event::Running | Event::Exit(Ok(_)))) {
                if let Some(at) = self.editors[i].pending_build.take() {
                    self.change_history(self.editors[i].id.clone(), Some(at));
                }
                if let Some((path, at)) = self.editors[i].pending_launch.take() {
                    self.record_launch(&path, at);
                }
            }
            match event {
                None => (),
                Some(Event::Running) => {
                    self.report(format!("{} is running", self.editors[i].id), false)
                }
                Some(Event::Exit(result)) => {
                    self.editors.swap_remove(i);
                    match result {
                        Ok(message) => self.log(format!("OK  {message}")),
                        Err(e) => {
                            let mut message = format!("{e:#}");
                            for token in [
                                self.paths.settings.github_token.clone(),
                                std::env::var("GITHUB_TOKEN").ok(),
                            ]
                            .into_iter()
                            .flatten()
                            .filter(|s| !s.is_empty())
                            {
                                message = message.replace(&token, "[redacted]");
                            }
                            self.report(format!("{message} · [a] Activity"), true);
                        }
                    }
                }
            }
        }
    }
    fn clear_filters(&mut self) {
        *self.filter_mut() = Filter::default();
        self.row = 0;
        self.scroll = 0;
    }
    fn update(&mut self, msg: Msg) -> Option<Job> {
        match msg {
            Msg::Focus(f) => self.focus = f,
            Msg::Menu(open) => {
                self.menu = open;
                self.menu_cursor = None;
                self.focus = FocusState::intent([if open { "actions" } else { "builds" }]);
            }
            Msg::MenuCursor(key) => self.menu_cursor = Some(key),
            Msg::Execute(key) => return self.execute_command(key),
            Msg::CategoryCursor(i) => self.form.category = i,
            Msg::Category(i) => {
                self.form.category = i;
                self.form.picker = None;
                self.settings_focus();
            }
            Msg::Picker(id) => {
                self.form.picker = id;
                self.form.cursor = match id {
                    Some("theme") => self.form.theme as usize,
                    Some("channel") => self.form.channel as usize,
                    _ => self.form.layout as usize,
                }
            }
            Msg::Cursor(i) => self.form.cursor = i,
            Msg::Layout(i) => {
                self.form.layout = [LayoutChoice::Split, LayoutChoice::Stacked][i];
                self.form.picker = None;
            }
            Msg::Choice(row) => {
                if matches!(
                    self.modal,
                    Some(Modal::Storage | Modal::Palette | Modal::Criteria)
                ) {
                    self.view.choice = row;
                } else if self.modal == Some(Modal::Updates) {
                    self.updates.choice = row;
                } else if self.modal == Some(Modal::Downloads) {
                    self.downloads.selected = self.downloads.items.get(row).map(|i| i.key);
                    self.dialog_error = None;
                    self.dialog_scroll = 0
                } else {
                    self.projects.choice = row
                }
            }
            Msg::Toggle(c) => match c {
                'e' => {
                    self.install_editor = !self.install_editor;
                    if !self.install_editor {
                        self.install_templates = false
                    }
                }
                't' if self.preview.as_ref().is_some_and(|p| p.export.is_some()) => {
                    self.install_templates = !self.install_templates;
                    if self.install_templates && self.preview.as_ref().is_some_and(|p| !p.templates)
                    {
                        self.install_editor = true
                    }
                }
                'G' => self.updates.make_default = !self.updates.make_default,
                'o' => self.open_after = !self.open_after,
                'g' => self.form.discovery.godot = !self.form.discovery.godot,
                'r' => self.form.discovery.remember = !self.form.discovery.remember,
                's' => self.form.discovery.startup = !self.form.discovery.startup,
                _ => (),
            },
            Msg::DialogAction(c) => match self.modal {
                Some(Modal::Download) if c == 'P' => self.install_paths ^= true,
                Some(Modal::Delete)
                    if self.references.is_some()
                        && self.components().any(|p| p.kind.key() == c) =>
                {
                    if !self.view.extras.remove(&c) {
                        self.view.extras.insert(c);
                    }
                }
                Some(Modal::Criteria) => {
                    let i = self.view.choice;
                    if c == 'r' {
                        self.view.draft = Default::default();
                    } else if i < library::STATES.len() {
                        self.view.draft.flags[i] ^= true;
                    } else if let Some(sort) = library::Sort::ALL.get(i - library::STATES.len()) {
                        self.view.draft.sort = *sort;
                    }
                }
                Some(Modal::Updates) if c == 'f' => return self.show_updates(true),
                Some(Modal::Updates) if c == 'n' => self.choose_update(true),
                Some(Modal::Notes) if c == 'b' => {
                    let url = self.updates.url.clone()?;
                    self.close();
                    return Some(Job::Browser(url));
                }
                Some(Modal::Help) if c == 'D' => {
                    self.close();
                    self.open(Modal::Downloads)
                }
                Some(Modal::Downloads) => self.download_action(c),
                Some(Modal::Discovery) => match c {
                    'a' => {
                        self.close();
                        self.open(Modal::Root)
                    }
                    'd' if self.projects.choice < self.form.discovery.roots.len() => {
                        self.form.discovery.roots.remove(self.projects.choice);
                        self.projects.choice = self.projects.choice.saturating_sub(1)
                    }
                    'f' => {
                        self.projects.refresh(true);
                        self.close();
                        self.report(
                            "Rescanning saved directories · save to apply changes".into(),
                            false,
                        )
                    }
                    _ => (),
                },
                _ => (),
            },
            Msg::Tab(tab) => {
                self.positions[self.page as usize] =
                    (self.selected().map(str::to_owned), self.row, self.scroll);
                self.page = tab;
                self.form.picker = None;
                self.menu = false;
                if tab == Page::Settings {
                    self.settings_focus()
                } else {
                    self.focus = FocusState::intent(["builds"]);
                }
                let (id, row, scroll) = self.positions[tab as usize].clone();
                self.row = row;
                self.scroll = scroll;
                self.restore_row(id.as_deref());
                if tab == Page::Installed && self.selected() != id.as_deref() {
                    self.select_preferred();
                }
                if tab == Page::Available && self.progress.is_none() && self.needs_catalog() {
                    return Some(Job::Releases(self.channel, false));
                }
            }
            Msg::Action(key) => {
                if self.page != Page::Settings {
                    self.focus = FocusState::intent(["builds"]);
                }
                return self.key(if key == '\n' {
                    KeyCode::Enter
                } else {
                    KeyCode::Char(key)
                });
            }
            Msg::Setting(i, value) => {
                if self
                    .form
                    .error
                    .as_ref()
                    .is_some_and(|(field, _)| *field == i)
                    && self.form.fields[i].value() != value.value()
                {
                    self.form.error = None;
                }
                self.form.fields[i] = value;
            }
            Msg::DiscardArchives(value) => self.form.discard_archives = value,
            Msg::Command(value) => self.form.command = value,
            Msg::Channel(i) => {
                self.form.channel = Channel::ALL[i];
                self.form.picker = None;
            }
            Msg::Theme(i) => {
                self.form.theme = ThemeChoice::ALL[i];
                self.form.picker = None;
            }
            Msg::Move(i, offset) => {
                self.row = i;
                self.scroll = offset;
            }
            Msg::Edit(i, value) => {
                if self
                    .dialog_error
                    .as_ref()
                    .is_some_and(|(field, _)| *field == i)
                    && self.inputs[i].value() != value.value()
                {
                    self.dialog_error = None;
                }
                if self.modal == Some(Modal::ProjectPath) && self.inputs[i].value() != value.value()
                {
                    self.projects.detected = None
                }
                if self.modal == Some(Modal::Palette) && self.inputs[i].value() != value.value() {
                    self.view.choice = 0;
                }
                self.inputs[i] = value;
                self.notice = None;
            }
            Msg::ScrollDialog(row) => self.dialog_scroll = row,
            Msg::Close => {
                if let Some(Job::InspectRemoval { cancelled, .. }) = &self.active {
                    cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                if self.modal == Some(Modal::Download) {
                    self.setup = None
                }
                if self.modal == Some(Modal::Conflict) {
                    self.form.command = false;
                }
                let from = self.modal;
                self.close();
                if matches!(from, Some(Modal::Notes | Modal::ReviewUpdate))
                    && self.page == Page::Installed
                {
                    self.open(Modal::Updates)
                }
                if from == Some(Modal::Cleanup) {
                    self.open(Modal::Storage);
                }
                if from == Some(Modal::Download) {
                    self.updates.target = None;
                }
                if from == Some(Modal::Root) {
                    self.open(Modal::Discovery)
                }
                if from == Some(Modal::CancelDownload) {
                    self.open(Modal::Downloads)
                }
            }
            Msg::Accept => {
                let modal = self.modal?;
                if self.pending_confirmation() {
                    return None;
                }
                if modal == Modal::Storage {
                    return self.review_storage();
                }
                if modal == Modal::Palette {
                    let key = self.commands().get(self.view.choice)?.key;
                    return self.execute_command(key);
                }
                if modal == Modal::Updates {
                    self.choose_update(false);
                    return None;
                }
                if modal == Modal::ReviewUpdate {
                    let target = self.updates.target.take()?;
                    self.close();
                    if self.entry(&target).is_some() {
                        self.report(
                            "Build already installed · select it in Installed".into(),
                            false,
                        );
                        return None;
                    }
                    let job = self.preview_download(target.clone(), false);
                    self.updates.target = Some(target);
                    return job;
                }
                if modal == Modal::Register {
                    let [id, binary, templates] = self
                        .inputs
                        .each_ref()
                        .map(|field| field.value().trim().to_owned());
                    if self.downloads.using(&id) {
                        self.registration_error(0, "Installation queued for this ID".into())
                    } else if id.is_empty() {
                        self.registration_error(0, "Enter a version ID".into());
                    } else if let Err(e) = crate::core::paths::validate(&id) {
                        self.registration_error(0, e.to_string());
                    } else if binary.is_empty() {
                        self.registration_error(1, "Enter an executable path".into());
                    } else {
                        return Some(Job::Register {
                            id,
                            binary: binary.into(),
                            templates: (!templates.is_empty()).then(|| templates.into()),
                        });
                    }
                    return None;
                }
                if matches!(
                    modal,
                    Modal::ProjectPath
                        | Modal::Forget
                        | Modal::ChoosePin
                        | Modal::OpenWith
                        | Modal::ProjectPin
                        | Modal::ProjectUnpin
                        | Modal::OpenWarning
                        | Modal::RunWarning
                        | Modal::OverrideWarning
                        | Modal::Root
                        | Modal::Dependencies
                ) {
                    return self.accept_project(modal);
                }
                self.close();
                match modal {
                    Modal::Help | Modal::Paths => (),
                    Modal::Conflict => return self.save_settings(),
                    Modal::Clear => return Some(Job::Clear(self.view.inventory.archives())),
                    Modal::Delete => {
                        return Some(Job::Remove(self.dialog_id.clone()?, self.removal_parts()));
                    }
                    Modal::Cleanup => {
                        let part = self.view.inventory.parts.get(self.view.choice)?.clone();
                        return Some(Job::Remove(part.id.clone(), vec![part]));
                    }
                    Modal::Criteria => {
                        self.filter_mut().criteria = self.view.draft;
                        self.restore_row(self.dialog_id.clone().as_deref());
                    }
                    Modal::Pin => {
                        return Some(Job::Select {
                            id: self.dialog_id.clone()?,
                            local: true,
                        });
                    }
                    Modal::Global => {
                        return Some(Job::Select {
                            id: self.dialog_id.clone()?,
                            local: false,
                        });
                    }
                    Modal::Unpin => return Some(Job::Unpin),
                    Modal::Download => self.enqueue(),
                    Modal::Quit => self.shutdown(),
                    Modal::CancelDownload => {
                        self.cancel_item(self.downloads.selected?);
                        self.open(Modal::Downloads)
                    }
                    Modal::Filter => {
                        self.filter_mut().query = self.inputs[0].value().trim().to_owned();
                        self.restore_row(self.dialog_id.clone().as_deref());
                    }
                    _ => (),
                }
            }
        }
        None
    }
    fn registration_error(&mut self, i: usize, error: String) {
        self.dialog_error = Some((i, error));
        self.focus = FocusState::intent(["dialog", REGISTER_FIELDS[i]]);
    }
    fn reset_catalog(&mut self) {
        self.releases.clear();
        self.catalog_time = None;
        self.catalog_failed = false;
        self.catalog_incomplete = false;
    }
    fn needs_catalog(&self) -> bool {
        self.releases.is_empty() && self.catalog_time.is_none() && !self.catalog_failed
    }
    fn save_settings(&mut self) -> Option<Job> {
        let directories_changed = self.form.directories_changed();
        if self.downloads.busy() && directories_changed {
            self.report(
                "Wait for downloads before changing directories".into(),
                true,
            );
            return None;
        }
        let changed = self.form.command != self.paths.settings.godot_command.is_some();
        let discovery_changed = self.form.discovery != self.paths.settings.discovery;
        match self.form.save(&mut self.paths) {
            Ok(()) => {
                self.downloads
                    .set_limit(self.paths.settings.download_limit_kib);
                self.channel = self.form.channel;
                self.form = settings::Form::new(&self.paths);
                self.settings_focus();
                self.reset_catalog();
                if directories_changed {
                    self.updates = Default::default();
                }
                self.checks.clear();
                self.report(
                    if changed {
                        "Settings saved · open a new terminal".into()
                    } else {
                        "Settings saved".into()
                    },
                    false,
                );
                self.damaged_templates.clear();
                self.projects.refresh(discovery_changed);
                self.catalog_loading = false;
                return Some(Job::Refresh);
            }
            Err(e) => {
                if let Some(field) = e.downcast_ref::<crate::core::paths::DirectoryField>() {
                    self.form.error = Some((field.0, e.root_cause().to_string()));
                }
                if let Some((field, _)) = &self.form.error {
                    self.form.category = match *field {
                        4 => 3,
                        3 => 4,
                        _ => 2,
                    };
                    self.focus = FocusState::intent([settings::FIELDS[*field]]);
                    self.log(format!("ERROR  Save settings · {e:#}"));
                } else {
                    self.report(format!("Save settings · {e:#}"), true);
                }
            }
        }
        None
    }
    fn key(&mut self, key: KeyCode) -> Option<Job> {
        match key {
            KeyCode::Left | KeyCode::Right | KeyCode::Tab | KeyCode::BackTab => {
                return self.update(Msg::Tab(
                    self.page.next(matches!(key, KeyCode::Right | KeyCode::Tab)),
                ));
            }
            KeyCode::Char(' ') if self.page != Page::Settings && self.selected().is_some() => {
                return self.update(Msg::Menu(true));
            }
            KeyCode::Char('?') => {
                self.open(Modal::Help);
                return None;
            }
            KeyCode::Char('D') => {
                let id = if self.page == Page::Projects {
                    self.selected_project()
                        .and_then(|p| p.engine(self.global.as_deref()))
                } else {
                    self.selected()
                };
                if let Some(id) = id
                    && let Some(i) = self
                        .downloads
                        .find(id, false)
                        .or_else(|| self.downloads.find(id, true))
                {
                    self.downloads.selected = Some(i.key)
                }
                self.open(Modal::Downloads);
                return None;
            }
            KeyCode::Char('H') if self.page != Page::Settings && self.progress.is_none() => {
                return (self.paths.cwd != self.startup_dir).then(|| Job::Directory {
                    path: self.startup_dir.clone(),
                    project: false,
                });
            }
            KeyCode::Char('c') if self.progress.is_none() => {
                if self.downloads.busy() {
                    self.report("Cache in use by downloads".into(), true)
                } else {
                    self.open(Modal::Clear);
                    return Some(Job::Storage);
                }
                return None;
            }
            KeyCode::Char('a') => {
                self.notice = None;
                self.log_offset = Some(0);
                return None;
            }
            _ if self.page == Page::Settings => {
                match key {
                    KeyCode::Char('s') if self.progress.is_none() => {
                        if self.form.command
                            && self.paths.settings.godot_command.is_none()
                            && let Some(path) = self.paths.other_command()
                        {
                            self.conflict = Some(path);
                            self.open(Modal::Conflict);
                        } else {
                            return self.save_settings();
                        }
                    }
                    KeyCode::Char('d') => {
                        self.form = settings::Form::new(&self.paths);
                        self.settings_focus();
                        self.notice = None;
                    }
                    KeyCode::Char(c @ '1'..='6') => {
                        return self.update(Msg::Category((c as u8 - b'1') as usize));
                    }
                    KeyCode::Char('j') => {
                        self.projects.choice = 0;
                        self.open(Modal::Discovery)
                    }
                    KeyCode::Char('x') => self.form.discard_archives = !self.form.discard_archives,
                    KeyCode::Char('g') => self.form.command = !self.form.command,
                    KeyCode::Char('p') => self.form.channel = self.form.channel.next(),
                    KeyCode::Char('t') => self.form.theme = self.form.theme.next(),
                    _ => {}
                }
                return None;
            }
            KeyCode::Char('p') if self.page == Page::Available => {
                self.channel = self.channel.next();
                self.reset_catalog();
                self.row = 0;
                self.scroll = 0;
                return self
                    .progress
                    .is_none()
                    .then_some(Job::Releases(self.channel, false));
            }
            _ if self.page == Page::Projects
                && !matches!(key, KeyCode::Char('/') | KeyCode::Esc) =>
            {
                if self.progress.is_none() {
                    return self.project_key(key);
                }
                return None;
            }
            KeyCode::Char('P') if self.selected().is_some() => {
                self.open(Modal::Paths);
                return None;
            }
            KeyCode::Char('/') => {
                self.open(Modal::Filter);
                return None;
            }
            KeyCode::Char('F') => {
                self.open(Modal::Criteria);
                return None;
            }
            KeyCode::Char('*') => {
                self.change_history(self.selected()?.to_owned(), None);
                return None;
            }
            KeyCode::Char('S') if self.progress.is_none() => {
                if self.downloads.busy() {
                    self.report("Storage in use by downloads".into(), true);
                    return None;
                }
                self.view.choice = 0;
                self.open(Modal::Storage);
                return Some(Job::Storage);
            }
            KeyCode::Esc => {
                let selected = self.selected().map(str::to_owned);
                self.clear_filters();
                self.restore_row(selected.as_deref());
                return None;
            }
            KeyCode::Char('m') => {
                let selected = self.selected().map(str::to_owned);
                self.filter_mut().flavor = self.filter().flavor.next();
                self.restore_row(selected.as_deref());
                return None;
            }
            _ => {}
        }
        if self.progress.is_some() {
            return None;
        }
        if key == KeyCode::Char('f') && self.page == Page::Available {
            return Some(Job::Releases(self.channel, true));
        }
        if key == KeyCode::Char('f') {
            self.projects.refresh(false);
            return Some(Job::Refresh);
        }
        if key == KeyCode::Char('k') && self.missing_pin() && !self.broken_pin() {
            let id = self.local.clone()?;
            return match self.pin_state {
                PinState::Catalog | PinState::Official => self.preview_download(id, false),
                PinState::Custom | PinState::Checking => None,
                _ => Some(Job::Lookup(id)),
            };
        }
        if key == KeyCode::Char('u') && self.can_unpin() {
            self.open(Modal::Unpin);
            return None;
        }
        if key == KeyCode::Char('r') {
            self.open(Modal::Register);
            return None;
        }
        let id = self.selected()?.to_owned();
        if key == KeyCode::Char('U') && self.page == Page::Installed {
            return self.show_updates(false);
        }
        if key == KeyCode::Char('n') && self.page == Page::Available {
            self.show_notes(&id);
            return None;
        }
        if self.downloads.using(&id) && matches!(key, KeyCode::Char('d' | 'v')) {
            self.report(format!("{id} is in use · [D] Downloads"), true);
            return None;
        }
        if key == KeyCode::Char('j') && self.page == Page::Installed {
            self.projects.choice = 0;
            self.open(Modal::Dependencies);
            return None;
        }
        let entry = self.entry(&id);
        let build = entry.and_then(|e| e.build.as_ref());
        if let Some(problem) = entry.and_then(|e| e.problem.as_ref())
            && !(key == KeyCode::Char('d') && build.is_some())
        {
            if key == KeyCode::Enter {
                self.open(Modal::Paths);
                return None;
            }
            if matches!(key, KeyCode::Char('i' | 'o' | 'g' | 'l' | 'v' | 't' | 'd')) {
                self.report(format!("{id} · {} · [P] Full paths", problem.label), true);
            }
            return None;
        }
        let installed = build.is_some();
        match key {
            KeyCode::Enter | KeyCode::Char('o') if installed => Some(Job::Launch(id)),
            KeyCode::Char('i') | KeyCode::Enter if !installed => self.preview_download(id, false),
            KeyCode::Char('t') if build.is_some_and(|b| !b.custom) => {
                self.preview_download(id, true)
            }
            KeyCode::Char('g') if installed => {
                self.open(Modal::Global);
                None
            }
            KeyCode::Char('l') if installed => {
                self.open(Modal::Pin);
                None
            }
            KeyCode::Char('v') if installed => Some(Job::Verify(id)),
            KeyCode::Char('d') if installed => {
                if self.downloads.busy() {
                    self.report("Storage in use by downloads".into(), true);
                    None
                } else {
                    self.inspect_removal(id)
                }
            }
            _ => None,
        }
    }
    pub fn pending_confirmation(&self) -> bool {
        match self.modal {
            Some(Modal::Storage) => {
                self.progress.is_some()
                    || self
                        .view
                        .inventory
                        .parts
                        .get(self.view.choice)
                        .is_none_or(|p| p.protected)
            }
            Some(Modal::Clear) => self.progress.is_some() || self.downloads.busy(),
            Some(Modal::Cleanup) => self.downloads.busy(),
            Some(Modal::Delete) => {
                self.references.is_none() || self.removal_parts().iter().any(|p| p.protected)
            }
            Some(Modal::Download) => {
                self.preview.is_none() || (!self.install_editor && !self.install_templates)
            }
            Some(Modal::ProjectPath | Modal::Root) => self.progress.is_some(),
            _ => false,
        }
    }
    fn preview_download(&mut self, id: String, templates: bool) -> Option<Job> {
        if templates && self.downloads.find(&id, true).is_some_and(|i| i.pending()) {
            return self.key(KeyCode::Char('D'));
        }
        self.updates.target = None;
        self.updates.make_default = false;
        self.install_editor = !templates;
        self.install_templates = templates;
        self.open_after = false;
        self.setup = None;
        self.preview = None;
        self.open(Modal::Download);
        Some(Job::Preview {
            id,
            templates,
            cancel: Default::default(),
        })
    }
}

// Ratcn owns the modal's focus order. Route arrows through its Tab traversal.
fn modal_navigation(app: &App, key: &mut event::KeyEvent) {
    if !app.focus.contains_path(["dialog", "submit"])
        && !app.focus.contains_path(["dialog", "cancel"])
    {
        return;
    }
    match key.code {
        KeyCode::Left => {
            key.code = KeyCode::BackTab;
            key.modifiers = event::KeyModifiers::SHIFT;
        }
        KeyCode::Right => {
            key.code = KeyCode::Tab;
            key.modifiers = event::KeyModifiers::NONE;
        }
        _ => {}
    }
}

fn restore() {
    let _ = terminal::disable_raw_mode();
    let _ = execute!(
        stdout(),
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen,
        crossterm::cursor::Show
    );
}
struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        restore()
    }
}
#[tokio::main]
pub async fn start(paths: Paths) -> Result<()> {
    let mut app = App::new(paths);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        previous(info)
    }));
    terminal::enable_raw_mode()?;
    let _guard = Guard;
    execute!(stdout(), EnterAlternateScreen)?;
    let _modes = ratcn::crossterm::InputModes::new()
        .mouse()
        .paste()
        .enable()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout()))?;
    let mut runtime = Ratcn::new()
        .focus(|a: &App| &a.focus, Msg::Focus)
        .modals(|a| &a.modals);
    let mut spinner = throbber_widgets_tui::ThrobberState::default();
    let (tx, mut rx) = mpsc::channel(32);
    let mut task: Option<(Job, JoinHandle<Result<Outcome>>)> = None;
    let mut catalog: Option<(Job, JoinHandle<Result<Outcome>>)> = None;
    let mut revision = 0;
    let mut spin = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(25));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tick.tick().await;
        app.poll_editors();
        app.poll_projects().await;
        app.poll_downloads().await;
        app.poll_sizes().await;
        if !app.catalog_loading
            && let Some((_, handle)) = catalog.take()
        {
            handle.abort()
        }
        if catalog.as_ref().is_some_and(|(_, t)| t.is_finished()) {
            let (job, handle) = catalog.take().unwrap();
            app.catalog_loading = false;
            app.finish(job, handle.await.unwrap_or_else(|e| Err(e.into())));
        }
        while let Ok(p) = rx.try_recv() {
            if let Progress::Stage(stage) = p {
                app.log(format!("·  {stage}"));
            }
            app.progress = Some(p);
        }
        if task
            .as_ref()
            .is_some_and(|(_, handle)| handle.is_finished())
        {
            let (job, handle) = task.take().unwrap();
            let result = handle.await.unwrap_or_else(|e| Err(e.into()));
            while rx.try_recv().is_ok() {}
            if revision != app.library_revision && matches!(result, Ok(Outcome::Changed(_))) {
                // Re-read off the terminal task if an installation won the race.
                revision = app.library_revision;
                let refresh = if matches!(job, Job::Directory { .. }) {
                    job.clone()
                } else {
                    Job::Refresh
                };
                task = Some((
                    job,
                    tokio::spawn(refresh.run(app.paths.clone(), tx.clone())),
                ));
            } else {
                app.finish(job, result)
            }
        }
        if app.quitting && task.is_none() && !app.downloads.busy() {
            break;
        }
        let allow_followups = !app.quitting
            && matches!(
                app.modal,
                None | Some(Modal::Downloads | Modal::Help | Modal::Paths)
            );
        if allow_followups
            && task.is_none()
            && let Some(job) = app.default_job()
        {
            revision = app.library_revision;
            app.begin(&job);
            task = Some((
                job.clone(),
                tokio::spawn(job.run(app.paths.clone(), tx.clone())),
            ));
        }
        if allow_followups
            && task.is_none()
            && let Some((project, id)) = app.followups.pop_front()
        {
            if app.projects.rows.iter().any(|p| p.path == project.path)
                && !app.projects.registry.excluded(&project.path)
            {
                let job = Job::OpenProject {
                    project: Box::new(project),
                    id,
                    mode: Mode::Editor,
                };
                app.begin(&job);
                task = Some((
                    job.clone(),
                    tokio::spawn(job.run(app.paths.clone(), tx.clone())),
                ));
            } else {
                app.report(
                    "Automatic launch cancelled · project no longer registered".into(),
                    true,
                )
            }
        }
        if app.page == Page::Available && app.needs_catalog() && catalog.is_none() && !app.quitting
        {
            let job = Job::Releases(app.channel, false);
            app.catalog_loading = true;
            catalog = Some((
                job.clone(),
                tokio::spawn(job.run(app.paths.clone(), tx.clone())),
            ));
        }
        if spin.elapsed() >= Duration::from_millis(90) {
            spinner.calc_next();
            spin = Instant::now()
        }
        if app
            .notice
            .as_ref()
            .is_some_and(|n| n.since.elapsed() >= Duration::from_secs(4))
        {
            app.notice = None;
        }
        terminal.draw(|f| ui::render(f, &app, &mut runtime, &mut spinner))?;
        if !event::poll(Duration::ZERO)? {
            continue;
        }
        let mut event = event::read()?;
        if !app.quitting
            && let CtEvent::Key(k) = event
            && k.kind != KeyEventKind::Release
            && k.code == KeyCode::Char('c')
            && k.modifiers.contains(event::KeyModifiers::CONTROL)
        {
            app.request_quit();
            continue;
        }
        if app.quitting || (app.modal == Some(Modal::Register) && task.is_some()) {
            continue;
        }
        if let CtEvent::Key(key) = &mut event
            && key.kind != KeyEventKind::Release
        {
            if app.modal.is_some() {
                modal_navigation(&app, key);
            } else if key.code == KeyCode::Esc
                && app.notice.is_some()
                && !app.editing()
                && !app.menu
                && app.form.picker.is_none()
            {
                app.notice = None;
                continue;
            }
        }
        if app.menu
            && (app.selected().is_none() || matches!(event,CtEvent::Key(k) if k.code==KeyCode::Esc))
        {
            app.update(Msg::Menu(false));
            continue;
        }
        if let Some(offset) = app.log_offset {
            if let CtEvent::Key(k) = event
                && k.kind != KeyEventKind::Release
            {
                match k.code {
                    KeyCode::Esc | KeyCode::Char('a') => app.log_offset = None,
                    KeyCode::Down => {
                        app.log_offset = Some(
                            offset
                                .saturating_add(1)
                                .min(app.activity.len().saturating_sub(1)),
                        )
                    }
                    KeyCode::Up => app.log_offset = Some(offset.saturating_sub(1)),
                    KeyCode::Char('q') => app.request_quit(),
                    _ => {}
                }
            }
            continue;
        }
        let mut action = None;
        if let CtEvent::Key(k) = event
            && k.kind != KeyEventKind::Release
            && app.modal.is_none()
            && !app.menu
            && app.form.picker.is_none()
        {
            if k.code == KeyCode::Char('p') && k.modifiers.contains(event::KeyModifiers::CONTROL) {
                app.open(Modal::Palette);
                continue;
            }
            if app.page == Page::Settings
                && ((matches!(k.code, KeyCode::Up | KeyCode::Down)
                    && !app.focus.contains_path(["categories"]))
                    || (app.editing() && matches!(k.code, KeyCode::Tab | KeyCode::BackTab)))
            {
                app.traverse_settings(matches!(k.code, KeyCode::Down | KeyCode::Tab));
                continue;
            }
            let editing = app.editing();
            if editing && matches!(k.code, KeyCode::Esc | KeyCode::Enter) {
                app.focus = FocusState::intent(["categories"]);
                continue;
            }
            if app.page != Page::Settings
                && matches!(
                    k.code,
                    KeyCode::Down
                        | KeyCode::Up
                        | KeyCode::PageUp
                        | KeyCode::PageDown
                        | KeyCode::Home
                        | KeyCode::End
                )
            {
                app.focus = FocusState::intent(["builds"]);
            }
            if !editing && k.code == KeyCode::Char('q') {
                app.request_quit();
                continue;
            }
            if !editing {
                action = app.key(k.code);
            }
            if app.log_offset.is_some() {
                continue;
            }
            if (app.modal.is_some()
                || app.menu
                || (app.page == Page::Settings
                    && !editing
                    && matches!(
                        k.code,
                        KeyCode::Char('1'..='6' | 'j' | 'p' | 'x' | 't' | 'g' | 's' | 'd')
                    ))
                || matches!(k.code, KeyCode::Tab | KeyCode::BackTab)
                || (!editing && matches!(k.code, KeyCode::Left | KeyCode::Right)))
                && action.is_none()
            {
                continue;
            }
        }
        if action.is_none()
            && let Ok(e) = Event::try_from(event)
            && let EventResult::Emit(msg) = runtime.handle_event(e, &app)
        {
            action = app.update(msg)
        }
        if matches!(action, Some(Job::Releases(..))) {
            if let Some((_, task)) = catalog.take() {
                task.abort()
            }
            let job = action.take().unwrap();
            app.catalog_loading = true;
            catalog = Some((
                job.clone(),
                tokio::spawn(job.run(app.paths.clone(), tx.clone())),
            ));
        }
        if let Some(action) = action
            && task.is_none()
        {
            revision = app.library_revision;
            app.begin(&action);
            let handle = tokio::spawn(action.clone().run(app.paths.clone(), tx.clone()));
            task = Some((action, handle));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
