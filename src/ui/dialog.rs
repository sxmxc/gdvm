use super::{App, Modal, Msg, Surface, Theme, management, middle, size};
use crate::app::{Page, REGISTER_FIELDS};
use ratatui::{
    layout::{Constraint::*, Layout, Rect},
    style::Stylize,
    text::Span,
    widgets::{Clear, Padding, Paragraph},
};
use ratcn::{
    Button, Input, InputState,
    runtime::{Component, Event, EventCtx, EventResult, KeyCode, ScopeOptions, TabWrap},
};

pub(super) fn field(
    ctx: &mut Surface<'_>,
    title: &'static str,
    input: Input<App, Msg>,
    state: &InputState,
    error: Option<&str>,
    area: Rect,
) {
    let app = ctx.state();
    let ui = Theme::new(app.theme());
    let focused = if app.modal.is_some() {
        app.focus.contains_path(["dialog", title])
    } else {
        app.focus.contains_path([title])
    };
    let [label, row, hint] = Layout::vertical([Length(1); 3]).areas(area);
    let [left, body, right] = Layout::horizontal([Length(1), Min(0), Length(1)]).areas(row);
    let masked = title == crate::app::settings::FIELDS[3];
    let value = if masked {
        "•".repeat(state.value().chars().count())
    } else {
        state.value().to_owned()
    };
    let width = body.width as usize;
    let length = Span::raw(&value).width();
    let label_text = if focused {
        format!("▶ {title}")
            .bold()
            .underlined()
            .fg(ui.controls.primary)
    } else {
        format!("  {title}").fg(ui.controls.muted_foreground)
    };
    ctx.paint_widget(label_text, label);
    ctx.component(title, input, body);
    if !focused && length > width {
        ctx.paint_widget(Clear, body);
        ctx.paint_widget(
            Paragraph::new(middle(&value, width))
                .bg(ui.controls.background)
                .fg(ui.controls.foreground),
            body,
        );
    } else if focused && width > 0 {
        // Reserve the end cells so neither ellipsis can overwrite the caret.
        let before = Span::raw(value.chars().take(state.cursor()).collect::<String>()).width();
        let glyph = value
            .chars()
            .nth(state.cursor())
            .map_or(1, |c| Span::raw(c.to_string()).width().max(1));
        let start = (state.editor().scroll_offset().1 as usize)
            .max((before + glyph).saturating_sub(width))
            .min(before);
        if start > 0 {
            ctx.paint_widget("…".bold(), left);
        }
        if length > start + width {
            ctx.paint_widget("…".bold(), right);
        }
    }
    if let Some(message) = error {
        ctx.paint_widget(
            Paragraph::new(middle(message, hint.width as usize))
                .fg(ui.controls.destructive)
                .bold(),
            hint,
        );
    }
}

pub(super) struct Dialog {
    kind: Modal,
    max_scroll: u16,
}

fn help(page: Page) -> String {
    let mut lines = match page {
        Page::Projects => vec![
            "↑↓ PgUp PgDn Home End   Select a project",
            "/  Esc       Search name or path / reset",
            "Enter        Open, locate or review missing editor",
            "g            Run game with the resolved engine",
            "w            Open with another editor once",
            "o / H        Set working directory / restore startup directory",
            "Shift+O      Open folder (formerly o) when available",
            "l / u        Change project pin / remove local pin",
            "t / P        Templates / full paths",
            "r / d / f    Register / forget / refresh discovery",
            "R            Register a missing custom editor",
        ],
        Page::Settings => vec![
            "j            Project discovery and directories",
            "1–6          Switch category · 1 Appearance",
            "↑ ↓          Move between fields and categories",
            "Space/Enter  Open selector or choose · Esc closes",
            "p / t        Default channel / preview theme",
            "g / x        Toggle godot command / delete archives after install",
            "← →          Move caret while editing",
            "Tab / ⇧Tab   Next / previous field while editing",
            "Esc / Enter  Finish editing a field",
            "s / d        Save all / discard changes",
        ],
        Page::Available | Page::Installed => {
            let mut rows = if page == Page::Available {
                vec![
                    "Enter / i    Review download or launch installed editor",
                    "n            Release notes · b opens GitHub",
                    "p / f        Change channel / refresh releases",
                ]
            } else {
                vec![
                    "Enter / o    Launch selected editor once",
                    "r / d        Register / delete or unregister",
                    "j            View pinned projects",
                    "U            Check for updates · n for release notes",
                ]
            };
            rows.extend([
                "↑ ↓          Select row    PgUp PgDn    Move by page",
                "Home / End   First / last build",
                "H            Restore startup directory",
                "/   m   Esc  Search / change edition / reset filters",
                "F / *        Filter and sort / toggle favorite",
                "S            Review storage and clean up components",
                "g / l / u    Confirm default / pin here / unpin here",
                "t / v / P    Get or compare templates / verify / paths",
                "k / f        Check or install pin / refresh current view",
            ]);
            rows
        }
    };
    if page != Page::Settings {
        lines.insert(0, "Space        Actions for the selected row");
    }
    lines.insert(0, "Ctrl+P       Search and run commands");
    lines.extend([
        "",
        "Tab / ⇧Tab   Switch views outside text fields",
        "a / c        Activity / clear download cache",
        "D            Downloads · x cancel, r retry, c clear finished",
        "q            Quit · confirm cancellation if downloading",
        "",
        "▸ selected    ♥ favorite    -mono C#/.NET",
    ]);
    lines.join("\n")
}

