mod job;
use job::{Job, Outcome};

use crate::{
    core::{Build, installer::Progress, paths::Paths},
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
use ratatui::{Terminal, backend::CrosstermBackend, style::Color};
use ratcn::{
    InputState, Toast, ToasterState,
    runtime::{Event, EventResult, FocusState, ModalState, Ratcn},
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::stdout,
    time::{Duration, Instant},
};
use tachyonfx::{EffectManager, Motion, fx};
use tokio::{sync::mpsc, task::JoinHandle};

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
            Self::Mono => ".NET",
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
    Register,
    Delete,
    Filter,
}
pub enum Msg {
    Focus(FocusState),
    Tab(bool),
    Row(usize),
    Move(usize, usize),
    Scroll(usize),
    Edit(usize, InputState),
    Close,
    Accept,
}
pub struct App {
    pub paths: Paths,
    pub builds: Vec<Build>,
    pub releases: Vec<String>,
    pub available: bool,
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
    pub fn new(paths: Paths) -> Self {
        let mut app = Self {
            paths,
            builds: vec![],
            releases: vec![],
            available: false,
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
        app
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
        self.global = self.paths.global()?;
        self.local = self.paths.local()?;
        self.cache = self
            .paths
            .root
            .join("cache")
            .read_dir()
            .into_iter()
            .flatten()
            .chain(self.paths.downloads().read_dir().into_iter().flatten())
            .flatten()
            .filter_map(|e| e.metadata().ok())
            .filter(|m| m.is_file())
            .map(|m| m.len())
            .sum();
        self.row = self.row.min(self.ids().len().saturating_sub(1));
        self.scroll = self.scroll.min(self.row);
        Ok(())
    }
    pub fn ids(&self) -> Vec<&str> {
        let mut ids: Vec<_> = if self.available {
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
    fn fade(&mut self) {
        self.effects
            .add_effect(fx::fade_from(Color::DarkGray, Color::Black, 145));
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
        self.fade()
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
        self.log(format!("…  {}", self.operation));
        self.progress = Some(Progress::Stage("Starting"));
    }
    fn finish(&mut self, job: Job, result: Result<Outcome>) {
        self.progress = None;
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
                        format!("{} release builds available", self.releases.len())
                    }
                    Outcome::Changed => format!("{} complete", job.label()),
                };
                if let Job::Remove(id) | Job::Templates(id) = &job {
                    self.checks.remove(id);
                }
                self.report(message, false);
                self.refresh();
                if let Job::Register { id, .. } = job {
                    self.available = false;
                    self.clear_filters();
                    self.row = self.builds.iter().position(|b| b.id == id).unwrap_or(0);
                    self.scroll = self.row;
                }
                self.effects.add_effect(fx::sweep_in(
                    Motion::LeftToRight,
                    12,
                    2,
                    Color::DarkGray,
                    260,
                ));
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
                self.available = tab;
                self.focus = FocusState::intent(["builds"]);
                self.row = 0;
                self.scroll = 0;
                self.fade();
                if tab && self.releases.is_empty() && self.progress.is_none() {
                    return Some(Job::Releases);
                }
            }
            Msg::Row(i) => self.row = i,
            Msg::Move(i, offset) => {
                self.row = i;
                self.scroll = offset;
            }
            Msg::Scroll(i) => self.scroll = i,
            Msg::Edit(i, value) => self.inputs[i] = value,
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
    fn key(&mut self, key: KeyCode) -> Option<Job> {
        match key {
            KeyCode::Left | KeyCode::Right | KeyCode::Tab => {
                return self.update(Msg::Tab(!self.available));
            }
            KeyCode::Char('/') => {
                self.open(Modal::Filter);
                return None;
            }
            KeyCode::Esc => {
                self.clear_filters();
                return None;
            }
            KeyCode::Char('a') => {
                self.toasts = Default::default();
                self.log_offset = Some(0);
                return None;
            }
            KeyCode::Char('m') => {
                self.flavor = self.flavor.next();
                self.fade();
                self.row = 0;
                self.scroll = 0;
                return None;
            }
            _ => {}
        }
        if self.progress.is_some() {
            return None;
        }
        if key == KeyCode::Char('f') && self.available {
            return Some(Job::Releases);
        }
        if key == KeyCode::Char('r') {
            self.open(Modal::Register);
            return None;
        }
        let id = self.selected()?.to_owned();
        let build = self.builds.iter().find(|b| b.id == id);
        let installed = build.is_some();
        match key {
            KeyCode::Char('i') if !installed => Some(Job::Engine(id)),
            KeyCode::Char('t') if build.is_some_and(|b| !b.custom) => Some(Job::Templates(id)),
            KeyCode::Char('u' | 'l') if installed => Some(Job::Select {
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
    let mut app = App::new(paths.clone());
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
            app.finish(job, result);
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
            if app.toasts.is_empty() {
                fading = false;
            }
            if !fading
                && app
                    .toasts
                    .time_until_next_expiry(now)
                    .is_some_and(|d| d <= Duration::from_millis(200))
            {
                app.effects
                    .add_effect(fx::dissolve(200).with_area(ui::toast_area(area)));
                fading = true;
            }
            app.effects
                .process_effects(delta.into(), f.buffer_mut(), area);
        })?;
        if !event::poll(Duration::ZERO)? {
            continue;
        }
        let event = event::read()?;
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
            if k.code == KeyCode::Char('q') && task.is_none() {
                break;
            }
            action = app.key(k.code);
            if app.log_offset.is_some() {
                continue;
            }
            if (app.modal.is_some()
                || matches!(k.code, KeyCode::Tab | KeyCode::Left | KeyCode::Right))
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
            let handle = tokio::spawn(action.clone().run(paths.clone(), tx.clone()));
            task = Some((action, handle));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
