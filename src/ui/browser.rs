use super::*;
use crate::core::templates::TemplateStatus;
use ratatui::{layout::Margin, style::Color};
use ratcn::{Menu, MenuItem, MenuStyle};

pub(super) fn edition(id: &str) -> &'static str {
    if id.ends_with("-mono") {
        ".NET"
    } else {
        "Standard"
    }
}
pub(super) fn version(id: &str) -> &str {
    let tag = id.strip_suffix("-mono").unwrap_or(id);
    tag.strip_suffix("-stable").unwrap_or(tag)
}
pub(super) fn engine(id: &str, full: bool) -> String {
    if full || id.ends_with("-mono") {
        format!("{} {}", version(id), edition(id))
    } else {
        version(id).to_owned()
    }
}
fn target(app: &App) -> Option<&str> {
    let path = app.projects.current.as_ref()?;
    app.projects
        .rows
        .iter()
        .find(|p| &p.path == path)
        .map(|p| p.meta.name.as_str())
        .or_else(|| path.file_name()?.to_str())
}
pub(super) fn usage(app: &App, id: &str) -> String {
    if app.local.as_deref() == Some(id) {
        format!("{} pin", target(app).unwrap_or("cwd"))
    } else if app.global.as_deref() == Some(id) {
        "Global".into()
    } else {
        "—".into()
    }
}

fn line(area: Rect, n: u16) -> Rect {
    if n >= area.height {
        return Rect::default();
    }
    Rect {
        y: area.y + n,
        height: 1,
        ..area
    }
}
fn inset(area: Rect, n: u16) -> Rect {
    area.inner(Margin::new(n, 0))
}
fn rule(ctx: &mut Surface<'_>, area: Rect) {
    let c = Theme::new(ctx.state().theme()).controls;
    ctx.paint_widget("─".repeat(area.width as usize).fg(c.border), area)
}

pub(super) fn shortcut(
    ctx: &mut Surface<'_>,
    rect: Rect,
    key: char,
    label: &str,
    primary: bool,
    enabled: bool,
) {
    let ui = Theme::new(ctx.state().theme());
    let c = ui.controls;
    let text = if primary {
        format!(" Enter  {label} ")
    } else {
        format!("{key} {label}")
    };
    let width = (Span::raw(&text).width() as u16).min(rect.width);
    let area = Rect { width, ..rect };
    if area.is_empty() {
        return;
    }
    let id = key.to_string();
    let focused = ctx.state().focus.contains_path([id.clone()]);
    ctx.component(
        id,
        Button::new(middle(&text, width as usize))
            .ghost()
            .style(move |_| {
                let mut style = ui.button(key);
                style.background = if primary {
                    c.primary
                } else if matches!(key, 'g' | 'w' | 't' | 'U' | 'n') {
                    c.surface
                } else {
                    c.background
                };
                style.foreground = if primary {
                    c.primary_foreground
                } else {
                    c.foreground
                };
                style.disabled_background = style.background;
                style.disabled_foreground = c.muted_foreground;
                style
            })
            .disabled(!enabled)
            .on_press(move || Msg::Action(key)),
        area,
    );
    if primary {
        emphasize(ctx, area, true)
    } else if !focused && enabled {
        ctx.paint(move |p| {
            p.with_buffer(Rect { width: 1, ..area }, |r, b| {
                b.set_style(r, ratatui::style::Style::new().fg(c.primary).bold())
            })
        });
    }
}

fn actions(ctx: &mut Surface<'_>, rect: Rect, commands: Vec<crate::app::palette::Command>) {
    let app = ctx.state();
    let ui = Theme::new(app.theme());
    let mut items = Vec::new();
    for cmd in commands
        .into_iter()
        .filter(|c| app.item_keys().contains(&c.key) && c.reason.is_none())
    {
        if cmd.key == 'd' {
            items.push(MenuItem::separator());
        }
        items.push(
            MenuItem::new(cmd.key, cmd.name)
                .hint(cmd.shortcut())
                .destructive(cmd.key == 'd'),
        );
    }
    ctx.component(
        "actions",
        Menu::new("Space Actions", items)
            .open(|a: &App| a.menu, Msg::Menu)
            .item_focus(|a| a.menu_cursor, Msg::MenuCursor)
            .on_select(Msg::Execute)
            .style(move |t| MenuStyle {
                trigger_background: t.surface,
                focused_option_foreground: ui.selected_text(),
                focused_option_background: ui.selection,
                ..MenuStyle::from_theme(t)
            }),
        Rect {
            width: rect.width.min(17),
            ..rect
        },
    );
    if !app.menu && rect.width >= 17 {
        ctx.paint_widget(
            Line::from(vec![
                "Space ".bold().fg(ui.controls.primary),
                "Actions    ".into(),
            ]),
            Rect { width: 17, ..rect },
        );
    }
}

