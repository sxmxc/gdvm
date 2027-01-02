use super::{App, Modal, Msg, Surface, Theme, middle, size};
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
            Paragraph::new(middle(&value, width)).bg(ui.controls.background),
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
        Page::Settings => vec![
            "↑ ↓          Move between settings",
            "p / t        Default channel / preview theme",
            "g            Toggle the godot command",
            "← →          Move caret while editing",
            "Tab / ⇧Tab   Next / previous field while editing",
            "Esc / Enter  Finish editing a field",
            "s / d        Save all / discard changes",
        ],
        Page::Available | Page::Installed => {
            let mut rows = if page == Page::Available {
                vec![
                    "Enter / i    Review download or launch installed editor",
                    "p / f        Change channel / refresh releases",
                ]
            } else {
                vec![
                    "Enter / o    Launch selected editor once",
                    "r / d        Register / delete or unregister",
                ]
            };
            rows.extend([
                "↑ ↓          Select row    PgUp PgDn    Move by page",
                "Home / End   First / last build",
                "/   m   Esc  Search / change edition / reset filters",
                "g / l / u    Set default / pin here / unpin here",
                "t / v / P    Get or compare templates / verify / paths",
                "k / f        Check or install pin / refresh current view",
            ]);
            rows
        }
    };
    lines.extend([
        "",
        "Tab / ⇧Tab   Switch views from the list or Default channel",
        "a / c        Activity / clear download cache",
        "q            Quit after any active job",
        "",
        "▶ active or selected    ★ project pin    -mono C#/.NET",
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
        let id = app.selected().unwrap_or_default();
        let build = app.entry(id).and_then(|e| e.build.as_ref());
        let pin = app.paths.cwd.join(".godot-version");
        match self.kind {
            Modal::Help => ("Keyboard shortcuts", help(app.page), "Close"),
            Modal::Register => ("Register custom build", String::new(), "Register"),
            Modal::Filter => ("Search builds", String::new(), "Apply"),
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
                let mut pins = if refs.files.is_empty() {
                    "No matching .godot-version found in this tree or its parents.".to_owned()
                } else {
                    format!(
                        "These .godot-version pins will remain and point to a missing editor:\n{}",
                        refs.files
                            .iter()
                            .map(|p| p.display().to_string())
                            .collect::<Vec<_>>()
                            .join("\n")
                    )
                };
                if refs.incomplete {
                    pins.push_str("\nWarning: Some paths could not be checked.");
                }
                (
                    title,
                    format!(
                        "{id}\n{action}\n\nGlobal Default: {global}\n{pins}\nExport templates stay in place."
                    ),
                    title,
                )
            }
            Modal::Clear => (
                "Clear download cache",
                format!(
                    "Delete downloaded ZIP and TPZ archives from:\n{}\n\nReclaim {} ({} bytes).\nInstalled editors and export templates stay in place.",
                    app.paths.downloads().display(),
                    size(app.cache),
                    app.cache
                ),
                "Clear cache",
            ),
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
                        "{id}\n\n{label}\n{}\n\nExport templates\n{}{source}\n\nPin here\n{}",
                        engine.display(),
                        templates.display(),
                        pin.display()
                    ),
                    "Close",
                )
            }
            Modal::Download => {
                let Some(p) = &app.preview else {
                    return (
                        "Download",
                        "Checking archive size and available space…".into(),
                        "",
                    );
                };
                let note = if p.templates {
                    format!(
                        "Templates: {}. Install if missing. Adopt only an exact match. Existing files stay unchanged.",
                        app.templates(&p.id).label()
                    )
                } else {
                    "Extracted files need additional space.".into()
                };
                let title = if p.templates {
                    "Download export templates"
                } else {
                    "Download editor"
                };
                (
                    title,
                    format!(
                        "{}\nArchive size: {} ({} bytes)\n\nCache space available: {}\n{}\n\nDestination space available: {}\n{}\n\n{note}",
                        p.id,
                        size(p.bytes),
                        p.bytes,
                        size(p.cache_free),
                        app.paths.downloads().display(),
                        size(p.target_free),
                        p.target.display()
                    ),
                    "Download",
                )
            }
        }
    }

    pub fn area(&self, area: Rect) -> Rect {
        let height = match self.kind {
            Modal::Help => 20,
            Modal::Register => 15,
            Modal::Filter => 9,
            Modal::Clear | Modal::Conflict | Modal::Pin | Modal::Unpin => 13,
            _ => 19,
        };
        area.centered(Length(76), Length(height))
    }
}

fn dialog_button(ctx: &mut Surface<'_>, id: &'static str, title: &str, key: char, area: Rect) {
    let ui = Theme::new(ctx.state().theme());
    let focused = ctx.state().focus.contains_path(["dialog", id]);
    let label = format!("{} [ {title} ]", if focused { "▶" } else { " " });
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
        let (title, description, submit) = self.content(ctx.state());
        let block = ui
            .panel(title, true)
            .padding(Padding::symmetric(2, 1))
            .bg(ui.controls.surface);
        let area = ctx.area();
        let inner = block.inner(area);
        ctx.paint_widget(Clear, area);
        ctx.paint_widget(block, area);
        let [content, hint, buttons] =
            Layout::vertical([Min(0), Length(1), Length(1)]).areas(inner);
        let fields: &[&'static str] = match self.kind {
            Modal::Register => &REGISTER_FIELDS,
            Modal::Filter => &["Filter by version"],
            _ => &[],
        };
        if fields.is_empty() {
            let lines = super::wrap_lines(&description, content.width as usize);
            let max = lines.len().saturating_sub(content.height as usize) as u16;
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
        if matches!(self.kind, Modal::Help | Modal::Paths) {
            dialog_button(ctx, "close", "Close", 'x', buttons);
            return;
        }
        if self.kind == Modal::Register && ctx.state().progress.is_some() {
            ctx.paint_widget(Paragraph::new("Checking custom files…").centered(), buttons);
            return;
        }
        let [_, accept, _, cancel] =
            Layout::horizontal([Min(0), Length(34), Length(2), Length(16)]).areas(buttons);
        let key = if matches!(self.kind, Modal::Clear | Modal::Delete | Modal::Unpin) {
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
        match key.code {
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