impl Dialog {
    pub fn new(kind: Modal) -> Self {
        Self {
            kind,
            max_scroll: 0,
        }
    }

    fn content(&self, app: &App) -> (&'static str, String, &'static str) {
        let id = app
            .dialog_id
            .as_deref()
            .or_else(|| app.selected())
            .unwrap_or_default();
        let build = app.entry(id).and_then(|e| e.build.as_ref());
        let pin = app.paths.cwd.join(".godot-version");
        match self.kind {
            Modal::Palette => ("Commands", String::new(), ""),
            Modal::Global => (
                "Change global default",
                format!(
                    "Current     {}\nProposed    {id}\n\nProjects without a pin will use the new default.",
                    app.global.as_deref().unwrap_or("None")
                ),
                "Set default",
            ),
            Modal::Criteria => ("Filter and sort builds", String::new(), "Apply"),
            Modal::Storage => (
                "Storage · installed files and archives",
                String::new(),
                if app.pending_confirmation() {
                    ""
                } else {
                    "Review removal"
                },
            ),
            Modal::Cleanup => {
                let part = &app.view.inventory.parts[app.view.choice];
                let mut text = format!(
                    "{} · {}\n{}\n\nReclaim {} ({} bytes)\n",
                    part.id,
                    part.kind.label(),
                    part.path.display(),
                    size(part.bytes.unwrap_or_default()),
                    part.bytes.unwrap_or_default()
                );
                if part.kind == crate::core::storage::Kind::Templates {
                    text.push_str("\nExporting will require reinstalling templates.\n");
                } else {
                    text.push_str("\nInstalled files stay in place.\n");
                }
                for p in &app.projects.rows {
                    if p.engine(app.global.as_deref()) == Some(id) {
                        text.push_str(&format!("\n{} · {}", p.meta.name, p.path.display()));
                    }
                }
                if app.references_unknown() {
                    text.push_str("\nSome project references are unknown.");
                }
                ("Delete component", text, "Delete component")
            }
            Modal::Notes => ("Release notes", app.updates.notes.clone(), "Close"),
            Modal::Updates => (
                "Available updates",
                String::new(),
                if app.candidates(id).is_empty() {
                    ""
                } else {
                    "Review update"
                },
            ),
            Modal::ReviewUpdate => (
                "Review side-by-side update",
                app.update_review(),
                "Choose components",
            ),
            Modal::Help => ("Keyboard shortcuts", help(app.page), "Close"),
            Modal::Register => ("Register custom build", String::new(), "Register"),
            Modal::Filter => (
                if app.page == Page::Projects {
                    "Search projects · name or path"
                } else {
                    "Search builds"
                },
                String::new(),
                "Apply",
            ),
            Modal::Delete => {
                let dir = app.paths.versions().join(id);
                let (title, action) = if let Some(b) = build.filter(|b| b.custom) {
                    (
                        "Unregister custom editor",
                        format!(
                            "Remove only this registration:\n{}\nKeep executable:\n{}",
                            dir.join("manifest.json").display(),
                            b.binary.display()
                        ),
                    )
                } else {
                    (
                        "Delete managed editor",
                        format!(
                            "Permanently delete this directory and its contents:\n{}",
                            dir.display()
                        ),
                    )
                };
                let Some(refs) = &app.references else {
                    return (
                        title,
                        format!("{id}\n{action}\n\nChecking project pins…"),
                        "",
                    );
                };
                let global = if app.global.as_deref() == Some(id) {
                    "will be cleared"
                } else {
                    "unchanged"
                };
                let deps = &app.affected;
                let other = refs
                    .files
                    .iter()
                    .filter(|file| {
                        !deps.iter().any(|p| {
                            p.pin.as_ref().is_some_and(|(dir, _)| {
                                crate::core::projects::same(&dir.join(".godot-version"), file)
                            })
                        })
                    })
                    .collect::<Vec<_>>();
                let mut pins = if other.is_empty() {
                    String::new()
                } else {
                    format!(
                        "These .godot-version pins will remain and point to a missing editor:\n{}",
                        other
                            .iter()
                            .map(|p| p.display().to_string())
                            .collect::<Vec<_>>()
                            .join("\n")
                    )
                };
                if !deps.is_empty() {
                    pins.push_str("\nThese projects will need this editor or a new pin.\nTheir pins will remain unchanged.");
                    for p in deps {
                        pins.push_str(&format!(
                            "\n{} · {} · {}",
                            p.meta.name,
                            p.source(app.global.as_deref()),
                            app.paths.display_path(&p.path)
                        ))
                    }
                }
                if refs.incomplete
                    || app.projects.incomplete
                    || app.projects.scanning()
                    || app.projects.readonly
                {
                    pins.push_str("\nWarning: Some paths could not be checked.");
                }
                let mut options = String::new();
                if build.is_some_and(|b| !b.custom) {
                    for part in app.components() {
                        let key = part.kind.key();
                        let mark = if app.view.extras.contains(&key) {
                            "x"
                        } else {
                            " "
                        };
                        options.push_str(&format!(
                            "\n[{mark}] [{key}] Also delete {} · {}\n{}",
                            part.kind.label(),
                            size(part.bytes.unwrap_or_default()),
                            part.path.display()
                        ));
                    }
                    let bytes: u64 = app.removal_parts().iter().filter_map(|p| p.bytes).sum();
                    options.push_str(&format!("\nReclaim {} ({bytes} bytes)", size(bytes)));
                    if app.pending_confirmation() {
                        options.push_str("\nProtected or unreadable files. Cleanup unavailable.");
                    }
                }
                (
                    title,
                    format!("{id}\n{action}\n{options}\nGlobal Default: {global}\n{pins}"),
                    if app.pending_confirmation() {
                        ""
                    } else {
                        title
                    },
                )
            }
            Modal::Clear => {
                let title = "Clear download cache";
                if app.pending_confirmation() {
                    return (title, "Checking archives…".into(), "");
                }
                let archives = app.view.inventory.archives();
                let bytes: u64 = archives.iter().filter_map(|p| p.bytes).sum();
                let mut text = format!(
                    "Reclaim {} ({bytes} bytes).\nInstalled editors, templates and unverified files stay in place.\n",
                    size(bytes)
                );
                if archives.is_empty() {
                    text.push_str("\nNo managed archives to clear.")
                }
                for p in archives {
                    text.push_str(&format!("\n{}", p.path.display()));
                }
                (title, text, "Clear cache")
            }
            Modal::Conflict => (
                "Enable godot shim command",
                format!(
                    "Another godot command is on PATH:\n{}\n\nEnabling the shim may change which editor opens.\nThe existing program will stay in place.",
                    app.conflict
                        .as_deref()
                        .unwrap_or(std::path::Path::new(""))
                        .display()
                ),
                "Enable godot shim command",
            ),
            Modal::Pin => (
                "Pin here",
                format!(
                    "Write {id} to:\n{}\n\nThis replaces any pin in this folder. Parent pins stay in place.",
                    pin.display()
                ),
                "Pin here",
            ),
            Modal::Unpin => (
                "Unpin this folder",
                format!(
                    "Remove the pin for {} by deleting:\n{}\n\nThe nearest parent pin or global default will apply.",
                    app.local.as_deref().unwrap_or_default(),
                    pin.display()
                ),
                "Unpin",
            ),
            Modal::Paths if app.page == Page::Projects => {
                let p = app.projects.subject.as_ref().unwrap();
                let pin = p
                    .pin
                    .as_ref()
                    .map(|(dir, _)| dir.join(".godot-version").display().to_string())
                    .unwrap_or_else(|| "None".into());
                let mut info = format!(
                    "{}\n{}\n\nVersion file\n{pin}",
                    p.meta.name,
                    p.path.display()
                );
                info.push_str(&format!(
                    "\n\nLast launch through GDVM · {}",
                    app.last_launch(p)
                ));
                if let Some(e) = &p.error {
                    info.push_str(&format!("\n{e}"))
                }
                if let Some(id) = p.engine(app.global.as_deref()) {
                    let (binary, tpl) = app
                        .entry(id)
                        .and_then(|e| e.build.as_ref())
                        .map(|b| (b.binary.clone(), b.templates.clone()))
                        .unwrap_or_else(|| (app.paths.versions().join(id), app.paths.folder(id)));
                    info.push_str(&format!(
                        "\n\nEditor · {id}\n{}\n\nTemplates\n{}",
                        binary.display(),
                        tpl.display()
                    ))
                }
                ("Full paths", info, "Close")
            }
            Modal::Paths => {
                if let Some(problem) = app.entry(id).and_then(|e| e.problem.as_ref()) {
                    return (
                        "Full paths",
                        format!(
                            "{id}\n{}\n{}\n\nManifest\n{}\n\nRestore the files, then press f in Installed.",
                            problem.label,
                            problem.detail,
                            app.paths
                                .versions()
                                .join(id)
                                .join("manifest.json")
                                .display()
                        ),
                        "Close",
                    );
                }
                let engine = build
                    .map(|b| b.binary.clone())
                    .unwrap_or_else(|| app.paths.versions().join(id));
                let templates = build
                    .map(|b| b.templates.clone())
                    .unwrap_or_else(|| app.paths.folder(id));
                let source = app
                    .pin_dir
                    .as_ref()
                    .map(|dir| format!("\n\nCurrent pin\n{}", dir.join(".godot-version").display()))
                    .unwrap_or_default();
                let label = if build.is_some() {
                    "Executable"
                } else {
                    "Install directory"
                };
                (
                    "Full paths",
                    format!(
                        "{id}\nSHA-512 · {3}\n{4}\n\n{label}\n{0}\n\nExport templates\n{1}{source}\n\nPin here\n{2}",
                        engine.display(),
                        templates.display(),
                        pin.display(),
                        app.checks.get(id).map(String::as_str).unwrap_or(
                            if build.is_some_and(|b| b.custom) {
                                "Local baseline"
                            } else if build.is_some() {
                                "Checked on install"
                            } else {
                                "On install"
                            }
                        ),
                        if app.update_channel(id).is_some() {
                            app.update_summary(id)
                        } else {
                            String::new()
                        }
                    ),
                    "Close",
                )
            }
            Modal::Download => {
                if app.preview.is_none() {
                    return (
                        "Download",
                        "Checking release assets, cache and available space…".into(),
                        "",
                    );
                }
                (
                    if app.setup.is_some() {
                        "Install project requirements"
                    } else if app.install_editor {
                        "Install Godot"
                    } else {
                        "Install components"
                    },
                    String::new(),
                    if app.pending_confirmation() {
                        ""
                    } else if app.downloads.busy() {
                        "Add to queue"
                    } else {
                        "Install"
                    },
                )
            }
            Modal::Downloads => ("Downloads", String::new(), "Close"),
            Modal::Discovery => ("Project discovery", String::new(), "Back"),
            Modal::Dependencies => (
                "Projects using this editor",
                String::new(),
                if app.projects.dependencies(id).is_empty() {
                    ""
                } else {
                    "Go to project"
                },
            ),
            Modal::Root => ("Add project directory", String::new(), "Add"),
            Modal::ProjectPath => (
                if app.projects.locating {
                    "Locate project"
                } else {
                    "Register project"
                },
                String::new(),
                if app.projects.detected.is_some() {
                    if app.projects.locating {
                        "Update location"
                    } else {
                        "Register"
                    }
                } else {
                    "Check path"
                },
            ),
            Modal::ChoosePin => ("Change project engine", String::new(), "Select"),
            Modal::OpenWith => ("Open with · once", String::new(), "Open"),
            Modal::Quit => (
                "Downloads in progress",
                format!(
                    "{} active · {} queued\n\nQuitting cancels unfinished operations and pending launches.\nRunning editors will stay open.",
                    usize::from(
                        app.downloads
                            .current()
                            .is_some_and(|i| i.state == crate::app::downloads::State::Active)
                    ),
                    app.downloads.queued()
                ),
                "Cancel downloads and quit",
            ),
            Modal::CancelDownload => {
                let Some(i) = app.downloads.selected() else {
                    return ("Download finished", String::new(), "");
                };
                let mut text = format!("Cancel {} · {}?", i.id, i.component());
                if app.downloads.dependent(i.key) {
                    text.push_str("\nMatching queued templates will also be cancelled.")
                }
                for p in app.downloads.consumers(i.key) {
                    text.push_str(&format!(
                        "\nCancel launch · {}\n{}",
                        p.meta.name,
                        p.path.display()
                    ))
                }
                ("Cancel download", text, "Cancel download")
            }
            Modal::Forget
            | Modal::ProjectPin
            | Modal::ProjectUnpin
            | Modal::OpenWarning
            | Modal::RunWarning
            | Modal::OverrideWarning => {
                let p = app.projects.subject.as_ref().unwrap();
                let name = &p.meta.name;
                let path = p.path.join(".godot-version");
                let src = p.source(app.global.as_deref());
                let current = p.engine(app.global.as_deref()).unwrap_or("None");
                let new = app.projects.engine.as_deref().unwrap_or("None");
                let warning = app.compatibility(p, new).unwrap_or_default();
                match self.kind {
                    Modal::Forget => (
                        "Forget project",
                        format!(
                            "{name}\n{}\n\nRemove from GDVM and prevent automatic rediscovery. Project files, pins and Godot registrations stay unchanged. Register manually to restore.",
                            p.path.display()
                        ),
                        "Forget",
                    ),
                    Modal::ProjectPin => (
                        "Change project pin",
                        format!(
                            "{name}\n{src} · {current} → {new}\n\nWrite {}\n{}\n{warning}",
                            path.display(),
                            if p.pin.is_some() && !p.owns_pin() {
                                "Overrides the inherited pin. Parent stays unchanged."
                            } else {
                                "Only this project's pin changes."
                            }
                        ),
                        "Write pin",
                    ),
                    Modal::ProjectUnpin => {
                        let fallback = p
                            .parent
                            .as_ref()
                            .map(|(dir, id)| {
                                format!("Inherited pin · {id}\nFrom {}", dir.display())
                            })
                            .or_else(|| {
                                p.parent_error
                                    .as_ref()
                                    .map(|e| format!("Cannot resolve inherited pin · {e}"))
                            })
                            .or_else(|| {
                                app.global
                                    .as_ref()
                                    .map(|id| format!("Global default · {id}"))
                            })
                            .unwrap_or_else(|| "No configured engine".into());
                        (
                            "Unpin project",
                            format!(
                                "{name} · {current}\nRemove {}\n\nAfter removal · {fallback}",
                                path.display()
                            ),
                            "Unpin",
                        )
                    }
                    Modal::RunWarning => (
                        "Compatibility warning",
                        format!(
                            "{name}\n{warning}\n\nRun game with {new}? Version pins will stay unchanged."
                        ),
                        "Run anyway",
                    ),
                    _ => (
                        "Compatibility warning",
                        format!(
                            "{name}\n{warning}\n\nOpen once with {new}? Version pins will stay unchanged."
                        ),
                        "Open anyway",
                    ),
                }
            }
        }
    }

