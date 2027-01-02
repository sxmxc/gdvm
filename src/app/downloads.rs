use super::*;
use crate::core::{
    installer::{self, Cancel},
    projects::Project,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Queued,
    Active,
    Installed,
    Failed,
    Blocked,
    Cancelled,
}
use State::*;
pub struct Item {
    pub key: u64,
    pub id: String,
    pub templates: bool,
    pub target: PathBuf,
    versions: PathBuf,
    pub detached: bool,
    pub state: State,
    pub error: String,
    pub progress: Option<Progress>,
    samples: VecDeque<(Instant, u64)>,
    partial: Option<installer::Partial>,
    pub cancel: Cancel,
    parent: Option<u64>,
}
impl Item {
    pub fn component(&self) -> &'static str {
        if self.templates {
            "Templates"
        } else {
            "Editor"
        }
    }
    pub fn pending(&self) -> bool {
        matches!(self.state, Queued | Active)
    }
    pub fn can_cancel(&self) -> bool {
        self.pending() || self.state == Blocked || self.partial.is_some()
    }
    pub fn stage(&self) -> &'static str {
        match self.state {
            Active if self.cancel.stopped() => "Cancelling",
            Active => match &self.progress {
                Some(Progress::Bytes(..)) => "Downloading",
                Some(Progress::Extract(..) | Progress::Stage("Extracting and hashing files")) => {
                    "Extracting"
                }
                Some(
                    Progress::Hash(..)
                    | Progress::Stage("Checking archive SHA-512" | "Comparing existing templates"),
                ) => "Verifying",
                Some(Progress::Stage(s @ ("Installing" | "Checking cache" | "Connecting"))) => s,
                _ => "Preparing",
            },
            Queued => "Queued",
            Installed => "Installed",
            Failed => "Failed",
            Blocked => "Blocked",
            Cancelled => "Cancelled",
        }
    }
    pub fn fraction(&self) -> Option<(u64, u64)> {
        match self.progress {
            Some(
                Progress::Bytes(n, Some(t)) | Progress::Extract(n, t) | Progress::Hash(_, n, t),
            ) if t > 0 && n <= t => Some((n, t)),
            _ => None,
        }
    }
    pub fn status(&self) -> String {
        if let Some((n, t)) = self.fraction() {
            format!("{} {}%", self.stage(), n.saturating_mul(100) / t)
        } else {
            self.stage().into()
        }
    }
    pub fn compact(&self) -> String {
        if let Some((done, total)) = self.fraction() {
            let phase = match self.progress {
                Some(Progress::Bytes(..)) => "↓",
                Some(Progress::Hash(..)) => "Hash",
                _ => "Unzip",
            };
            format!("{phase} {}%", done.saturating_mul(100) / total)
        } else {
            match self.stage() {
                "Downloading" => "↓ …".into(),
                "Checking cache" => "Cache…".into(),
                other => other.into(),
            }
        }
    }
    fn update(&mut self, p: Progress) {
        if let Progress::Bytes(n, _) = p {
            let now = Instant::now();
            if self
                .samples
                .back()
                .is_none_or(|(time, _)| time.elapsed() >= Duration::from_millis(150))
            {
                self.samples.push_back((now, n));
                while self
                    .samples
                    .front()
                    .is_some_and(|(t, _)| t.elapsed().as_secs() >= 6)
                {
                    self.samples.pop_front();
                }
            }
        } else {
            self.samples.clear()
        }
        self.progress = Some(p)
    }
    pub fn rate(&self) -> Option<(u64, Option<u64>)> {
        let &(start, a) = self.samples.front()?;
        let &(end, b) = self.samples.back()?;
        let seconds = end.saturating_duration_since(start).as_secs_f64();
        if seconds < 0.8 || end.elapsed().as_secs() >= 3 || a >= b {
            return None;
        }
        let speed = ((b - a) as f64 / seconds) as u64;
        (speed > 0).then(|| (speed, self.fraction().map(|(n, t)| (t - n).div_ceil(speed))))
    }
}
struct InstalledComponent {
    entry: Entry,
    cache: Option<u64>,
    warning: Option<String>,
}
struct Worker {
    key: u64,
    rx: mpsc::Receiver<Progress>,
    task: JoinHandle<(Result<InstalledComponent>, Option<installer::Partial>)>,
}
struct DefaultRequest {
    waiting_for: Option<u64>,
    previous: Option<String>,
    id: String,
}
#[derive(Default)]
pub struct Downloads {
    pub items: Vec<Item>,
    pub selected: Option<u64>,
    next: u64,
    worker: Option<Worker>,
    limit: std::sync::Arc<std::sync::atomic::AtomicU32>,
    default_request: Option<DefaultRequest>,
    launches: Vec<(u64, Project)>,
}
impl Downloads {
    pub fn set_limit(&self, kib: u32) {
        self.limit.store(kib, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn busy(&self) -> bool {
        self.items.iter().any(Item::pending)
    }
    pub fn queued(&self) -> usize {
        self.items.iter().filter(|i| i.state == Queued).count()
    }
    pub fn current(&self) -> Option<&Item> {
        self.items
            .iter()
            .find(|i| i.state == Active)
            .or_else(|| self.items.iter().find(|i| i.pending()))
    }
    pub fn find(&self, id: &str, tpl: bool) -> Option<&Item> {
        self.items.iter().rev().find(|i| {
            !i.detached
                && i.id == id
                && i.templates == tpl
                && !matches!(i.state, Installed | Cancelled)
        })
    }
    pub fn using(&self, id: &str) -> bool {
        self.items.iter().any(|i| i.id == id && i.pending())
    }
    pub fn selection(&self) -> usize {
        self.items
            .iter()
            .position(|i| Some(i.key) == self.selected)
            .unwrap_or(0)
    }
    pub fn selected(&self) -> Option<&Item> {
        self.items.get(self.selection())
    }
    pub fn reconcile(&mut self, paths: &Paths, builds: &[Entry]) {
        for item in &mut self.items {
            let tpl = builds
                .iter()
                .find(|e| e.id == item.id)
                .and_then(|e| e.build.as_ref())
                .map(|b| b.templates.clone())
                .unwrap_or_else(|| paths.folder(&item.id));
            item.detached =
                item.versions != paths.versions() || (item.templates && item.target != tpl);
        }
    }
    pub fn clear(&mut self) {
        self.items
            .retain(|i| !matches!(i.state, Installed | Cancelled));
        self.selected = self.selected().map(|i| i.key);
    }
    fn add(
        &mut self,
        paths: &Paths,
        id: &str,
        templates: bool,
        target: PathBuf,
        parent: Option<u64>,
    ) -> u64 {
        if let Some(item) = self.find(id, templates)
            && item.target == target
            && item.versions == paths.versions()
        {
            let key = item.key;
            if matches!(item.state, Failed | Blocked) {
                let item = self.get(key);
                item.parent = parent;
                item.state = Queued;
                item.error.clear();
                item.cancel = Cancel::default();
            }
            return key;
        }
        self.next += 1;
        self.items.push(Item {
            key: self.next,
            id: id.into(),
            templates,
            target,
            versions: paths.versions(),
            detached: false,
            parent,
            state: Queued,
            error: String::new(),
            progress: None,
            samples: Default::default(),
            partial: None,
            cancel: Cancel::default(),
        });
        self.next
    }
    fn get(&mut self, key: u64) -> &mut Item {
        self.items.iter_mut().find(|i| i.key == key).unwrap()
    }
    pub fn consumers(&self, key: u64) -> Vec<&Project> {
        self.launches
            .iter()
            .filter(|(k, _)| {
                *k == key
                    || self
                        .items
                        .iter()
                        .any(|i| i.key == *k && i.parent == Some(key))
            })
            .map(|(_, p)| p)
            .collect()
    }
    pub fn dependent(&self, key: u64) -> bool {
        self.items
            .iter()
            .any(|i| i.parent == Some(key) && matches!(i.state, Queued | Blocked))
    }
    fn transition(&mut self, key: u64, state: State, error: String) -> Vec<Project> {
        let item = self.get(key);
        item.state = state;
        if matches!(state, Installed | Cancelled) {
            item.partial = None;
        }
        item.error = error;
        item.samples.clear();
        item.progress = None;
        let mut affected = vec![key];
        for child in self.items.iter_mut().filter(|i| i.parent == Some(key)) {
            match state {
                Installed => child.parent = None,
                Failed if child.state == Queued => {
                    child.state = Blocked;
                    child.error = "Editor installation failed. Retry the editor first.".into();
                    affected.push(child.key)
                }
                Queued if child.state == Blocked => {
                    child.state = Queued;
                    child.error.clear()
                }
                Cancelled if matches!(child.state, Queued | Blocked) => {
                    child.partial = None;
                    child.state = Cancelled;
                    affected.push(child.key)
                }
                _ => (),
            }
        }
        if let Some(request) = &mut self.default_request
            && request
                .waiting_for
                .is_some_and(|key| affected.contains(&key))
        {
            match state {
                Installed => request.waiting_for = None,
                Cancelled | Failed => self.default_request = None,
                _ => (),
            }
        }
        let mut projects = vec![];
        if state != Queued {
            self.launches.retain(|(k, p)| {
                if affected.contains(k) {
                    projects.push(p.clone());
                    false
                } else {
                    true
                }
            });
        }
        projects
    }
    fn cancel(&mut self, key: u64) -> Vec<Project> {
        if self.get(key).state == Active {
            self.get(key).cancel.stop();
            // If publication has already begun it may succeed. Still suppress
            // dependent work, including launches, at the time of the request.
            let projects = self.transition(key, Cancelled, String::new());
            self.get(key).state = Active;
            projects
        } else {
            self.transition(key, Cancelled, String::new())
        }
    }
    fn start(&mut self, paths: Paths) -> Option<String> {
        if self.worker.is_some() {
            return None;
        }
        let item = self
            .items
            .iter_mut()
            .find(|i| i.state == Queued && i.parent.is_none())?;
        item.state = Active;
        let key = item.key;
        let id = item.id.clone();
        let templates = item.templates;
        let cancel = item.cancel.clone();
        let target = item.target.clone();
        let (tx, rx) = mpsc::channel(64);
        let mut partial = item.partial.take();
        let limit = self.limit.clone();
        limit.store(
            paths.settings.download_limit_kib,
            std::sync::atomic::Ordering::Relaxed,
        );
        let task = tokio::spawn(async move {
            let result = async {
                if templates {
                    anyhow::ensure!(
                        paths.load(&id)?.templates == target,
                        "Template destination changed. Review the download again."
                    );
                } else {
                    anyhow::ensure!(
                        paths.versions().join(&id) == target,
                        "Installation directory changed"
                    )
                }
                installer::install_queued(
                    paths.clone(),
                    id.clone(),
                    templates,
                    tx,
                    cancel,
                    &mut partial,
                    &limit,
                )
                .await?;
                tokio::task::spawn_blocking(move || {
                    let entry = Entry::read(&paths, id);
                    if let Some(problem) = &entry.problem {
                        anyhow::bail!("{}", problem.detail)
                    }
                    let warning = if paths.settings.discard_archives {
                        crate::core::storage::discard_archive(
                            &paths,
                            entry.build.as_ref().unwrap(),
                            templates,
                        )
                        .err()
                        .map(|e| format!("Archive retained · {e:#}"))
                    } else {
                        None
                    };
                    Ok(InstalledComponent {
                        entry,
                        cache: paths.cache_size().ok(),
                        warning,
                    })
                })
                .await?
            }
            .await;
            (result, partial)
        });
        self.worker = Some(Worker { key, rx, task });
        Some(format!("{} · {}", item.id, item.component()))
    }
}
impl App {
    pub fn enqueue(&mut self) {
        let Some(p) = self.preview.take() else { return };
        let id = &p.id;
        if self
            .downloads
            .items
            .iter()
            .any(|i| i.id == *id && i.pending() && i.cancel.stopped())
        {
            self.report(
                "Cancellation in progress. Retry when cleanup finishes.".into(),
                true,
            );
            return;
        }
        let mut last = None;
        if self.install_editor && !self.entry(id).is_some_and(|e| e.problem.is_none()) {
            let key =
                self.downloads
                    .add(&self.paths, id, false, self.paths.versions().join(id), None);
            last = Some(key);
            if self.downloads.get(key).state == Queued {
                self.downloads.transition(key, Queued, String::new());
            }
        }
        // Shared work may have completed while this confirmation was open.
        // The explicit templates action still allows comparing installed files.
        if self.install_templates
            && (p.templates || self.templates(id) != TemplateStatus::Installed)
        {
            last = Some(
                self.downloads
                    .add(&self.paths, id, true, p.template_target, last),
            );
        }
        if self.updates.target.take().as_ref() == Some(id) && self.updates.make_default {
            self.downloads.default_request = Some(DefaultRequest {
                waiting_for: last,
                previous: self.global.clone(),
                id: id.clone(),
            });
        }
        if let Some(p) = &self.setup {
            self.followups.retain(|(old, _)| old.path != p.path);
            self.downloads
                .launches
                .retain(|(_, old)| old.path != p.path);
        }
        if last.is_none()
            && self.open_after
            && self.usable(id)
            && let Some(p) = self.setup.take()
        {
            self.followups.push_back((p, id.clone()));
        }
        if let Some(key) = last {
            self.downloads.selected = Some(key);
            if self.open_after
                && let Some(project) = self.setup.take()
            {
                self.downloads.launches.push((key, project));
            }
            self.report(format!("{id} · Queued · [D] Downloads"), false);
        }
        self.setup = None;
    }
    pub(super) fn default_job(&mut self) -> Option<Job> {
        if self
            .downloads
            .default_request
            .as_ref()?
            .waiting_for
            .is_some()
        {
            return None;
        }
        let request = self.downloads.default_request.take()?;
        Some(Job::UpdateDefault {
            id: request.id,
            previous: request.previous,
        })
    }
    pub(super) fn cancel_default(&mut self) {
        self.downloads.default_request = None;
    }
    pub fn cancel_launch(&mut self, path: &std::path::Path) {
        let before = self.followups.len();
        self.followups.retain(|(p, _)| p.path != path);
        let old = self.downloads.launches.len();
        self.downloads.launches.retain(|(_, p)| p.path != path);
        if old != self.downloads.launches.len() || before != self.followups.len() {
            self.report(
                format!("Automatic launch cancelled · {}", path.display()),
                true,
            )
        }
    }
    pub fn download_action(&mut self, c: char) {
        if c == 'c' {
            self.downloads.clear();
            return;
        }
        let Some(item) = self.downloads.selected() else {
            return;
        };
        let key = item.key;
        match c {
            'x' if item.can_cancel() => {
                if self.downloads.dependent(key) || !self.downloads.consumers(key).is_empty() {
                    self.close();
                    self.open(Modal::CancelDownload)
                } else {
                    self.cancel_item(key)
                }
            }
            'r' if item.state == Failed && !item.detached => {
                if self.progress.is_some() {
                    self.dialog_error =
                        Some((0, "Wait for the current operation to finish.".into()));
                    return;
                }
                self.downloads.transition(key, Queued, String::new());
                self.dialog_error = None;
            }
            _ => (),
        }
    }
    pub fn cancel_item(&mut self, key: u64) {
        if !self
            .downloads
            .items
            .iter()
            .any(|i| i.key == key && i.can_cancel())
        {
            return;
        }
        for p in self.downloads.cancel(key) {
            self.log(format!("Automatic launch cancelled · {}", p.path.display()))
        }
        self.report("Download cancellation requested".into(), false)
    }
    pub fn request_quit(&mut self) {
        if self.modal.is_some() {
            self.close()
        }
        self.log_offset = None;
        if self.downloads.busy() {
            self.open(Modal::Quit)
        } else {
            self.quitting = true
        }
    }
    pub fn shutdown(&mut self) {
        self.quitting = true;
        for i in &mut self.downloads.items {
            if i.state == Active {
                i.cancel.stop()
            }
            if i.state == Queued {
                i.state = Cancelled
            }
        }
        self.downloads.launches.clear();
        self.followups.clear();
    }
    pub async fn poll_downloads(&mut self) {
        if let Some(worker) = &mut self.downloads.worker {
            let item = self
                .downloads
                .items
                .iter_mut()
                .find(|i| i.key == worker.key)
                .unwrap();
            while let Ok(p) = worker.rx.try_recv() {
                item.update(p)
            }
            if !worker.task.is_finished() {
                return;
            }
            let worker = self.downloads.worker.take().unwrap();
            let key = worker.key;
            let (result, partial) = worker.task.await.unwrap_or_else(|e| (Err(e.into()), None));
            let item = self.downloads.get(key);
            item.partial = partial;
            let id = item.id.clone();
            let tpl = item.templates;
            let label = format!("{} · {}", id, item.component());
            let (state, error) = match result {
                Ok(InstalledComponent {
                    entry,
                    cache,
                    warning,
                }) => {
                    // A concurrent foreground registration or removal owns the rest of the library.
                    let selected = self.selected().map(str::to_owned);
                    let choice = self
                        .choices()
                        .get(self.projects.choice)
                        .map(|id| id.to_string());
                    self.builds.retain(|e| e.id != id);
                    self.builds.push(entry);
                    crate::core::library::sort_entries(&mut self.builds);
                    self.restore_row(selected.as_deref());
                    if matches!(self.modal, Some(Modal::ChoosePin | Modal::OpenWith))
                        && let Some(choice) = choice
                        && let Some(pos) = self.choices().iter().position(|id| *id == choice)
                    {
                        self.projects.choice = pos
                    }
                    if let Some(cache) = cache {
                        self.cache = cache
                    }
                    if !tpl {
                        self.projects.refresh(false)
                    }
                    if tpl {
                        self.damaged_templates.remove(&id);
                        self.checks.remove(&id);
                    }
                    if let Some(warning) = warning {
                        self.report(format!("{label} installed · {warning}"), true);
                    } else {
                        self.report(format!("{label} installed"), false);
                    }
                    (Installed, String::new())
                }
                Err(_) if item.cancel.stopped() => {
                    self.report(format!("{label} cancelled"), false);
                    (Cancelled, String::new())
                }
                Err(e) => {
                    if e.is::<crate::core::verifier::TemplateFailure>() {
                        self.damaged_templates.insert(id.clone());
                    }
                    let note = if tpl && self.entry(&id).is_some() {
                        " · editor still available"
                    } else {
                        ""
                    };
                    self.report(format!("{label} failed{note} · [D] Retry · {e:#}"), true);
                    (Failed, format!("{e:#}"))
                }
            };
            for p in self.downloads.transition(key, state, error) {
                if state == Installed && !self.quitting {
                    self.followups.push_back((p, id.clone()));
                } else {
                    self.log(format!("Automatic launch cancelled · {}", p.path.display()))
                }
            }
            self.library_revision += 1;
            self.invalidate_sizes();
        }
        if !self.quitting
            && let Some(label) = self.downloads.start(self.paths.clone())
        {
            self.log(format!("…  {label}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn paths() -> Paths {
        Paths {
            cwd: "project".into(),
            root: "home".into(),
            templates: "templates".into(),
            settings: Default::default(),
        }
    }
    fn pair(q: &mut Downloads, id: &str) -> (u64, u64) {
        let paths = paths();
        let a = q.add(&paths, id, false, paths.versions().join(id), None);
        let b = q.add(&paths, id, true, paths.folder(id), Some(a));
        (a, b)
    }
    #[test]
    fn shared_requests_retry_and_independent_cancellation() {
        let mut q = Downloads::default();
        let (a, b) = pair(&mut q, "4.5-stable");
        let (c, d) = pair(&mut q, "4.5-stable-mono");
        assert_eq!(pair(&mut q, "4.5-stable"), (a, b));
        q.launches.push((a, Project::default()));
        q.launches.push((b, Project::default()));
        assert_eq!(q.queued(), 4);
        assert_eq!(q.consumers(a).len(), 2);
        assert_eq!(q.transition(a, Failed, "offline".into()).len(), 2);
        assert_eq!(q.get(b).state, Blocked);
        assert_eq!(q.current().unwrap().key, c);
        q.selected = Some(a);
        q.cancel(d);
        q.clear();
        assert_eq!(q.selected().unwrap().key, a);
        assert_eq!(q.items.len(), 3);
        q.transition(a, Queued, String::new());
        assert_eq!(q.get(b).state, Queued);
        assert!(q.transition(a, Installed, String::new()).is_empty());
        assert!(q.get(b).parent.is_none());
        q.transition(b, Failed, "missing templates".into());
        q.transition(b, Queued, String::new());
        assert_eq!(q.current().unwrap().key, b);
        q.cancel(b);
        assert_eq!(q.get(a).state, Installed);
        assert_eq!(q.current().unwrap().key, c);
        q.cancel(c);
        assert!(!q.busy());
    }
    #[test]
    fn cancelling_parent_stops_children_even_if_publication_completes() {
        let mut q = Downloads::default();
        let (a, b) = pair(&mut q, "4.4-stable");
        q.launches.push((b, Project::default()));
        q.get(a).state = Active;
        assert_eq!(q.cancel(a).len(), 1);
        assert!(q.get(a).cancel.stopped());
        assert_eq!(q.get(b).state, Cancelled);
        assert!(q.transition(a, Installed, String::new()).is_empty());
        assert!(!q.busy());
    }
    #[test]
    fn transfer_metrics_expire_and_reset_between_stages() {
        let mut q = Downloads::default();
        let (a, _) = pair(&mut q, "4.4-stable");
        let i = q.get(a);
        i.state = Active;
        i.update(Progress::Bytes(100, None));
        assert_eq!(i.status(), "Downloading");
        i.samples.front_mut().unwrap().0 -= Duration::from_secs(2);
        i.update(Progress::Bytes(300, None));
        assert_eq!(i.rate().unwrap().1, None);
        i.samples.back_mut().unwrap().0 -= Duration::from_secs(4);
        assert!(i.rate().is_none());
        i.update(Progress::Bytes(300, Some(300)));
        assert_eq!(i.status(), "Downloading 100%");
        i.update(Progress::Stage("Extracting and hashing files"));
        assert_eq!(i.status(), "Extracting");
        assert!(i.rate().is_none());
    }
}