struct Details {
    name: String,
    status: String,
    color: Color,
    path: String,
    fields: Vec<(&'static str, String)>,
    summary: String,
    primary: String,
    secondary: Vec<(char, &'static str)>,
}
fn templates(app: &App, id: &str) -> String {
    if let Some(item) = app.downloads.find(id, true) {
        return item.stage().into();
    }
    match app.templates(id) {
        TemplateStatus::Missing => "Not installed",
        other => other.label(),
    }
    .into()
}
fn details(app: &App, id: &str, ui: Theme) -> Details {
    let c = ui.controls;
    if app.page == Page::Projects {
        let p = app.projects.get(id).unwrap();
        let resolved = p.engine(app.global.as_deref());
        let good = resolved.is_some_and(|id| app.usable(id));
        let source = p.source(app.global.as_deref());
        let mut fields = vec![
            (
                "Editor",
                resolved
                    .map(|id| engine(id, !good))
                    .unwrap_or_else(|| "—".into()),
            ),
            ("Source", source.into()),
        ];
        if let Some(renderer) = &p.meta.renderer {
            fields.push(("Renderer", renderer.clone()))
        }
        if let Some(id) = resolved.filter(|_| good) {
            fields.push(("Templates", templates(app, id)))
        }
        let status = app.project_status(p);
        let primary = if p.missing {
            "Locate project"
        } else if p.error.is_some() || status == "Unavailable" {
            "Review paths"
        } else if good {
            "Open editor"
        } else if resolved.is_none() {
            "Choose editor"
        } else if resolved.is_some_and(|id| github::channel(id) == "CUSTOM") {
            "Register custom"
        } else {
            "Review setup"
        };
        let summary = if let Some(warning) = p
            .error
            .clone()
            .or_else(|| resolved.and_then(|id| app.compatibility(p, id)))
        {
            warning
        } else if status == "Missing editor" {
            format!(
                "Install Godot {} to use the {}.",
                fields[0].1,
                source.to_lowercase()
            )
        } else {
            fields
                .iter()
                .map(|(k, v)| {
                    if *k == "Templates" {
                        format!(
                            "Templates {}",
                            if v == "Not installed" {
                                "missing".into()
                            } else {
                                v.to_lowercase()
                            }
                        )
                    } else {
                        v.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join("   ·   ")
        };
        let (status, color) = match status.as_str() {
            "Ready" => ("Ready to open".into(), ui.success),
            "Missing editor" => ("Editor required".into(), c.warning),
            "Unavailable" => ("Unavailable · repair in Installed".into(), c.destructive),
            "Mismatch" if !app.stacked() => (summary.clone(), c.warning),
            _ => (status, c.warning),
        };
        let mut secondary = vec![];
        if good {
            secondary.push(('g', "Run"))
        }
        if !p.missing {
            secondary.push(('w', "Open with"))
        }
        return Details {
            name: p.meta.name.clone(),
            status,
            color,
            fields,
            summary,
            path: app.paths.display_path(&p.path),
            primary: primary.into(),
            secondary,
        };
    }
    let entry = app.entry(id);
    let installed = app.usable(id);
    let available = app.page == Page::Available;
    let ed = edition(id);
    let mut fields = vec![("Edition", ed.into())];
    let mut path = app.paths.versions().join(id);
    let mut secondary = vec![];
    let mut primary = "Review installation".to_owned();
    let mut status = "Available".to_owned();
    let mut color = c.primary;
    let mut summary;
    if installed {
        let name = target(app);
        primary = name.map_or_else(|| "Launch".into(), |n| format!("Open {n}"));
        status = name.map_or_else(|| "Ready to launch".into(), |n| format!("Ready for {n}"));
        color = ui.success;
        path = app
            .projects
            .current
            .clone()
            .unwrap_or_else(|| entry.unwrap().build.as_ref().unwrap().binary.clone());
        let n = app.projects.dependencies(id).len();
        let count = format!(
            "{n}{}",
            if app.projects.incomplete || app.projects.readonly || app.projects.scanning() {
                "+"
            } else {
                ""
            }
        );
        let source = usage(app, id);
        let tpl = templates(app, id);
        summary = format!(
            "{ed}   ·   {source}   ·   {count} pinned projects   ·   Templates {}",
            if tpl == "Not installed" {
                "missing".into()
            } else {
                tpl.to_lowercase()
            }
        );
        fields.extend([
            ("Source", source),
            ("Templates", tpl),
            ("Pinned projects", count),
        ]);
        if app.templates(id) == TemplateStatus::Damaged {
            secondary.push(('t', "Compare templates"))
        } else if !available && entry.is_some_and(|e| e.build.as_ref().is_some_and(|b| !b.custom)) {
            secondary.push(('t', "Templates"));
            if app.update_channel(id).is_some() {
                secondary.push(('U', "Updates"));
                if app.update_catalog(id).is_some_and(|c| c.stale()) {
                    status = "Update catalog stale · U".into();
                    color = c.warning;
                }
            }
        }
        if app.missing_pin() {
            status = "Fallback · cwd pin missing".into();
            color = c.warning
        }
        if app.checks.get(id).is_some_and(|v| v == "Failed") {
            status = "Verification failed".into();
            color = c.destructive
        }
    } else {
        let channel = app.channel.label();
        fields.push(("Channel", channel.into()));
        summary = format!("{channel}   ·   {ed}");
        if let Some(sizes) = app
            .updates
            .catalogs
            .get(&app.channel)
            .and_then(|catalog| catalog.sizes.get(id))
        {
            for (i, key) in ["Editor", "Templates"].into_iter().enumerate() {
                if let Some(bytes) = sizes[i] {
                    let value = format!("{}{}", size(bytes), if i == 1 { " optional" } else { "" });
                    summary.push_str(&format!("   ·   {key} {value}"));
                    fields.push((key, value));
                }
            }
        }
        if let Some(item) = app.downloads.find(id, false) {
            status = item.stage().into()
        }
        if let Some(problem) = entry.and_then(|e| e.problem.as_ref()) {
            status = problem.label.into();
            color = c.destructive;
            summary = format!("{} · Restore files and refresh", problem.detail);
            fields.truncate(1);
            fields.push(("Recovery", "Restore files, then f".into()));
            primary = "Review paths".into();
        }
    }
    if available {
        secondary.push(('n', "Release notes"))
    }
    Details {
        name: format!("Godot {}", version(id)),
        status,
        color,
        fields,
        summary,
        path: app.paths.display_path(&path),
        primary,
        secondary,
    }
}

fn selection(ctx: &mut Surface<'_>, app: &App, area: Rect, d: Details) {
    let ui = Theme::new(app.theme());
    let c = ui.controls;
    let stacked = app.stacked();
    let pane = if stacked {
        Block::default()
            .borders(ratatui::widgets::Borders::LEFT)
            .border_set(ratatui::symbols::border::THICK)
            .border_style(c.primary)
    } else {
        ui.panel("Selection", false)
    }
    .bg(c.surface);
    let inner = inset(pane.inner(area), 1);
    ctx.paint_widget(pane, area);
    let w = inner.width as usize;
    let h = inner.height;
    let (buttons, mut next, menu);
    if stacked {
        let top = u16::from(h >= 5);
        let name = middle(&d.name, w / 2);
        let status = middle(&d.status, w.saturating_sub(Span::raw(&name).width() + 3));
        let title = Line::from(vec![name.bold(), "   ".into(), status.fg(d.color)]);
        let space = w.saturating_sub(title.width() + 2);
        if space >= 9 {
            ctx.paint_widget(
                Line::raw(middle(&d.path, space))
                    .right_aligned()
                    .fg(c.muted_foreground),
                line(inner, top),
            );
        }
        ctx.paint_widget(title, line(inner, top));
        if h >= 3 {
            let summary = if app.page == Page::Projects && w < 64 && d.status == "Ready to open" {
                format!("{} · {}", d.fields[0].1, d.fields[1].1)
            } else {
                d.summary
            };
            ctx.paint_widget(
                middle(&summary, w).fg(c.muted_foreground),
                line(inner, top + 1),
            )
        }
        buttons = line(inner, h.saturating_sub(if h >= 6 { 2 } else { 1 }));
        let len = if buttons.width >= 44 {
            (Span::raw(&d.primary).width() as u16 + 12).min(buttons.width - 17)
        } else {
            buttons.width
        };
        next = Layout::horizontal([Length(len), Min(0)]).areas::<2>(buttons)[1];
        menu = None;
    } else {
        let roomy = h >= 16;
        let y = u16::from(roomy);
        let action_y = 12.min(h.saturating_sub(if h >= 9 { if roomy { 4 } else { 3 } } else { 2 }));
        if action_y >= 2 {
            ctx.paint_widget(middle(&d.name, w).bold(), line(inner, y))
        }
        if action_y > 2 {
            ctx.paint_widget(middle(&d.status, w).fg(d.color), line(inner, y + 1))
        }
        let start = if roomy { 4 } else { 2 };
        for (i, (label, v)) in d.fields.iter().enumerate() {
            let n = start + i as u16;
            if n + 1 >= action_y {
                break;
            }
            let row = line(inner, n);
            let key = middle(label, w.saturating_sub(Span::raw(v).width().min(w / 2) + 1));
            ctx.paint_widget(
                Line::raw(middle(v, w.saturating_sub(Span::raw(&key).width() + 1))).right_aligned(),
                row,
            );
            ctx.paint_widget(key.fg(c.muted_foreground), row);
        }
        if action_y >= 6 {
            ctx.paint_widget(
                middle(&d.path, w).fg(c.muted_foreground),
                line(inner, if roomy { 9 } else { action_y - 1 }),
            )
        }
        if roomy {
            rule(ctx, line(inner, action_y - 1))
        }
        buttons = line(inner, action_y);
        let secondary = action_y + 1 + u16::from(roomy);
        next = if h > secondary + 1 {
            line(inner, secondary)
        } else {
            Rect::default()
        };
        menu = Some(line(inner, (secondary + 1).min(h.saturating_sub(1))));
    }
    let commands = app.matching_commands("");
    let enabled = |key| {
        commands
            .iter()
            .any(|cmd| cmd.key == key && cmd.reason.is_none())
    };
    let primary = if d.primary == "Review installation" && buttons.width < 28 {
        "Review install"
    } else {
        &d.primary
    };
    let primary = middle(
        primary,
        buttons
            .width
            .saturating_sub(if stacked && buttons.width >= 44 {
                29
            } else {
                9
            }) as usize,
    );
    shortcut(ctx, buttons, '\n', &primary, true, enabled('\n'));
    for (key, label) in d.secondary {
        let len = label.len() as u16 + 2;
        if next.width < len + if stacked { 19 } else { 0 } {
            break;
        }
        shortcut(ctx, next, key, label, false, enabled(key));
        next = Layout::horizontal([Length(len + 2), Min(0)]).areas::<2>(next)[1];
    }
    let trigger = menu.unwrap_or(next);
    if trigger.width >= 17 || !stacked || trigger.y == inner.bottom().saturating_sub(1) {
        actions(ctx, trigger, commands)
    } else {
        actions(ctx, line(inner, h.saturating_sub(1)), commands)
    }
}

fn toolbar(ctx: &mut Surface<'_>, app: &App, area: Rect) {
    let q = &app.filter().query;
    let mut items = vec![(
        '/',
        if q.is_empty() {
            "Search".to_owned()
        } else {
            middle(q, (area.width as usize / 4).max(6))
        },
    )];
    match app.page {
        Page::Projects => items.extend([('r', "Register".into()), ('f', "Refresh".into())]),
        Page::Available => {
            items.push(('p', app.channel.label().into()));
            items.push((
                'm',
                if app.filter().flavor == crate::app::Flavor::All {
                    "All editions"
                } else {
                    app.filter().flavor.label()
                }
                .into(),
            ));
            items.push(('F', "Filters".into()));
        }
        _ => items.extend([('F', "Filters".into()), ('S', "Storage".into())]),
    }
    let gap = if area.width < 50 { 2 } else { 3 };
    let mut width = items
        .iter()
        .map(|(_, s)| Span::raw(s).width() as u16 + 2 + gap)
        .sum::<u16>()
        - gap;
    if width > area.width
        && let Some((_, label)) = items.iter_mut().find(|(key, _)| *key == 'm')
    {
        let short = match app.filter().flavor {
            crate::app::Flavor::All => "All",
            crate::app::Flavor::Standard => "Std",
            crate::app::Flavor::Mono => ".NET",
        };
        width -= (label.len() - short.len()) as u16;
        *label = short.into();
    }
    let mut rest = if app.stacked() {
        Layout::horizontal([Min(0), Length(width)]).areas::<2>(area)[1]
    } else {
        area
    };
    for (key, label) in items {
        let len = Span::raw(&label).width() as u16 + 2;
        if rest.width < len {
            break;
        }
        shortcut(ctx, rest, key, &label, false, true);
        rest = Layout::horizontal([Length(len + gap), Min(0)]).areas::<2>(rest)[1];
    }
}

pub(super) fn render(ctx: &mut Surface<'_>, app: &App, area: Rect) {
    let ui = Theme::new(app.theme());
    let c = ui.controls;
    let stacked = app.stacked();
    let ids = app.ids();
    let title = match app.page {
        Page::Projects => "Projects",
        Page::Installed => "Installed",
        _ => "Releases",
    };
    let (list, info) = if stacked {
        let body = inset(area, (area.width.saturating_sub(144) / 2).max(2));
        let [table, summary, _] = Layout::vertical([
            Min(3),
            Length(if area.height >= 13 { 6 } else { 4 }),
            Length(area.height.saturating_sub(27)),
        ])
        .areas(body);
        (inset(table, 1), summary)
    } else {
        let body = inset(area, 1);
        let width = ((u32::from(area.width) * 35 / 100) as u16)
            .clamp(30, 52)
            .min(body.width / 2);
        let [left, right] = Layout::horizontal([Min(0), Length(width)])
            .spacing(1)
            .areas(body);
        let panel = ui
            .panel("", false)
            .title(format!(" {title} · {} ", ids.len()).bold().fg(c.primary));
        let list = inset(panel.inner(left), 1);
        ctx.paint_widget(panel, left);
        (list, right)
    };
    let spacious = area.height >= 16;
    let mut controls = line(list, 0);
    if stacked {
        let [heading, rest] = Layout::horizontal([Length(16), Min(0)]).areas(controls);
        ctx.paint_widget(
            Line::from(vec![
                title.bold(),
                format!("  {}", ids.len()).fg(c.primary).bold(),
            ]),
            heading,
        );
        controls = rest;
    } else if spacious {
        rule(ctx, line(list, 1))
    }
    toolbar(ctx, app, controls);
    let criteria = app.filter().criteria.summary();
    let note = match app.page {
        Page::Projects if app.projects.readonly => "Registry read-only".into(),
        Page::Projects if app.projects.incomplete => "Partial scan".into(),
        Page::Projects if app.projects.scanning() => "Scanning…".into(),
        Page::Available if app.catalog_loading => "Loading releases…".into(),
        _ if !criteria.is_empty() => format!("{criteria} · Esc reset"),
        _ if !app.filter().query.is_empty() || app.filter().flavor != crate::app::Flavor::All => {
            format!(
                "Showing {} of {} · Esc reset",
                ids.len(),
                match app.page {
                    Page::Available => app.releases.len(),
                    Page::Projects => app.projects.rows.len(),
                    _ => app.builds.len(),
                }
            )
        }
        _ => String::new(),
    };
    let top = if !spacious {
        1
    } else if stacked {
        2
    } else {
        3
    };
    if !note.is_empty() && top > 1 && !ids.is_empty() {
        ctx.paint_widget(note.fg(c.warning), line(list, top - 1))
    }
    let hint = !stacked && area.height >= 21 && !ids.is_empty();
    let [_, table, help] =
        Layout::vertical([Length(top), Min(0), Length(u16::from(hint))]).areas(list);
    if hint {
        let text = if app.page == Page::Projects {
            "↑↓  Select    o  Set working directory"
        } else {
            "↑↓  Select    f  Refresh"
        };
        ctx.paint_widget(text.fg(c.muted_foreground), help)
    }
    ctx.component("builds", builds::Builds::default(), table);
    if let Some(id) = ids.get(app.row) {
        selection(ctx, app, info, details(app, id, ui));
    } else {
        let text = match app.page {
            Page::Installed if app.builds.is_empty() => "No editors installed",
            Page::Projects if app.filter().query.is_empty() => {
                "No projects registered\nSettings → Projects for discovery"
            }
            Page::Available if app.catalog_failed && app.releases.is_empty() => {
                "Release data unavailable.\nf  Retry"
            }
            Page::Available if app.catalog_time.is_none() && app.releases.is_empty() => {
                "Loading releases…"
            }
            Page::Available if app.releases.is_empty() => {
                "No releases found. Press p to switch channels or f to reload."
            }
            _ if app.filter().criteria.flags[5] && app.references_unknown() => {
                "Project references are incomplete. Unknown builds are excluded. Press Esc to reset."
            }
            _ => "No matches. Press Esc to reset the filters.",
        };
        let inner = inset(info, 2);
        ctx.paint_widget(Block::default().bg(c.surface), info);
        ctx.paint_widget(Paragraph::new(text).wrap(Wrap { trim: false }), inner);
        if app.page == Page::Installed && app.builds.is_empty() {
            ctx.component(
                "browse",
                Button::new("Tab  Browse Godot releases")
                    .ghost()
                    .style(move |_| ui.button('o'))
                    .on_press(|| Msg::Tab(Page::Available)),
                Rect {
                    width: inner.width.min(26),
                    ..line(inner, 1)
                },
            );
            if !app.missing_pin() {
                shortcut(
                    ctx,
                    line(inner, 3),
                    'r',
                    "Register an editor",
                    false,
                    app.progress.is_none(),
                )
            }
        }
    }
}
