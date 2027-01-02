use super::*;
use crate::app::downloads::{Item, State};
use ratcn::runtime::{
    Component, Event, EventCtx, EventResult, KeyCode, MouseButton, MouseKind, ScopeOptions,
    ScrollDirection,
};

fn transfer(item: &Item) -> String {
    let mut label = String::new();
    if let Some((speed, eta)) = item.rate() {
        label = format!("  {}/s", size(speed));
        if let Some(t) = eta {
            label.push_str(&format!("  {:02}:{:02}", t / 60, t % 60))
        }
    }
    label
}
pub fn progress(ctx: &mut Surface<'_>, item: &Item, area: Rect) {
    let count = ctx.state().downloads.queued();
    let mut text = format!("{} · {} · {}", item.id, item.component(), item.status());
    let suffix = if count > 0 {
        format!("  +{count} queued")
    } else {
        String::new()
    };
    if item.fraction().is_none() {
        text.push('…')
    }
    if let Some((n, t)) = item.fraction()
        && area.width >= 100
    {
        let filled = (n.saturating_mul(12) / t) as usize;
        text.push_str(&format!(
            "  [{}{}]",
            "█".repeat(filled),
            "░".repeat(12 - filled)
        ))
    }
    let rate = transfer(item);
    let width = area.width as usize;
    if Span::raw(&text).width() + suffix.len() + rate.len() <= width {
        text.push_str(&rate)
    }
    if Span::raw(&text).width() + suffix.len() <= width {
        text.push_str(&suffix)
    }
    let ui = Theme::new(ctx.state().theme());
    ctx.component(
        "progress",
        Button::new(middle(&text, width))
            .ghost()
            .style(move |_| ui.button('D'))
            .on_press(|| Msg::Action('D')),
        area,
    );
}

fn toggle(ctx: &mut Surface<'_>, area: Rect, key: char, label: String, checked: bool) {
    let id = format!("check-{key}");
    let focused = ctx
        .state()
        .focus
        .contains_path(["dialog".to_owned(), id.clone()]);
    let [marker, field] = Layout::horizontal([Length(2), Min(0)]).areas(area);
    if focused {
        ctx.paint_widget("▶".bold(), marker)
    }
    ctx.component(
        id,
        Checkbox::new(label)
            .checked_marker("[x]")
            .unchecked_marker("[ ]")
            .checked(move |_| checked, move |_| Msg::Toggle(key)),
        field,
    );
    emphasize(ctx, field, focused)
}