    pub fn area(&self, area: Rect, app: &App) -> Rect {
        if self.kind == Modal::Download && !app.install_paths && app.updates.target.is_none() {
            return area.centered(Length(57), Length(16));
        }
        let height = match self.kind {
            Modal::Help => 20,
            Modal::Palette => 16,
            Modal::Storage | Modal::Criteria | Modal::Delete => 22,
            Modal::Downloads => 21,
            Modal::Download => 23,
            Modal::Quit | Modal::Global => 11,
            Modal::Register => 15,
            Modal::Filter => 9,
            Modal::Clear | Modal::Conflict | Modal::Pin | Modal::Unpin => 13,
            _ => 19,
        };
        let width = match self.kind {
            Modal::Palette => 54,
            Modal::Global => 60,
            _ => 76,
        };
        area.centered(Length(width), Length(height))
    }
}

fn dialog_button(ctx: &mut Surface<'_>, id: &'static str, title: &str, key: char, area: Rect) {
    let ui = Theme::new(ctx.state().theme());
    let focused = ctx.state().focus.contains_path(["dialog", id]);
    let label = if ctx.state().modal == Some(Modal::Download) {
        title.to_owned()
    } else {
        format!("{} [ {title} ]", if focused { "▶" } else { " " })
    };
    ctx.component(
        id,
        Button::new(label)
            .style(move |_| ui.button(key))
            .on_press(move || {
                if id == "submit" {
                    Msg::Accept
                } else {
                    Msg::Close
                }
            }),
        area,
    );
    super::emphasize(ctx, area, focused);
}

