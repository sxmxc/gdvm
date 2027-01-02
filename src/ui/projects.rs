use super::*;
use crate::core::projects::Project;

pub(super) fn row(
    app: &App,
    p: &Project,
    width: u16,
    wide: bool,
) -> ratatui::widgets::Row<'static> {
    use ratatui::widgets::{Cell, Row};
    let ui = Theme::new(app.theme());
    let id = p.engine(app.global.as_deref()).unwrap_or("—");
    let version = id.strip_suffix("-mono").unwrap_or(id);
    let short = version.strip_suffix("-stable").unwrap_or(version);
    let compact = if version != id {
        format!("{short} .NET")
    } else {
        short.to_owned()
    };
    let status = app.project_status(p);
    let color = match status.as_str() {
        "Ready" => ui.success,
        "Invalid project" | "Missing project" | "Failed" => ui.controls.destructive,
        _ => ui.controls.warning,
    };
    let mut cells = vec![
        Cell::from(middle(
            &p.meta.name,
            width.saturating_sub(if wide { 45 } else { 31 }) as usize,
        )),
        Cell::from(middle(
            if wide { version } else { &compact },
            if wide { 16 } else { 10 },
        )),
    ];
    if wide {
        cells.push(Cell::from(if id == "—" {
            "—"
        } else if version != id {
            ".NET"
        } else {
            "STD"
        }))
    }
    cells.push(Cell::from(status).fg(color));
    Row::new(cells)
}
pub(super) fn browser(ctx: &mut Surface<'_>, app: &App, area: Rect) {
    let ui = Theme::new(app.theme());
    let [left, right] = Layout::horizontal([Min(0), Length((area.width * 2 / 5).clamp(34, 56))])
        .spacing(1)
        .areas(area);
    let panel = ui.panel("Projects", false);
    let [filter, table, actions] =
        Layout::vertical([Length(1), Min(0), Length(1)]).areas(panel.inner(left));
    ctx.paint_widget(panel, left);
    let q = &app.filter().query;
    let note = if app.projects.scanning() {
        "Scanning…"
    } else if app.projects.readonly {
        "Registry read-only"
    } else if app.projects.incomplete {
        "Partial scan"
    } else {
        ""
    };
    ctx.paint_widget(
        Paragraph::new(middle(
            &format!(
                " / {}  {note}",
                if q.is_empty() {
                    "Search name or path"
                } else {
                    q
                }
            ),
            filter.width as usize,
        ))
        .fg(ui.controls.primary),
        filter,
    );
    ctx.component("builds", builds::Builds::default(), table);
    let actions = if app.paths.cwd != app.startup_dir {
        let [buttons, reset] = Layout::horizontal([Min(0), Length(13)]).areas(actions);
        action(ctx, 'H', "[H] Restore", reset, app.progress.is_some());
        buttons
    } else {
        actions
    };
    let [add, refresh] = Layout::horizontal([Fill(1); 2]).areas(actions);
    action(ctx, 'r', "[r] Register", add, false);
    action(ctx, 'f', "[f] Refresh", refresh, false);
    let panel = ui
        .panel("Project inspector", false)
        .padding(Padding::horizontal(1));
    let inner = panel.inner(right);
    ctx.paint_widget(panel, right);
    let Some(p) = app.selected_project() else {
        let text = if !q.is_empty() {
            "No matches. Esc clears search."
        } else if app.projects.scanning() {
            "Checking known projects…"
        } else {
            "No projects registered\n\n[r] Register a project\n[f] Discover projects\n\nSettings → [j] Project discovery\nChoose directories and sources."
        };
        ctx.paint_widget(Paragraph::new(text).wrap(Wrap { trim: false }), inner);
        return;
    };
    let id = p.engine(app.global.as_deref());
    let good = id.is_some_and(|s| app.usable(s));
    let download = id.and_then(|s| {
        app.downloads
            .find(s, false)
            .or_else(|| app.downloads.find(s, true))
    });
    let [info, directory, primary, second, third, lower, manage] = Layout::vertical([
        Min(0),
        Length(1),
        Length(1),
        Length(1),
        Length(1),
        Length(1),
        Length(1),
    ])
    .areas(inner);
    let mut lines = vec![];
    let width = inner.width as usize;
    lines.push(Line::from(
        middle(&p.meta.name, width).fg(ui.controls.primary).bold(),
    ));
    let mut field = |name: &str, text: &str| {
        lines.push(Line::from(vec![
            format!("{name:<10}").fg(ui.controls.muted_foreground),
            middle(text, width.saturating_sub(10)).fg(ui.controls.foreground),
        ]))
    };
    if p.error.is_none() {
        field("Engine", id.unwrap_or("—"));
        field("Source", p.source(app.global.as_deref()));
        if let Some(id) = id {
            let tpl = app
                .downloads
                .find(id, true)
                .map(|i| i.status())
                .unwrap_or_else(|| app.templates(id).label().to_owned());
            field("Templates", &tpl)
        }
        if let Some(renderer) = &p.meta.renderer {
            field("Renderer", renderer)
        }
        if let Some(hint) = &p.meta.hint {
            field(
                "Features",
                &format!("{hint}{}", if p.meta.mono { " · .NET" } else { "" }),
            )
        }
    }
    let last = app.last_launch(p);
    let label = "Last GDVM launch";
    if width < label.len() + 2 + last.len() {
        lines.push(Line::from(label.fg(ui.controls.muted_foreground)));
        lines.push(Line::raw(last));
    } else {
        lines.push(Line::from(vec![
            format!("{label}  ").fg(ui.controls.muted_foreground),
            last.fg(ui.controls.foreground),
        ]));
    }
    if let Some(warning) = p
        .error
        .clone()
        .or_else(|| id.and_then(|id| app.compatibility(p, id)))
    {
        lines.insert(
            1,
            Line::from(middle(&warning, width).fg(ui.controls.warning)),
        )
    }
    let space = (info.height as usize).saturating_sub(lines.len());
    let mut location = |label: &'static str, path: &std::path::Path, separate: bool| {
        let value = app.paths.display_path(path);
        if separate {
            lines.push(Line::from(label.fg(ui.controls.muted_foreground)));
            lines.push(Line::raw(middle(&value, width)));
        } else {
            lines.push(Line::from(vec![
                format!("{label}  ").fg(ui.controls.muted_foreground),
                middle(&value, width.saturating_sub(label.len() + 2)).fg(ui.controls.foreground),
            ]));
        }
    };
    location(
        "Project directory",
        &p.path,
        space >= 3 || p.pin.is_none() && space >= 2,
    );
    if let Some((dir, _)) = &p.pin {
        location("Version file", &dir.join(".godot-version"), space >= 4);
    }
    ctx.paint_widget(Paragraph::new(lines), info);
    let [paths, forget] = Layout::horizontal([Fill(1); 2]).areas(manage);
    action(ctx, 'P', "[P] Full paths", paths, false);
    action(ctx, 'd', "[d] Forget", forget, false);
    if p.missing {
        action(ctx, 'L', "[Enter] Locate", primary, false);
        return;
    }
    action(
        ctx,
        'o',
        "[o] Set working directory",
        directory,
        app.progress.is_some(),
    );
    let other = if let Some(desktop) = app.desktop {
        let [folder, other] = Layout::horizontal([Length(16), Min(0)]).areas(second);
        action(
            ctx,
            'O',
            &format!("[O] {}", desktop.label()),
            folder,
            app.progress.is_some(),
        );
        other
    } else {
        second
    };
    if p.error.is_some() {
        return;
    }
    action(ctx, 'w', "[w] Open with", other, false);
    let [pin, unpin] = Layout::horizontal([Fill(1); 2]).areas(third);
    action(ctx, 'l', "[l] Change pin", pin, false);
    if p.owns_pin() {
        action(ctx, 'u', "[u] Unpin", unpin, false)
    }
    let primary = if good {
        let [open, run] = Layout::horizontal([Min(0), Length(10)]).areas(primary);
        action(ctx, 'g', "[g] Run", run, false);
        open
    } else {
        primary
    };
    let label = if good {
        "[Enter] Open editor"
    } else if id.is_none() {
        "[Enter] Choose editor"
    } else if id.is_some_and(|s| github::channel(s) == "CUSTOM") {
        "[Enter] Register custom"
    } else {
        "[Enter] Review installation"
    };
    action(
        ctx,
        '\n',
        label,
        primary,
        id.is_some_and(|s| app.entry(s).is_some() && !good),
    );
    if let Some(item) = download {
        action(
            ctx,
            'D',
            &format!("[D] {} · {}", item.component(), item.status()),
            lower,
            false,
        )
    } else if good
        && id
            .and_then(|s| app.entry(s)?.build.as_ref())
            .is_some_and(|b| !b.custom)
    {
        action(ctx, 't', "[t] Export templates", lower, false)
    } else if !good && id.is_some() {
        if id.is_some_and(|id| app.entry(id).is_some()) {
            ctx.paint_widget(
                Paragraph::new("See Installed for repairs")
                    .centered()
                    .fg(ui.controls.warning),
                lower,
            )
        } else if id.is_some_and(|id| github::channel(id) != "CUSTOM") {
            action(ctx, 'R', "[R] Register custom build", lower, false)
        }
    }
}