pub fn install(ctx: &mut Surface<'_>, area: Rect) {
    let app = ctx.state();
    let Some(p) = &app.preview else { return };
    let ui = Theme::new(app.theme());
    let [
        title,
        project,
        rule,
        _,
        editor,
        export,
        _,
        launch,
        warning,
        divider,
        details,
    ] = Layout::vertical([
        Length(1),
        Length(1),
        Length(1),
        Max(1),
        Length(1),
        Length(1),
        Max(1),
        Length(1),
        Length(1),
        Length(1),
        Min(2),
    ])
    .areas(area);
    let dev = github::channel(&p.id) == "DEV";
    let heading = if let Some(proj) = &app.setup {
        format!("Set up {}", proj.meta.name)
    } else if dev {
        "Development build".into()
    } else if p.templates {
        "Compare templates".into()
    } else {
        "Review installation".into()
    };
    ctx.paint_widget(middle(&heading, title.width as usize).bold(), title);
    let source = app
        .setup
        .as_ref()
        .map_or("Godot", |proj| proj.source(app.global.as_deref()));
    ctx.paint_widget(
        format!("{source}   {}   ·   {}", p.id, browser::edition(&p.id)).fg(if dev {
            ui.controls.warning
        } else {
            ui.controls.muted_foreground
        }),
        project,
    );
    for row in [rule, divider] {
        ctx.paint_widget("─".repeat(row.width as usize).fg(ui.controls.border), row);
    }
    let expanded = app.install_paths || app.updates.target.is_some();
    let mut total = Some(0u64);
    let mut text = vec![format!(
        "Cache space available    {} · {}",
        size(p.cache_free),
        app.paths.display_path(&app.paths.downloads())
    )];
    for (row, asset, tpl, checked) in [
        (editor, &p.editor, false, app.install_editor),
        (export, &p.export, true, app.install_templates),
    ] {
        let name = if tpl {
            "Export templates"
        } else {
            "Godot editor"
        };
        let Some(a) = asset else {
            ctx.paint_widget(
                if tpl {
                    "      Export templates unavailable"
                } else {
                    "      Editor installed"
                },
                row,
            );
            continue;
        };
        let queued = app.downloads.find(&p.id, tpl).is_some_and(Item::pending);
        let installed = if tpl {
            !p.templates
                && app.templates(&p.id) == crate::core::templates::TemplateStatus::Installed
        } else {
            app.usable(&p.id)
        };
        let label = if installed {
            "Installed".into()
        } else if queued {
            "Already queued".into()
        } else if a.cached {
            "Verified cache".into()
        } else {
            a.bytes.map(size).unwrap_or_else(|| "Unknown size".into())
        };
        toggle(
            ctx,
            row,
            if tpl { 't' } else { 'e' },
            format!(
                "{name:<20} {:<9} {label}",
                if tpl {
                    "Optional"
                } else if app.setup.is_some() {
                    "Required"
                } else {
                    ""
                }
            ),
            checked,
        );
        if checked && !installed && !a.cached && !queued {
            total = total.zip(a.bytes).and_then(|(t, n)| n.checked_add(t))
        }
        let target = if tpl {
            p.template_target.clone()
        } else {
            app.paths.versions().join(&p.id)
        };
        text.push(format!(
            "{name:<24} {} free",
            a.free.map(size).unwrap_or_else(|| "Unknown".into())
        ));
        text.push(format!(
            "  {}",
            middle(
                &app.paths.display_path(&target),
                area.width.saturating_sub(2) as usize
            )
        ))
    }
    if app.updates.target.as_ref() == Some(&p.id) {
        let old = app.dialog_id.as_deref().unwrap_or_default();
        ctx.paint_widget(
            format!("Keep {old} and all existing pins").fg(ui.controls.primary),
            warning,
        );
        let global = app.global.as_deref().unwrap_or("none");
        toggle(
            ctx,
            launch,
            'G',
            format!("Make global default after install (current · {global})"),
            app.updates.make_default,
        );
    }
    if let Some(proj) = &app.setup {
        if let Some(message) = app.compatibility(proj, &p.id) {
            ctx.paint_widget(
                middle(&message, area.width as usize).fg(ui.controls.warning),
                warning,
            )
        }
        toggle(
            ctx,
            launch,
            'o',
            format!(
                "Open {} when installation finishes",
                middle(&proj.meta.name, area.width.saturating_sub(39) as usize)
            ),
            app.open_after,
        )
    }
    if !expanded {
        let [amount, info] = Layout::vertical([Length(1), Length(1)]).areas(details);
        let [total_area, free] = Layout::horizontal([Min(0), Length(16)]).areas(amount);
        ctx.paint_widget(
            format!(
                "Total download  {}",
                total.map(size).unwrap_or_else(|| "Unknown".into())
            )
            .bold(),
            total_area,
        );
        ctx.paint_widget(
            Line::raw(format!("{} free", size(p.cache_free)))
                .right_aligned()
                .fg(ui.controls.muted_foreground),
            free,
        );
        let [note, paths] = Layout::horizontal([Min(0), Length(22)]).areas(info);
        ctx.paint_widget(
            if p.templates {
                "Adopt only an exact match"
            } else {
                "Extracted size unknown"
            }
            .fg(ui.controls.muted_foreground),
            note,
        );
        command(ctx, 'P', "P  Paths & disk space", paths);
        return;
    }
    text.insert(
        0,
        format!(
            "Total download           {}",
            total.map(size).unwrap_or_else(|| "Unknown".into())
        ),
    );
    text.push("Extracted size unknown until the archive is inspected.".into());
    if p.templates {
        text.push("Adopt only an exact match. Existing files stay unchanged.".into())
    }
    let [detail, back] = Layout::vertical([Min(0), Length(1)]).areas(details);
    ctx.paint_widget(Paragraph::new(text.join("\n")), detail);
    if app.updates.target.is_none() {
        command(ctx, 'P', "P  Hide paths", back)
    }
}
pub(super) fn command(ctx: &mut Surface<'_>, key: char, text: &str, area: Rect) {
    let ui = Theme::new(ctx.state().theme());
    ctx.component(
        format!("action-{key}"),
        Button::new(text.to_owned())
            .ghost()
            .style(move |_| ui.button(key))
            .on_press(move || Msg::DialogAction(key)),
        area,
    )
}
struct List {
    rows: Vec<String>,
    start: usize,
    selected: usize,
}
impl Component<App, Msg> for List {
    fn scope_options(&self, _: &App) -> ScopeOptions {
        ScopeOptions::default().focusable(true)
    }
    fn declare(&mut self, ctx: &mut Surface<'_>) {
        let ui = Theme::new(ctx.state().theme());
        let height = ctx.area().height as usize;
        self.start = (self.selected + 1).saturating_sub(height);
        let lines = self
            .rows
            .iter()
            .enumerate()
            .skip(self.start)
            .take(height)
            .map(|(i, row)| {
                if i == self.selected {
                    Line::from(format!("▶ {row}"))
                        .bg(ui.selection)
                        .fg(ui.selected_text())
                        .bold()
                } else {
                    Line::from(format!("  {row}"))
                }
            })
            .collect::<Vec<_>>();
        ctx.paint_widget(Paragraph::new(lines), ctx.area())
    }
    fn handle_event(&mut self, event: &Event, _: &App, ctx: &mut EventCtx<'_>) -> EventResult<Msg> {
        if let Event::Mouse(mouse) = event {
            let index = match mouse.kind {
                MouseKind::Scroll(ScrollDirection::Down) => self.selected + 1,
                MouseKind::Scroll(ScrollDirection::Up) => self.selected.saturating_sub(1),
                MouseKind::Click(MouseButton::Left) => {
                    self.start + mouse.row.saturating_sub(ctx.area().y) as usize
                }
                _ => return EventResult::Ignored,
            };
            if index < self.rows.len() {
                return EventResult::Emit(Msg::Choice(index));
            }
        }
        EventResult::Ignored
    }
}