impl Component<App, Msg> for Dialog {
    fn scope_options(&self, _: &App) -> ScopeOptions {
        ScopeOptions::default().tab_wrap(TabWrap::Wrap)
    }

    fn declare(&mut self, ctx: &mut Surface<'_>) {
        let ui = Theme::new(ctx.state().theme());
        if self.kind == Modal::Palette {
            palette(ctx);
            return;
        }
        let (title, description, submit) = self.content(ctx.state());
        let review = self.kind == Modal::Download && ctx.state().preview.is_some();
        let block = ui
            .panel(if review { "" } else { title }, true)
            .padding(Padding::symmetric(2, u16::from(!review)))
            .fg(ui.controls.foreground)
            .bg(ui.controls.surface);
        let area = ctx.area();
        let inner = block.inner(area);
        ctx.paint_widget(Clear, area);
        ctx.paint_widget(block, area);
        let [content, hint, buttons] =
            Layout::vertical([Min(0), Length(1), Length(1)]).areas(inner);
        let fields: &[&'static str] = match self.kind {
            Modal::Register => &REGISTER_FIELDS,
            Modal::Filter if ctx.state().page == Page::Projects => &["Name or path"],
            Modal::Filter => &["Filter by version"],
            Modal::Root => &["Directory"],
            Modal::ProjectPath => &["Project path"],
            _ => &[],
        };
        if matches!(
            self.kind,
            Modal::Storage
                | Modal::Criteria
                | Modal::Downloads
                | Modal::Updates
                | Modal::Discovery
                | Modal::ChoosePin
                | Modal::OpenWith
                | Modal::Dependencies
        ) {
            self.max_scroll = management::list(ctx, self.kind, content);
        } else if self.kind == Modal::Download && ctx.state().preview.is_some() {
            management::install(ctx, content)
        } else if fields.is_empty() {
            let lines = super::wrap_lines(&description, content.width as usize);
            let max = lines
                .len()
                .saturating_sub(content.height as usize)
                .min(u16::MAX as usize) as u16;
            self.max_scroll = max;
            if max > 0 {
                ctx.paint_widget(Paragraph::new("↑/↓ Scroll for full details").bold(), hint);
            }
            ctx.paint_widget(
                Paragraph::new(lines.join("\n"))
                    .scroll((ctx.state().dialog_scroll.min(max), 0))
                    .fg(ui.controls.foreground),
                content,
            );
        } else {
            let rows = Layout::vertical(vec![Length(3); fields.len()]).split(content);
            for (i, &title) in fields.iter().enumerate() {
                let input = Input::new()
                    .value(move |a: &App| &a.inputs[i], move |v| Msg::Edit(i, v))
                    .on_submit(|| Msg::Accept);
                let app = ctx.state();
                let error = app
                    .dialog_error
                    .as_ref()
                    .filter(|(idx, _)| *idx == i)
                    .map(|(_, message)| message.as_str());
                field(ctx, title, input, &app.inputs[i], error, rows[i]);
            }
        }
        if self.kind == Modal::ProjectPath {
            let [_, details] = Layout::vertical([Length(3), Min(0)]).areas(content);
            let app = ctx.state();
            let text = if let Some(p) = &app.projects.detected {
                let existing = app
                    .projects
                    .registry
                    .projects
                    .iter()
                    .any(|r| crate::core::projects::same(&r.path, &p.path));
                format!(
                    "Detected project\n{}\nFeatures · {} {}\n{} · {}\n{}\n{}",
                    p.meta.name,
                    p.meta.hint.as_deref().unwrap_or("Unknown"),
                    if p.meta.mono { ".NET" } else { "" },
                    p.source(app.global.as_deref()),
                    p.engine(app.global.as_deref()).unwrap_or("None"),
                    p.path.display(),
                    if existing && app.projects.locating {
                        "Already registered · update will forget the missing entry"
                    } else if existing {
                        "Already registered · confirm to select it"
                    } else {
                        ""
                    }
                )
            } else {
                "Enter a project directory or the path to project.godot.".into()
            };
            ctx.paint_widget(
                Paragraph::new(text)
                    .fg(ui.controls.foreground)
                    .wrap(ratatui::widgets::Wrap { trim: false }),
                details,
            )
        }
        if review {
            let [accept, _, cancel] =
                Layout::horizontal([Length(18), Min(0), Length(14)]).areas(hint);
            if !submit.is_empty() {
                dialog_button(ctx, "submit", &format!("y  {submit}"), 's', accept);
            }
            dialog_button(ctx, "cancel", "Esc  Cancel", 'x', cancel);
            return;
        }
        if matches!(self.kind, Modal::Downloads | Modal::Discovery) {
            dialog_button(ctx, "close", submit, 'x', buttons);
            return;
        }
        if self.kind == Modal::Notes {
            let [browser, close] = Layout::horizontal([Fill(1); 2]).areas(buttons);
            if ctx.state().updates.url.is_some() {
                management::command(ctx, 'b', "[b] Open in browser", browser);
            }
            dialog_button(ctx, "close", "Close", 'x', close);
            return;
        }
        if matches!(self.kind, Modal::Help | Modal::Paths) {
            dialog_button(ctx, "close", "Close", 'x', buttons);
            return;
        }
        if self.kind == Modal::Register && ctx.state().progress.is_some() {
            ctx.paint_widget(Paragraph::new("Checking custom files…").centered(), buttons);
            return;
        }
        if self.kind == Modal::Quit {
            let [stay, quit] = Layout::horizontal([Fill(1); 2]).areas(buttons);
            dialog_button(ctx, "cancel", "Continue downloading", 's', stay);
            dialog_button(ctx, "submit", submit, 'd', quit);
            return;
        }
        let [_, accept, _, cancel] =
            Layout::horizontal([Min(0), Length(34), Length(2), Length(16)]).areas(buttons);
        let key = if matches!(
            self.kind,
            Modal::Clear
                | Modal::Delete
                | Modal::Cleanup
                | Modal::Unpin
                | Modal::Forget
                | Modal::ProjectUnpin
                | Modal::CancelDownload
        ) {
            'd'
        } else {
            's'
        };
        if !submit.is_empty() {
            dialog_button(ctx, "submit", submit, key, accept);
        }
        dialog_button(ctx, "cancel", "Cancel", 'x', cancel);
    }

