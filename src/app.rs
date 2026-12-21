mod job;
pub mod settings;
use job::{Job, Outcome};

use crate::{
    core::{
        Build,
        github::Channel,
        installer::Progress,
        paths::{Paths, ThemeChoice},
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
    InputState, Toast, ToasterState,
    runtime::{Event, EventResult, FocusState, ModalState, Ratcn},
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::stdout,
    time::{Duration, Instant},
};
use tachyonfx::EffectManager;
use tokio::{sync::mpsc, task::JoinHandle};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Installed,
    Available,
    Settings,
}
impl Page {
    fn next(self, forward: bool) -> Self {
        match (self, forward) {
            (Self::Installed, true) | (Self::Settings, false) => Self::Available,
            (Self::Available, true) | (Self::Installed, false) => Self::Settings,
            _ => Self::Installed,
        }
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
    Help,
    Register,
    Clear,
    Delete,
    Filter,
    Conflict,
}
impl Modal {
    pub fn confirmation(self) -> bool {
        matches!(self, Self::Delete | Self::Clear | Self::Conflict)
    }
}

pub enum Msg {
    Focus(FocusState),
    Tab(Page),
    Action(char),
    Setting(usize, InputState),
    Channel(usize),
    Theme(usize),
    Command(bool),
    Move(usize, usize),
    Edit(usize, InputState),
    Close,
    Accept,
}
pub struct App {
    pub paths: Paths,
    pub builds: Vec<Build>,
    pub releases: Vec<String>,
    pub page: Page,
    pub channel: Channel,
    pub form: settings::Form,
    pub row: usize,
    pub scroll: usize,
    pub filter: String,
    pub flavor: Flavor,
    pub activity: VecDeque<String>,
    pub log_offset: Option<usize>,
    pub operation: String,
    pub template_ids: HashSet<String>,
    pub global: Option<String>,
    pub local: Option<String>,
    pub cache: u64,
    pub focus: FocusState,
    pub modals: ModalState,
    pub modal: Option<Modal>,
    pub inputs: [InputState; 3],
    pub progress: Option<Progress>,
    pub checks: HashMap<String, String>,
    pub toasts: ToasterState<'static>,
    pub since: Instant,
    pub effects: EffectManager<()>,
}
impl App {
    pub fn new(mut paths: Paths) -> Self {
        let command = paths.maintain_command();
        let mut app = Self {
            form: settings::Form::new(&paths),
            channel: paths.settings.channel,
            paths,
            builds: vec![],
            releases: vec![],
            page: Page::Installed,
            row: 0,
            scroll: 0,
            filter: String::new(),
            flavor: Flavor::All,
            activity: VecDeque::new(),
            log_offset: None,
            operation: String::new(),
            template_ids: Default::default(),
            global: None,
            local: None,
            cache: 0,
            focus: FocusState::intent(["builds"]),
            modals: Default::default(),
            modal: None,
            inputs: Default::default(),
            progress: None,
            checks: Default::default(),
            toasts: Default::default(),
            since: Instant::now(),
            effects: Default::default(),
        };
        app.refresh();
        app.select_preferred();
        if let Err(err) = command {
            app.report(format!("Godot command · {err:#}"), true);
        }
        app
    }
    fn select_preferred(&mut self) {
        let Some(id) = self.local.as_deref().or(self.global.as_deref()) else {
            return;
        };
        if let Some(row) = self.ids().iter().position(|&item| item == id) {
            self.row = row;
        } else if !self.builds.iter().any(|b| b.id == id) {
            self.report(
                format!(
                    "{id} is not installed. Choose a build or install it from Available Releases."
                ),
                true,
            );
        }
    }
    fn refresh(&mut self) {
        if let Err(err) = self.reload() {
            self.report(format!("Could not refresh builds · {err:#}"), true);
        }
    }
    fn reload(&mut self) -> Result<()> {
        self.builds = self.paths.list()?;
        self.template_ids = self
            .builds
            .iter()
            .filter(|b| b.has_templates())
            .map(|b| b.id.clone())
            .collect();
        // Preserve exact custom IDs before expanding shorthand such as 4.4.
        let resolve = |id: String| {
            if self.builds.iter().any(|b| b.id == id) {
                id
            } else {
                crate::core::paths::normalize(&id)
            }
        };
        self.global = self.paths.global()?.map(resolve);
        self.local = self.paths.local()?.map(resolve);
        self.cache = self
            .paths
            .archives()?
            .iter()
            .filter_map(|f| f.metadata().ok())
            .map(|m| m.len())
            .sum();
        self.row = self.row.min(self.ids().len().saturating_sub(1));
        self.scroll = self.scroll.min(self.row);
        Ok(())
    }
    pub fn ids(&self) -> Vec<&str> {
        let mut ids: Vec<_> = if self.page == Page::Available {
            self.releases.iter().map(String::as_str).collect()
        } else {
            self.builds.iter().map(|b| b.id.as_str()).collect()
        };
        ids.retain(|id| {
            id.contains(&self.filter)
                && match self.flavor {
                    Flavor::All => true,
                    Flavor::Standard => !id.ends_with("-mono"),
                    Flavor::Mono => id.ends_with("-mono"),
                }
        });
        ids
    }
    pub fn selected(&self) -> Option<&str> {
        self.ids().get(self.row).copied()
    }
    fn open(&mut self, modal: Modal) {
        self.toasts = Default::default();
        self.inputs = Default::default();
        if modal == Modal::Filter {
            self.inputs[0] = InputState::new(&self.filter)
        }
        self.modal = Some(modal);
        self.modals
            .open("dialog", &mut self.focus)
            .expect("single dialog");
    }
    fn close(&mut self) {
        self.modal = None;
        self.modals.close(&mut self.focus);
    }
    fn log(&mut self, line: String) {
        self.activity.push_front(line);
        self.activity.truncate(60);
    }
    fn report(&mut self, message: String, error: bool) {
        let toast = if error {
            Toast::error(message.clone())
        } else {
            Toast::success(message.clone())
        };
        self.log(format!("{}  {message}", if error { "ERROR" } else { "OK" }));
        self.toasts = Default::default();
        self.toasts
            .push(toast.duration(Duration::from_secs(4)), self.since.elapsed());
    }
    fn begin(&mut self, job: &Job) {
        self.toasts = Default::default();
        self.operation = job.label();
        self.progress = Some(if matches!(job, Job::Releases(_)) {
            Progress::Releases
        } else {
            self.log(format!("…  {}", self.operation));
            Progress::Stage("Starting")
        });
    }
    fn finish(&mut self, job: Job, result: Result<Outcome>) {
        self.progress = None;
        if matches!(job, Job::Releases(channel) if channel != self.channel) {
            return;
        }
        if let Job::Verify(id) = &job {
            self.checks.insert(
                id.clone(),
                if result.is_ok() { "Verified" } else { "Failed" }.into(),
            );
        }
        match result {
            Err(e) => self.report(format!("{} · {e:#}", job.label()), true),
            Ok(outcome) => {
                let message = match outcome {
                    Outcome::Releases(ids) => {
                        self.releases = ids;
                        self.row = self.row.min(self.ids().len().saturating_sub(1));
                        return;
                    }
                    Outcome::Changed => match &job {
                        Job::Launch(id) => format!("Started {id}"),
                        _ => format!("{} complete", job.label()),
                    },
                };
                if let Job::Remove(id) | Job::Templates(id) = &job {
                    self.checks.remove(id);
                }
                self.report(message, false);
                self.refresh();
                if let Job::Register { id, .. } = job {
                    self.page = Page::Installed;
                    self.clear_filters();
                    self.row = self.builds.iter().position(|b| b.id == id).unwrap_or(0);
                    self.scroll = self.row;
                }
            }
        }
    }
    fn clear_filters(&mut self) {
        self.filter.clear();
        self.flavor = Flavor::All;
        self.row = 0;
        self.scroll = 0;
    }
    fn update(&mut self, msg: Msg) -> Option<Job> {
        match msg {
            Msg::Focus(f) => self.focus = f,
            Msg::Tab(tab) => {
                self.effects = EffectManager::default();
                if self.page == Page::Settings && tab != Page::Settings {
                    self.form.theme = self.paths.settings.theme;
                }
                self.page = tab;
                self.focus = if tab == Page::Settings {
                    FocusState::intent(["channel"])
                } else {
                    FocusState::intent(["builds"])
                };
                self.row = 0;
                self.scroll = 0;
                if tab == Page::Installed {
                    self.select_preferred();
                }
                if tab == Page::Available && self.progress.is_none() && self.releases.is_empty() {
                    return Some(Job::Releases(self.channel));
                }
            }
            Msg::Action(key) => {
                if self.page != Page::Settings {
                    self.focus = FocusState::intent(["builds"]);
                }
                return self.key(KeyCode::Char(key));
            }
            Msg::Setting(i, value) => self.form.fields[i] = value,
            Msg::Command(value) => self.form.command = value,
            Msg::Channel(i) => self.form.channel = Channel::ALL[i],
            Msg::Theme(i) => self.form.theme = ThemeChoice::ALL[i],
            Msg::Move(i, offset) => {
                self.row = i;
                self.scroll = offset;
            }
            Msg::Edit(i, value) => {
                self.inputs[i] = value;
                self.toasts = Default::default();
            }
            Msg::Close => self.close(),
            Msg::Accept => {
                let modal = self.modal?;
                if modal == Modal::Register
                    && (self.inputs[0].value().trim().is_empty()
                        || self.inputs[1].value().trim().is_empty())
                {
                    self.report("Enter a version ID and executable path".into(), true);
                    return None;
                }
                self.close();
                let field = |i: usize| self.inputs[i].value().trim().to_owned();
                match modal {
                    Modal::Help => (),
                    Modal::Conflict => self.save_settings(),
                    Modal::Clear => return Some(Job::Clear),
                    Modal::Delete => {
                        return Some(Job::Remove(self.selected()?.into()));
                    }
                    Modal::Filter => {
                        self.filter = field(0);
                        self.row = 0;
                        self.scroll = 0;
                    }
                    Modal::Register => {
                        return Some(Job::Register {
                            id: field(0),
                            binary: field(1).into(),
                            templates: (!field(2).is_empty()).then(|| field(2).into()),
                        });
                    }
                }
            }
        }
        None
    }
    fn save_settings(&mut self) {
        let changed = self.form.command != self.paths.settings.godot_command.is_some();
        match self.form.save(&mut self.paths) {
            Ok(()) => {
                self.channel = self.form.channel;
                self.form = settings::Form::new(&self.paths);
                self.releases.clear();
                self.checks.clear();
                self.report(
                    if changed {
                        "Saved · open a new terminal".into()
                    } else {
                        "Settings saved".into()
                    },
                    false,
                );
                self.refresh();
            }
            Err(e) => self.report(format!("Save settings · {e:#}"), true),
        }
    }
    fn key(&mut self, key: KeyCode) -> Option<Job> {
        match key {
            KeyCode::Left | KeyCode::Right | KeyCode::Tab | KeyCode::BackTab => {
                return self.update(Msg::Tab(
                    self.page.next(matches!(key, KeyCode::Right | KeyCode::Tab)),
                ));
            }
            KeyCode::Char('?') => {
                self.open(Modal::Help);
                return None;
            }
            KeyCode::Char('c') if self.progress.is_none() => {
                self.open(Modal::Clear);
                return None;
            }
            KeyCode::Char('a') => {
                self.toasts = Default::default();
                self.log_offset = Some(0);
                return None;
            }
            _ if self.page == Page::Settings => {
                match key {
                    KeyCode::Char('s') if self.progress.is_none() => {
                        if self.form.command
                            && self.paths.settings.godot_command.is_none()
                            && self.paths.other_command().is_some()
                        {
                            self.open(Modal::Conflict);
                        } else {
                            self.save_settings();
                        }
                    }
                    KeyCode::Char('g') => self.form.command = !self.form.command,
                    KeyCode::Char('p') => self.form.channel = self.form.channel.next(),
                    KeyCode::Char('t') => self.form.theme = self.form.theme.next(),
                    _ => {}
                }
                return None;
            }
            KeyCode::Char('p') if self.page == Page::Available => {
                self.channel = self.channel.next();
                self.releases.clear();
                self.row = 0;
                self.scroll = 0;
                return self
                    .progress
                    .is_none()
                    .then_some(Job::Releases(self.channel));
            }
            KeyCode::Char('/') => {
                self.open(Modal::Filter);
                return None;
            }
            KeyCode::Esc => {
                self.clear_filters();
                return None;
            }
            KeyCode::Char('m') => {
                self.flavor = self.flavor.next();
                self.row = 0;
                self.scroll = 0;
                return None;
            }
            _ => {}
        }
        if self.progress.is_some() {
            return None;
        }
        if key == KeyCode::Char('f') && self.page == Page::Available {
            return Some(Job::Releases(self.channel));
        }
        if key == KeyCode::Char('r') {
            self.open(Modal::Register);
            return None;
        }
        let id = self.selected()?.to_owned();
        let build = self.builds.iter().find(|b| b.id == id);
        let installed = build.is_some();
        match key {
            KeyCode::Enter | KeyCode::Char('o') if installed => Some(Job::Launch(id)),
            KeyCode::Char('i') | KeyCode::Enter if !installed => Some(Job::Engine(id)),
            KeyCode::Char('t') if build.is_some_and(|b| !b.custom) => Some(Job::Templates(id)),
            KeyCode::Char('g' | 'u' | 'l') if installed => Some(Job::Select {
                id,
                local: key == KeyCode::Char('l'),
            }),
            KeyCode::Char('v') if installed => Some(Job::Verify(id)),
            KeyCode::Char('d') if installed => {
                self.open(Modal::Delete);
                None
            }
            _ => None,
        }
    }
}

// Ratcn owns the modal's focus order. Route arrows through its Tab traversal.
fn modal_navigation(key: &mut event::KeyEvent) {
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
    let mut last = Instant::now();
    let mut spin = last;
    let mut fading = false;
    let mut tick = tokio::time::interval(Duration::from_millis(25));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tick.tick().await;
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
            let fetched = match &job {
                Job::Releases(channel) => Some(*channel),
                _ => None,
            };
            app.finish(job, result);
            // A tab change or a channel toggle may have arrived while this job ran.
            if app.page == Page::Available
                && app.releases.is_empty()
                && fetched != Some(app.channel)
            {
                let next = Job::Releases(app.channel);
                app.begin(&next);
                let handle = tokio::spawn(next.clone().run(app.paths.clone(), tx.clone()));
                task = Some((next, handle));
            }
            fading = false;
        }
        if spin.elapsed() >= Duration::from_millis(90) {
            spinner.calc_next();
            spin = Instant::now()
        }
        let now = app.since.elapsed();
        app.toasts.prune_expired(now);
        let delta = last.elapsed();
        last = Instant::now();
        terminal.draw(|f| {
            ui::render(f, &app, &mut runtime, &mut spinner);
            let area = f.area();
            if app.toasts.is_empty() || app.modal.is_some() || app.log_offset.is_some() {
                if fading {
                    app.effects = EffectManager::default();
                }
                fading = false;
                return;
            }
            if !fading
                && app
                    .toasts
                    .time_until_next_expiry(now)
                    .is_some_and(|d| d <= Duration::from_millis(160))
            {
                app.effects.add_effect(ui::toast_fade(area, app.form.theme));
                fading = true;
            }
            app.effects
                .process_effects(delta.into(), f.buffer_mut(), area);
        })?;
        if !event::poll(Duration::ZERO)? {
            continue;
        }
        let mut event = event::read()?;
        if let CtEvent::Key(key) = &mut event
            && key.kind != KeyEventKind::Release
        {
            if app.modal.is_some() {
                modal_navigation(key);
            } else if key.code == KeyCode::Esc && !app.toasts.is_empty() {
                app.toasts = Default::default();
                continue;
            }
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
                    KeyCode::Char('q') if task.is_none() => break,
                    _ => {}
                }
            }
            continue;
        }
        let mut action = None;
        if let CtEvent::Key(k) = event
            && k.kind != KeyEventKind::Release
            && app.modal.is_none()
        {
            if app.page == Page::Settings && matches!(k.code, KeyCode::Up | KeyCode::Down) {
                let mut fields = vec!["channel", "theme"];
                fields.extend(settings::FIELDS);
                fields.push("command");
                let at = fields
                    .iter()
                    .position(|id| app.focus.contains_path([*id]))
                    .unwrap_or(0);
                let i = if k.code == KeyCode::Down {
                    (at + 1) % fields.len()
                } else {
                    (at + fields.len() - 1) % fields.len()
                };
                app.focus = FocusState::intent([fields[i]]);
                continue;
            }
            let editing = app.page == Page::Settings
                && settings::FIELDS
                    .iter()
                    .any(|id| app.focus.contains_path([*id]));
            if editing && matches!(k.code, KeyCode::Esc | KeyCode::Enter) {
                app.focus = FocusState::intent(["channel"]);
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
            if !editing && k.code == KeyCode::Char('q') && task.is_none() {
                break;
            }
            if !editing || matches!(k.code, KeyCode::Tab | KeyCode::BackTab) {
                action = app.key(k.code);
            }
            if app.log_offset.is_some() {
                continue;
            }
            if (app.modal.is_some()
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
        if let Some(action) = action
            && task.is_none()
        {
            app.begin(&action);
            let handle = tokio::spawn(action.clone().run(app.paths.clone(), tx.clone()));
            task = Some((action, handle));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