pub fn list(ctx: &mut Surface<'_>, kind: Modal, area: Rect) -> u16 {
    let app = ctx.state();
    let ui = Theme::new(app.theme());
    let id = app.dialog_id.as_deref().unwrap_or_default();
    let mut selected = app.projects.choice;
    let mut max = 0;
    let (table, rows, empty) = match kind {
        Modal::Criteria => {
            selected = app.view.choice;
            let [table, hint] = Layout::vertical([Min(1), Length(2)]).areas(area);
            let note = if app.references_unknown() {
                "Project references incomplete · unknown builds excluded"
            } else {
                "No references includes only installed builds with no known users"
            };
            ctx.paint_widget(
                Paragraph::new(format!(
                    "{note}\nUpdates use cached catalogs · unknown dates and sizes sort last"
                ))
                .fg(ui.controls.muted_foreground),
                hint,
            );
            (table, app.view.draft.rows(), "")
        }
        Modal::Storage => {
            let [title, table, hint] = Layout::vertical([Length(2), Min(1), Length(2)]).areas(area);
            let inv = &app.view.inventory;
            selected = app.view.choice;
            let total = inv.parts.iter().filter_map(|p| p.bytes).sum();
            if app.progress.is_some() {
                (table, vec![], "Measuring storage…")
            } else {
                ctx.paint_widget(
                    Paragraph::new(format!(
                        "Total {}{}\n  Build                   Component          Size",
                        size(total),
                        if inv.incomplete {
                            " · partial results"
                        } else {
                            ""
                        }
                    ))
                    .bold(),
                    title,
                );
                if let Some(p) = inv.parts.get(selected) {
                    let label = if p.protected {
                        "Protected · shared, unmanaged or unreadable".into()
                    } else {
                        format!(
                            "{} total for {} · Enter to review",
                            inv.sizes.get(&p.id).map_or("Unknown".into(), |n| size(*n)),
                            p.id
                        )
                    };
                    ctx.paint_widget(
                        Paragraph::new(format!(
                            "{}\n{label}",
                            middle(&p.path.display().to_string(), hint.width as usize)
                        ))
                        .fg(ui.controls.muted_foreground),
                        hint,
                    );
                }
                (
                    table,
                    inv.parts
                        .iter()
                        .map(|p| {
                            format!(
                                "{:<23} {:<14} {:>10}{}{}",
                                middle(&p.id, 23),
                                p.kind.label(),
                                p.bytes.map_or("?".into(), size),
                                if p.orphan { " · orphan" } else { "" },
                                if p.protected { " · locked" } else { "" }
                            )
                        })
                        .collect(),
                    "No editors, templates or archives found.",
                )
            }
        }
        Modal::Updates => {
            let [title, table, actions] =
                Layout::vertical([Length(3), Min(1), Length(1)]).areas(area);
            let status = match app.update_catalog(id) {
                Some(c) if c.stale() && app.catalog_loading => {
                    "Stale or incomplete catalog · checking GitHub…"
                }
                _ if app.catalog_loading => "Checking GitHub…",
                None => "No catalog · [f] Retry · see Activity for errors",
                Some(c) if c.stale() => "Stale or incomplete catalog · [f] Refresh",
                _ => "Same channel and edition · current platform",
            };
            ctx.paint_widget(Paragraph::new(format!("{id}\n{status}")).bold(), title);
            let [notes, refresh] = Layout::horizontal([Fill(1); 2]).areas(actions);
            let candidates = app.candidates(id);
            if !candidates.is_empty() {
                command(ctx, 'n', "[n] Release notes", notes);
            }
            command(ctx, 'f', "[f] Refresh", refresh);
            selected = app.updates.choice;
            (
                table,
                candidates
                    .iter()
                    .map(|(kind, next)| format!("{:<14}{next}", format!("{kind:?}")))
                    .collect(),
                if app.update_catalog(id).is_some() {
                    "No newer uninstalled builds found."
                } else {
                    ""
                },
            )
        }
        Modal::Downloads => {
            let [heading, table, details, commands] =
                Layout::vertical([Length(1), Min(2), Length(4), Length(1)]).areas(area);
            ctx.paint_widget(
                "  Build                       Component    Status"
                    .fg(ui.controls.muted_foreground),
                heading,
            );
            let rows: Vec<String> = app
                .downloads
                .items
                .iter()
                .map(|i| {
                    format!(
                        "{:<27} {:<12} {}",
                        middle(&i.id, 27),
                        i.component(),
                        i.status()
                    )
                })
                .collect();
            selected = app.downloads.selection();
            let [cancel, retry, clear] =
                Layout::horizontal([Length(17), Length(16), Min(0)]).areas(commands);
            if let Some(i) = app.downloads.selected() {
                if i.can_cancel() {
                    command(ctx, 'x', "[x] Cancel", cancel)
                }
                if i.state == State::Failed && !i.detached {
                    command(ctx, 'r', "[r] Retry", retry)
                }
                let mut info = if i.detached {
                    "Destination changed. Restore the original settings to retry.".into()
                } else if let Some((_, e)) = &app.dialog_error {
                    e.clone()
                } else if !i.error.is_empty() {
                    i.error.clone()
                } else if let Some(Progress::Bytes(n, total)) = &i.progress {
                    format!(
                        "Downloaded {} / {}{}",
                        size(*n),
                        total.map(size).unwrap_or_else(|| "unknown".into()),
                        transfer(i)
                    )
                } else {
                    format!("{} · {} · {}", i.id, i.component(), i.status())
                };
                info.push_str(&format!("\n{}", app.paths.display_path(&i.target)));
                for p in app.downloads.consumers(i.key) {
                    info.push_str(&format!("\nOpen after setup · {}", p.meta.name))
                }
                let lines = wrap_lines(&info, details.width as usize);
                max = lines.len().saturating_sub(details.height as usize) as u16;
                ctx.paint_widget(
                    Paragraph::new(lines.join("\n"))
                        .scroll((app.dialog_scroll.min(max), 0))
                        .fg(if i.error.is_empty() {
                            ui.controls.foreground
                        } else {
                            ui.controls.warning
                        }),
                    details,
                );
            }
            if app
                .downloads
                .items
                .iter()
                .any(|i| matches!(i.state, State::Installed | State::Cancelled))
            {
                command(ctx, 'c', "[c] Clear finished", clear)
            }
            (table, rows, "No downloads this session.")
        }
        Modal::Discovery => {
            let [godot, remember, startup, _, head, table, actions, note] = Layout::vertical([
                Length(1),
                Length(1),
                Length(1),
                Length(1),
                Length(1),
                Min(0),
                Length(1),
                Length(1),
            ])
            .areas(area);
            let prefs = &app.form.discovery;
            toggle(
                ctx,
                godot,
                'g',
                "Discover projects known to Godot".into(),
                prefs.godot,
            );
            toggle(
                ctx,
                remember,
                'r',
                "Remember projects opened or pinned through GDVM".into(),
                prefs.remember,
            );
            toggle(
                ctx,
                startup,
                's',
                "Scan configured directories on startup".into(),
                prefs.startup,
            );
            ctx.paint_widget("Project directories".bold(), head);
            let [add, remove, refresh] = Layout::horizontal([Fill(1); 3]).areas(actions);
            command(ctx, 'a', "[a] Add directory", add);
            if !prefs.roots.is_empty() {
                command(ctx, 'd', "[d] Remove", remove)
            }
            command(ctx, 'f', "[f] Rescan saved", refresh);
            ctx.paint_widget(
                "Return to Settings to save or discard changes.".fg(ui.controls.muted_foreground),
                note,
            );
            (
                table,
                prefs
                    .roots
                    .iter()
                    .map(|p| {
                        middle(
                            &app.paths.display_path(p),
                            table.width.saturating_sub(2) as usize,
                        )
                    })
                    .collect(),
                "No directories configured.",
            )
        }
        Modal::Dependencies => {
            let [title, table] = Layout::vertical([Length(2), Min(0)]).areas(area);
            let note =
                if app.projects.scanning() || app.projects.incomplete || app.projects.readonly {
                    " · partial results"
                } else {
                    ""
                };
            ctx.paint_widget(format!("Pinned to {id}{note}").bold(), title);
            (
                table,
                app.projects
                    .dependencies(id)
                    .iter()
                    .map(|p| {
                        format!(
                            "{:<24} {:<16} {}",
                            middle(&p.meta.name, 24),
                            p.source(None),
                            middle(&app.paths.display_path(&p.path), 23)
                        )
                    })
                    .collect(),
                "No known pins. Global default usage is excluded.",
            )
        }
        _ => {
            let [title, table] = Layout::vertical([Length(3), Min(0)]).areas(area);
            let p = app.projects.subject.as_ref().unwrap();
            let current = p.engine(app.global.as_deref()).unwrap_or("—");
            ctx.paint_widget(
                Paragraph::new(format!(
                    "{}\n{} · {current}",
                    middle(&p.meta.name, 66),
                    p.source(app.global.as_deref())
                ))
                .bold(),
                title,
            );
            (
                table,
                app.choices()
                    .iter()
                    .map(|id| {
                        let note = app.compatibility(p, id).unwrap_or_else(|| {
                            if *id == current {
                                "Current".into()
                            } else {
                                "Installed".into()
                            }
                        });
                        format!("{:<26} {}", middle(id, 26), note)
                    })
                    .collect(),
                "No usable editors.",
            )
        }
    };
    if rows.is_empty() {
        ctx.paint_widget(Paragraph::new(empty).centered(), table)
    }
    ctx.component(
        "list",
        List {
            rows,
            start: 0,
            selected,
        },
        table,
    );
    max
}
pub fn navigate(kind: Modal, key: KeyCode, app: &App, max: u16) -> Option<Msg> {
    let (selected, len) = match kind {
        Modal::Storage => (app.view.choice, app.view.inventory.parts.len()),
        Modal::Criteria => (app.view.choice, app.view.draft.rows().len()),
        Modal::Updates => (
            app.updates.choice,
            app.candidates(app.dialog_id.as_deref()?).len(),
        ),
        Modal::Downloads => (app.downloads.selection(), app.downloads.items.len()),
        Modal::Discovery => (app.projects.choice, app.form.discovery.roots.len()),
        Modal::ChoosePin | Modal::OpenWith => (app.projects.choice, app.choices().len()),
        Modal::Dependencies => (
            app.projects.choice,
            app.projects.dependencies(app.dialog_id.as_deref()?).len(),
        ),
        _ => return None,
    };
    let row = match key {
        KeyCode::Char(c @ ('x' | 'c' | 'r' | 'a' | 'd' | 'f')) => {
            return Some(Msg::DialogAction(c));
        }
        KeyCode::Enter
            if len > 0
                && matches!(
                    kind,
                    Modal::Storage
                        | Modal::Criteria
                        | Modal::Updates
                        | Modal::ChoosePin
                        | Modal::OpenWith
                        | Modal::Dependencies
                ) =>
        {
            return Some(Msg::Accept);
        }
        KeyCode::Down => selected + 1,
        KeyCode::Up => selected.saturating_sub(1),
        KeyCode::Home => 0,
        KeyCode::End => len,
        KeyCode::PageUp if max > 0 => {
            return Some(Msg::ScrollDialog(app.dialog_scroll.saturating_sub(3)));
        }
        KeyCode::PageDown if max > 0 => {
            return Some(Msg::ScrollDialog((app.dialog_scroll + 3).min(max)));
        }
        KeyCode::PageDown => selected + 6,
        KeyCode::PageUp => selected.saturating_sub(6),
        _ => return None,
    };
    Some(Msg::Choice(row.min(len.saturating_sub(1))))
}