    fn handle_event(&mut self, event: &Event, app: &App, _: &mut EventCtx<'_>) -> EventResult<Msg> {
        let Event::Key(key) = event else {
            return EventResult::Ignored;
        };
        if let KeyCode::Char(c) = key.code
            && ((self.kind == Modal::Delete && matches!(c, 't' | 'z' | 'p'))
                || (self.kind == Modal::Criteria && matches!(c, ' ' | 'r')))
        {
            return EventResult::Emit(Msg::DialogAction(c));
        }
        if self.kind == Modal::Download && key.code == KeyCode::Char('P') {
            return EventResult::Emit(Msg::DialogAction('P'));
        }
        if self.kind == Modal::Notes && key.code == KeyCode::Char('b') {
            return EventResult::Emit(Msg::DialogAction('b'));
        }
        if self.kind == Modal::Updates && key.code == KeyCode::Char('n') {
            return EventResult::Emit(Msg::DialogAction('n'));
        }
        if self.kind == Modal::Help && key.code == KeyCode::Char('D') {
            return EventResult::Emit(Msg::DialogAction('D'));
        }
        if let Some(msg) = management::navigate(self.kind, key.code, app, self.max_scroll) {
            return EventResult::Emit(msg);
        }
        match key.code {
            KeyCode::PageDown => EventResult::Emit(Msg::ScrollDialog(
                app.dialog_scroll.saturating_add(8).min(self.max_scroll),
            )),
            KeyCode::PageUp => {
                EventResult::Emit(Msg::ScrollDialog(app.dialog_scroll.saturating_sub(8)))
            }
            KeyCode::Up => EventResult::Emit(Msg::ScrollDialog(
                app.dialog_scroll.min(self.max_scroll).saturating_sub(1),
            )),
            KeyCode::Down => EventResult::Emit(Msg::ScrollDialog(
                app.dialog_scroll.saturating_add(1).min(self.max_scroll),
            )),
            KeyCode::Char('?') if self.kind == Modal::Help => EventResult::Emit(Msg::Close),
            KeyCode::Esc => EventResult::Emit(Msg::Close),
            KeyCode::Char('y' | 'Y') if self.kind.confirmation() && !app.pending_confirmation() => {
                EventResult::Emit(Msg::Accept)
            }
            KeyCode::Char('n' | 'N') if self.kind.confirmation() => EventResult::Emit(Msg::Close),
            _ => EventResult::Ignored,
        }
    }
}

