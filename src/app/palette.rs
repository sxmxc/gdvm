use super::*;

pub struct Command {
    pub key: char,
    pub name: &'static str,
    pub reason: Option<&'static str>,
}
impl Command {
    pub fn shortcut(&self) -> String {
        match self.key {
            '\n' => "Enter".into(),
            '\x1b' => "Esc".into(),
            '\t' => "Tab".into(),
            c => c.to_string(),
        }
    }
}
impl App {
    pub fn commands(&self) -> Vec<Command> {
        let query = if self.modal == Some(Modal::Palette) {
            self.inputs[0].value().trim().to_lowercase()
        } else {
            String::new()
        };
        self.matching_commands(&query)
    }
    pub fn matching_commands(&self, query: &str) -> Vec<Command> {
        let mut commands = vec![];
        let busy = self
            .progress
            .is_some()
            .then_some("Wait for the current operation");
        let downloads = self
            .downloads
            .busy()
            .then_some("Wait for downloads to finish");
        let mut add = |key, name: &'static str, reason| {
            let command = Command { key, name, reason };
            if query.split_whitespace().all(|word| {
                name.to_lowercase().contains(word) || command.shortcut().to_lowercase() == word
            }) {
                commands.push(command);
            }
        };
        if self.page != Page::Settings {
            add('/', "Search", None);
            add('\x1b', "Reset filters and sorting", None);
            add('f', "Refresh current view", busy);
            add(
                'H',
                "Restore startup directory",
                busy.or(
                    (self.paths.cwd == self.startup_dir).then_some("Already at startup directory")
                ),
            );
        }
        match self.page {
            Page::Installed | Page::Available => {
                let id = self.selected();
                let entry = id.and_then(|id| self.entry(id));
                let build = entry.and_then(|e| e.build.as_ref());
                let select = id.is_none().then_some("Select a build");
                let installed = busy
                    .or(select)
                    .or(entry.is_none().then_some("Install this editor first"));
                let working = installed.or(entry
                    .is_some_and(|e| e.problem.is_some())
                    .then_some("Editor unavailable"));
                let official = working.or(build
                    .is_some_and(|b| b.custom)
                    .then_some("Requires an official build"));
                let in_use = id
                    .is_some_and(|id| self.downloads.using(id))
                    .then_some("Build in use by downloads");
                add('F', "Filter by status and sort builds", None);
                add('m', "Cycle edition", None);
                add(
                    '*',
                    if id.is_some_and(|id| self.view.history.favorites.contains(id)) {
                        "Remove from favorites"
                    } else {
                        "Add to favorites"
                    },
                    select,
                );
                add('S', "Storage and selective cleanup", busy.or(downloads));
                if self.page == Page::Available {
                    add('p', "Change release channel", None);
                    add('n', "Read release notes", busy.or(select));
                } else {
                    add(
                        'U',
                        "Check for updates",
                        official.or(id
                            .is_some_and(|id| self.update_channel(id).is_none())
                            .then_some("Unsupported channel")),
                    );
                    add('j', "Show pinned projects", busy.or(select));
                }
                if entry.is_some_and(|e| e.problem.is_some()) {
                    add('\n', "Review paths", busy);
                } else if entry.is_some() {
                    add('\n', "Launch editor", working);
                } else {
                    add('\n', "Review installation", busy.or(select));
                }
                add('t', "Install or compare export templates", official);
                add('v', "Verify installed files", working.or(in_use));
                add('P', "Show full paths", select);
                add('g', "Set global default", working);
                add('l', "Pin editor here", working);
                add(
                    'u',
                    "Unpin this folder",
                    busy.or((!self.can_unpin()).then_some("No local pin here")),
                );
                add(
                    'k',
                    "Check or install missing pin",
                    busy.or((!self.missing_pin()
                        || self.broken_pin()
                        || matches!(self.pin_state, PinState::Custom | PinState::Checking))
                    .then_some("No missing official pin")),
                );
                add('r', "Register custom editor", busy);
                add(
                    'd',
                    if build.is_some_and(|b| b.custom) {
                        "Unregister editor"
                    } else {
                        "Delete managed editor"
                    },
                    installed
                        .or(in_use)
                        .or(downloads)
                        .or(build.is_none().then_some("Unreadable registration")),
                );
            }
            Page::Projects => {
                let p = self.selected_project();
                let selected = busy.or(p.is_none().then_some("Select a project"));
                let present = selected.or(p
                    .is_some_and(|p| p.missing)
                    .then_some("Locate the project first"));
                let valid = present.or(p
                    .is_some_and(|p| p.error.is_some())
                    .then_some("Check project errors"));
                let id = p.and_then(|p| p.engine(self.global.as_deref()));
                let ready = valid.or(id
                    .is_none_or(|id| !self.usable(id))
                    .then_some("Set up a working editor first"));
                let choices = valid.or(self
                    .choices()
                    .is_empty()
                    .then_some("Install or register an editor"));
                let problem = p.is_some_and(|p| p.error.is_some())
                    || id.is_some_and(|s| self.entry(s).is_some() && !self.usable(s));
                add(
                    '\n',
                    if p.is_some_and(|p| p.missing) {
                        "Locate project"
                    } else if problem {
                        "Review paths"
                    } else if id.is_some_and(|id| {
                        !self.usable(id) && crate::core::github::channel(id) == "CUSTOM"
                    }) {
                        "Register custom editor"
                    } else if id.is_none() {
                        "Choose editor"
                    } else if ready.is_some() {
                        "Review setup"
                    } else {
                        "Open in editor"
                    },
                    if problem || p.is_some_and(|p| p.missing) {
                        selected
                    } else if id.is_none() {
                        choices
                    } else {
                        valid
                    },
                );
                add('g', "Run game", ready);
                add('w', "Open with another editor", choices);
                add('l', "Change project pin", choices);
                add(
                    'u',
                    "Remove project pin",
                    valid.or(p
                        .is_none_or(|p| !p.owns_pin())
                        .then_some("No local project pin")),
                );
                add(
                    't',
                    "Install or compare export templates",
                    ready.or(id
                        .and_then(|id| self.entry(id)?.build.as_ref())
                        .is_some_and(|b| b.custom)
                        .then_some("Requires an official build")),
                );
                add('o', "Set working directory", present);
                if let Some(desktop) = self.desktop {
                    add('O', desktop.label(), present);
                }
                add('P', "Show full paths", selected);
                add(
                    'L',
                    "Locate missing project",
                    selected.or(p
                        .is_some_and(|p| !p.missing)
                        .then_some("Project already located")),
                );
                add('r', "Register project", busy);
                add(
                    'R',
                    "Register missing custom editor",
                    valid.or(id
                        .is_none_or(|id| self.entry(id).is_some())
                        .then_some("No missing editor")),
                );
                add('d', "Forget project", selected);
            }
            Page::Settings => {
                add('1', "Appearance · layout and theme", None);
                add('j', "Project discovery settings", None);
                add('p', "Cycle default channel", None);
                add('t', "Preview next theme", None);
                add('g', "Toggle godot command", None);
                add('x', "Toggle archive deletion after install", None);
                add('s', "Save settings", busy);
                add(
                    'd',
                    "Discard changes",
                    (!self.form.dirty(&self.paths)).then_some("No unsaved changes"),
                );
            }
        }
        add('D', "Manage downloads", None);
        add('c', "Clear download cache", busy.or(downloads));
        add('a', "View activity", None);
        add('?', "Keyboard shortcuts", None);
        add('\t', "Switch to next tab", None);
        add('q', "Quit gdvm", None);
        let order = self.item_keys();
        commands.sort_by_key(|c| {
            (
                c.reason.is_some(),
                order
                    .iter()
                    .position(|k| *k == c.key)
                    .unwrap_or(order.len()),
            )
        });
        commands
    }
    pub fn item_keys(&self) -> &'static [char] {
        match self.page {
            Page::Projects => &['\n', 'g', 'w', 'l', 'u', 'o', 'O', 'P', 't', 'L', 'R', 'd'],
            Page::Installed => &['\n', 't', 'U', '*', 'j', 'P', 'v', 'g', 'l', 'u', 'd'],
            Page::Available => &['\n', 'n', '*', 'P', 't', 'v', 'g', 'l', 'u', 'd'],
            Page::Settings => &[],
        }
    }
    pub(super) fn execute_command(&mut self, key: char) -> Option<Job> {
        let command = self.commands().into_iter().find(|c| c.key == key)?;
        if command.reason.is_some() {
            return None;
        }
        if self.menu {
            self.update(Msg::Menu(false));
        } else if self.modal == Some(Modal::Palette) {
            self.close();
        }
        match command.key {
            'q' => {
                self.request_quit();
                None
            }
            '\x1b' => self.key(KeyCode::Esc),
            '\t' => self.key(KeyCode::Tab),
            '\n' => self.key(KeyCode::Enter),
            c => self.key(KeyCode::Char(c)),
        }
    }
}