fn palette(ctx: &mut Surface<'_>) {
    use ratcn::{CommandPalette, CommandPaletteItem, CommandPaletteStyle};
    let app = ctx.state();
    let ui = Theme::new(app.theme());
    let c = ui.controls;
    let block = ui
        .panel("", true)
        .bg(c.surface)
        .padding(Padding::horizontal(2));
    let area = block.inner(ctx.area());
    ctx.paint_widget(Clear, ctx.area());
    ctx.paint_widget(block, ctx.area());
    let [title, list, help] = Layout::vertical([Length(1), Min(4), Length(1)]).areas(area);
    let subject = match app.page {
        Page::Projects => app
            .selected_project()
            .map(|p| p.meta.name.as_str())
            .unwrap_or("Projects"),
        Page::Settings => "Settings",
        _ => app.selected().unwrap_or("Editors"),
    };
    ctx.paint_widget(
        middle(&format!("Commands   /   {subject}"), title.width as usize).bold(),
        title,
    );
    let commands = app.commands();
    let items = commands.iter().map(|cmd| {
        let label = if let Some(reason) = cmd.reason {
            format!("{} · {reason}", cmd.name)
        } else {
            cmd.name.to_owned()
        };
        CommandPaletteItem::new(cmd.key, label)
            .hint(cmd.shortcut())
            .disabled(cmd.reason.is_some())
    });
    let hint = commands
        .iter()
        .find_map(|cmd| cmd.reason)
        .filter(|_| commands.iter().all(|cmd| cmd.reason.is_some()));
    ctx.paint_widget(
        hint.unwrap_or("↑↓  Select    Enter  Run    Esc  Close")
            .fg(if hint.is_some() {
                c.warning
            } else {
                c.muted_foreground
            }),
        help,
    );
    let keys: Vec<_> = commands.iter().map(|cmd| cmd.key).collect();
    ctx.component(
        "Command",
        CommandPalette::new(items)
            .filter(false)
            .placeholder("Find a command")
            .empty_message("No matching commands")
            .query(|a: &App| &a.inputs[0], |v| Msg::Edit(0, v))
            .item_focus(
                |a| a.commands().get(a.view.choice).map(|cmd| cmd.key),
                move |k| Msg::Choice(keys.iter().position(|&key| key == k).unwrap_or(0)),
            )
            .style(move |t| CommandPaletteStyle {
                focused_background: c.surface,
                focused_row_background: ui.selection,
                focused_row_foreground: ui.selected_text(),
                disabled_background: c.surface,
                disabled_foreground: c.muted_foreground,
                ..CommandPaletteStyle::from_theme(t)
            })
            .on_select(Msg::Execute)
            .on_dismiss(|| Msg::Close),
        list,
    );
    // CommandPalette supplies a frame for standalone use. The enclosing dialog
    // already has a border, so leave only the prompt and interactive rows.
    ctx.paint(move |p| {
        p.with_buffer(list, |r, b| {
            for (y, row) in r.rows().enumerate() {
                if y == 0 || y == 2 || row.bottom() == r.bottom() {
                    b.set_string(
                        row.x,
                        row.y,
                        " ".repeat(row.width as usize),
                        ratatui::style::Style::new().bg(c.surface),
                    );
                } else if row.width > 1 {
                    if y == 1 {
                        for x in row.x + 1..row.right() - 1 {
                            let cell = &mut b[(x, row.y)];
                            if cell.bg == c.surface {
                                cell.set_bg(c.background);
                            }
                        }
                        b[(row.x + 1, row.y)].set_symbol("/").set_fg(c.primary);
                    }
                    for x in [row.x, row.right() - 1] {
                        b[(x, row.y)].set_symbol(" ").set_bg(c.surface);
                    }
                }
            }
        })
    });
}
