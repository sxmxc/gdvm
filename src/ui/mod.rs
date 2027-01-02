mod builds;
mod dialog;
mod management;
mod projects;
mod theme;
use crate::core::paths::ThemeChoice;
use crate::{
    app::{App, Modal, Msg, Page, settings::FIELDS},
    core::{github, installer::Progress},
};
use dialog::Dialog;
use ratatui::{
    Frame,
    layout::{Constraint::*, Layout, Rect},
    style::Stylize,
    text::{Line, Span},
    widgets::{Block, Padding, Paragraph, Wrap},
};
use ratcn::{
    Button, Checkbox, Cycle, Input, ProgressWidget, Tab, Tabs,
    runtime::{DeclareCtx, Ratcn},
};
use theme::Theme;
use throbber_widgets_tui::{Throbber, ThrobberState};

pub(crate) fn size(n: u64) -> String {
    if (1..1024).contains(&n) {
        format!("{n} B")
    } else if (1024..1 << 20).contains(&n) {
        format!("{:.1} KiB", n as f64 / 1024.)
    } else if n >= 1 << 30 {
        format!("{:.2} GiB", n as f64 / 1073741824.)
    } else {
        format!("{:.1} MiB", n as f64 / 1048576.)
    }
}

// Allocate the leaf first and keep a recognizable prefix wherever possible.
fn middle(value: &str, width: usize) -> String {
    if Span::raw(value).width() <= width {
        return value.to_owned();
    }
    if width <= 1 {
        return "…".repeat(width);
    }
    let leaf = value.rsplit(['/', '\\']).next().unwrap_or_default();
    let tail = if leaf == value {
        width / 2
    } else {
        (Span::raw(leaf).width() + 1).max(width / 2).min(width - 1)
    };
    let mut suffix = String::new();
    let mut used = 0;
    for ch in value.chars().rev() {
        let w = Span::raw(ch.to_string()).width();
        if used + w > tail {
            break;
        }
        suffix.insert(0, ch);
        used += w;
    }
    let mut prefix = String::new();
    for ch in value.chars() {
        let w = Span::raw(ch.to_string()).width();
        if used + w >= width {
            break;
        }
        prefix.push(ch);
        used += w;
    }
    format!("{prefix}…{suffix}")
}

// Wrap from the right to keep a path's last components together. Do not
// normalize whitespace or insert spaces in long paths.
fn wrap_lines(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![];
    for line in text.lines() {
        let start = lines.len();
        let mut rest = line;
        while Span::raw(rest).width() > width && width > 0 {
            let mut used = 0;
            let mut split = rest.len();
            let mut boundary = None;
            for (i, ch) in rest.char_indices().rev() {
                used += Span::raw(ch.to_string()).width();
                if used > width {
                    break;
                }
                split = i;
                if matches!(ch, '/' | '\\' | ' ') {
                    boundary = Some(i + 1);
                }
            }
            let at = boundary.filter(|&i| i < rest.len()).unwrap_or(split);
            if at == rest.len() {
                break;
            }
            lines.push(rest[at..].to_owned());
            rest = &rest[..at];
        }
        lines.push(rest.to_owned());
        lines[start..].reverse();
    }
    lines
}

fn activity(f: &mut Frame, app: &App, area: Rect, spinner: &mut ThrobberState) {
    let ui = Theme::new(app.theme());
    let progress_box = app.progress.is_some() && area.height == 4;
    let panel = ui.panel(
        if progress_box {
            &app.operation
        } else {
            "Activity · newest first · ↑/↓ scroll · Esc back"
        },
        false,
    );
    let inner = panel.inner(area);
    f.render_widget(panel, area);
    if let Some(progress) = &app.progress
        && progress_box
    {
        let [title, detail] = Layout::vertical([Length(1), Min(0)]).areas(inner);
        match progress {
            Progress::Releases => {}
            Progress::Hash(name, n, total) => {
                f.render_stateful_widget(
                    Throbber::default().label(format!("SHA-512   {name}")),
                    title,
                    spinner,
                );
                f.render_widget(
                    ProgressWidget::new((*n as f64 / (*total).max(1) as f64).min(1.))
                        .themed(&ui.controls)
                        .show_value(true),
                    detail,
                );
            }
            Progress::Stage(stage) => {
                f.render_stateful_widget(
                    Throbber::default().label(stage.fg(ui.controls.primary)),
                    title,
                    spinner,
                );
            }
            Progress::Bytes(n, Some(total)) | Progress::Extract(n, total) if *total > 0 => {
                let phase = if matches!(progress, Progress::Extract(..)) {
                    "Extract + SHA-512"
                } else {
                    "Download + SHA-512"
                };
                let label = format!("{phase}   {} / {}", size(*n), size(*total),);
                f.render_widget(Paragraph::new(label.fg(ui.controls.primary)), title);
                f.render_widget(
                    ProgressWidget::new((*n as f64 / *total as f64).min(1.))
                        .themed(&ui.controls)
                        .show_value(true),
                    detail,
                );
            }
            Progress::Bytes(n, _) | Progress::Extract(n, _) => {
                f.render_stateful_widget(Throbber::default().label("Downloading…"), title, spinner);
                f.render_widget(Paragraph::new(format!("{} downloaded", size(*n))), detail);
            }
        }
        return;
    }
    let mut lines: Vec<_> = app
        .activity
        .iter()
        .skip(app.log_offset.unwrap_or(0))
        .map(|s| {
            let color = if s.starts_with("ERROR") {
                ui.controls.destructive
            } else if s.starts_with("OK") {
                ui.success
            } else {
                ui.controls.muted_foreground
            };
            Line::from(s.as_str().fg(color))
        })
        .collect();
    if lines.is_empty() {
        lines.push(Line::raw(
            "Ready   ·   Browse releases with Tab or register a local build with r.",
        ))
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

type Surface<'a> = DeclareCtx<'a, App, Msg>;

fn emphasize(ctx: &mut Surface<'_>, area: Rect, focused: bool) {
    if focused {
        ctx.paint(move |paint| {
            paint.with_buffer(area, |r, buf| {
                buf.set_style(r, ratatui::style::Style::new().bold())
            })
        });
    }
}

fn marker(ctx: &mut Surface<'_>, id: &'static str, rect: Rect) -> Rect {
    let [mark, body] = Layout::horizontal([Length(2), Min(0)]).areas(rect);
    if ctx.state().focus.contains_path([id]) {
        ctx.paint_widget("▶".bold(), mark);
    }
    body
}

fn action(ctx: &mut Surface<'_>, key: char, title: &str, rect: Rect, busy: bool) {
    let ui = Theme::new(ctx.state().theme());
    let id = key.to_string();
    let focused = ctx.state().focus.contains_path([id.clone()]);
    let label = if focused {
        format!("▶ {title}")
    } else {
        title.to_owned()
    };
    ctx.component(
        id,
        Button::new(label)
            .ghost()
            .style(move |_| ui.button(key))
            .disabled(busy)
            .on_press(move || Msg::Action(key)),
        rect,
    );
    emphasize(ctx, rect, focused);
}

fn settings(ctx: &mut Surface<'_>, app: &App, area: Rect) {
    let ui = Theme::new(app.theme());
    let dirty = app.form.dirty(&app.paths);
    let title = if dirty {
        "Preferences  [Unsaved changes]"
    } else {
        "Preferences"
    };
    let panel = ui.panel(title, false).padding(Padding::horizontal(1));
    let inner = panel.inner(area);
    ctx.paint_widget(panel, area);
    let [options, _, fields, _, command, status, _, actions] = Layout::vertical([
        Length(1),
        Max(1),
        Length(9),
        Max(1),
        Length(1),
        Length(1),
        Min(0),
        Length(1),
    ])
    .areas(inner);
    let compact = options.width < 90;
    let [channel, theme, discovery] =
        Layout::horizontal([Length(33), Min(18), Length(if compact { 15 } else { 22 })])
            .areas(options);
    action(
        ctx,
        'j',
        if compact {
            "[j] Discovery"
        } else {
            "[j] Project discovery"
        },
        discovery,
        false,
    );
    let channel = marker(ctx, "channel", channel);
    let theme = marker(ctx, "theme", theme);
    ctx.component(
        "channel",
        Cycle::new(github::Channel::ALL.map(|c| format!("[p] Default channel: {}", c.label())))
            .style(move |_| ui.cycle())
            .selection(|a: &App| a.form.channel as usize, Msg::Channel),
        channel,
    );
    ctx.component(
        "theme",
        Cycle::new(ThemeChoice::ALL.map(|t| format!("[t] Theme: {}", t.label())))
            .style(move |_| ui.cycle())
            .selection(|a: &App| a.form.theme as usize, Msg::Theme),
        theme,
    );
    emphasize(ctx, channel, app.focus.contains_path(["channel"]));
    emphasize(ctx, theme, app.focus.contains_path(["theme"]));
    let rows = Layout::vertical([Length(3); 3]).split(fields);
    for (i, id) in FIELDS.iter().copied().enumerate() {
        let cols = Layout::horizontal([Fill(1); 2])
            .spacing(2)
            .split(rows[i / 2]);
        let mut input = Input::new().value(
            move |a: &App| &a.form.fields[i],
            move |value| Msg::Setting(i, value),
        );
        if i == 4 {
            input = input.placeholder("Blank or 0 for unlimited");
        }
        if i == 3 {
            input = input
                .mask_char('•')
                .placeholder("Optional · or set GITHUB_TOKEN")
        }
        let error = app
            .form
            .error
            .as_ref()
            .filter(|(idx, _)| *idx == i)
            .map(|(_, message)| message.as_str());
        dialog::field(ctx, id, input, &app.form.fields[i], error, cols[i % 2]);
    }
    let notes = Layout::horizontal([Fill(1); 2]).spacing(2).split(rows[2])[1];
    let [rules, token] = Layout::vertical([Length(1), Length(2)]).areas(notes);
    ctx.paint_widget(
        Paragraph::new("  Use absolute paths or ~/.").fg(ui.controls.muted_foreground),
        rules,
    );
    ctx.paint_widget(
        Paragraph::new("  GitHub token is saved as\n  plain text in config.toml.")
            .fg(ui.controls.warning),
        token,
    );
    let [command, cleanup] = Layout::horizontal([Length(34), Min(0)]).areas(command);
    let cleanup = marker(ctx, "cleanup", cleanup);
    ctx.component(
        "cleanup",
        Checkbox::new("[x] Delete archive after install")
            .checked(|a: &App| a.form.discard_archives, Msg::DiscardArchives),
        cleanup,
    );
    emphasize(ctx, cleanup, app.focus.contains_path(["cleanup"]));
    let command = marker(ctx, "command", command);
    ctx.component(
        "command",
        Checkbox::new("[g] Enable godot shim command")
            .checked(|a: &App| a.form.command, Msg::Command),
        command,
    );
    emphasize(ctx, command, app.focus.contains_path(["command"]));
    let state = if app.form.command != app.paths.settings.godot_command.is_some()
        && app.form.status == "Disabled"
    {
        "Save to enable · adds ~/.gdvm/bin to PATH"
    } else if !app.form.command && app.paths.settings.godot_command.is_some() {
        "Save to disable"
    } else {
        &app.form.status
    };
    ctx.paint_widget(
        Paragraph::new(middle(&format!("  {state}"), status.width as usize))
            .fg(ui.controls.primary),
        status,
    );
    let [save, discard, cache, clear] =
        Layout::horizontal([Length(12), Length(23), Min(0), Length(18)]).areas(actions);
    ctx.paint_widget(
        Paragraph::new(format!("Cache: {}", size(app.cache)))
            .right_aligned()
            .fg(ui.controls.muted_foreground),
        cache,
    );
    let busy = app.progress.is_some();
    action(ctx, 's', "[s] Save", save, busy);
    action(ctx, 'd', "[d] Discard changes", discard, !dirty);
    action(
        ctx,
        'c',
        "[c] Clear cache",
        clear,
        busy || app.downloads.busy(),
    );
}

fn header(f: &mut Frame, app: &App, area: Rect) {
    let ui = Theme::new(app.theme());
    let [top, project, warning] = Layout::vertical([
        Length(1),
        Length(u16::from(app.local.is_some())),
        Length(u16::from(app.missing_pin())),
    ])
    .areas(area);
    let global = app
        .global
        .as_ref()
        .map(|id| {
            format!(
                "Global: {}{}",
                middle(id, area.width as usize / 3),
                if app.entry(id).is_none_or(|e| e.problem.is_some()) {
                    " (unavailable)"
                } else {
                    ""
                }
            )
        })
        .unwrap_or_default();
    let [title, default] = Layout::horizontal([Min(0), Length(global.len() as u16)]).areas(top);
    let cwd = middle(
        &app.paths.display_path(&app.paths.cwd),
        title.width.saturating_sub(8) as usize,
    );
    f.render_widget(
        Line::from(vec![
            "gdvm  ".fg(ui.controls.primary).bold(),
            cwd.fg(ui.controls.foreground),
        ]),
        title,
    );
    f.render_widget(Line::raw(global).right_aligned(), default);
    if let (Some(id), Some(dir)) = (&app.local, &app.pin_dir) {
        let missing = app.missing_pin();
        let label = format!(
            "Project: {}{}  ·  from ",
            middle(
                app.pin_raw.as_deref().unwrap_or(id),
                area.width as usize / 2
            ),
            if missing { " (MISSING)" } else { "" }
        );
        let source = middle(
            &app.paths.display_path(dir),
            (area.width as usize).saturating_sub(Span::raw(&label).width()),
        );
        let color = if missing {
            ui.controls.warning
        } else {
            ui.controls.primary
        };
        f.render_widget(
            Line::from(vec![
                label.fg(color).bold(),
                source.fg(ui.controls.foreground),
            ]),
            project,
        );
        if missing && app.page == Page::Projects {
            f.render_widget(
                Paragraph::new("See Installed for current directory pin recovery")
                    .fg(ui.controls.warning),
                warning,
            )
        } else if missing
            && (app.broken_pin() || app.page == Page::Settings || app.log_offset.is_some())
        {
            let recovery = app.pin_message();
            f.render_widget(Paragraph::new(recovery).fg(ui.controls.warning), warning);
        }
    }
}

fn browser(ctx: &mut Surface<'_>, app: &App, area: Rect, ids: &[&str]) {
    let ui = Theme::new(app.theme());
    let available = app.page == Page::Available;
    if !available && app.builds.is_empty() {
        let panel = ui.panel("Editors", false);
        let welcome = panel.inner(area).centered(Length(38), Length(4));
        ctx.paint_widget(panel, area);
        let [heading, _, browse, custom] =
            Layout::vertical([Length(1), Length(1), Length(1), Length(1)]).areas(welcome);
        ctx.paint_widget(
            Paragraph::new("No editors installed").centered().bold(),
            heading,
        );
        let label = if app.missing_custom() {
            "[Tab] Browse other editors"
        } else {
            "[Tab] Browse Godot releases"
        };
        let browse = marker(ctx, "builds", browse);
        ctx.component(
            "builds",
            Button::new(label)
                .style(move |_| ui.button('i'))
                .on_press(|| Msg::Tab(Page::Available)),
            browse,
        );
        emphasize(ctx, browse, app.focus.contains_path(["builds"]));
        action(
            ctx,
            'r',
            if app.missing_custom() {
                "[r] Register again"
            } else {
                "[r] Register an existing editor"
            },
            custom,
            app.progress.is_some(),
        );
        return;
    }
    let right_width = (area.width.saturating_mul(2) / 5)
        .clamp(36, 56)
        .min(area.width / 2);
    let [left, right] = Layout::horizontal([Min(0), Length(right_width)])
        .spacing(1)
        .areas(area);
    let list = ui.panel(if available { "Releases" } else { "Editors" }, false);
    let [filters, count, table] =
        Layout::vertical([Length(1), Length(1), Min(0)]).areas(list.inner(left));
    ctx.paint_widget(list, left);
    let filter = app.filter();
    let mut spans = vec![];
    if available {
        spans.push("p ".fg(ui.controls.primary).bold());
        let prefix = if !filter.query.is_empty() && filters.width < 50 {
            ""
        } else {
            "Channel: "
        };
        spans.push(format!("{prefix}{} ", app.channel.label()).fg(ui.controls.foreground));
    }
    spans.extend([
        "m ".fg(ui.controls.primary).bold(),
        format!(
            "{} ",
            if filter.flavor == crate::app::Flavor::All {
                "All editions"
            } else {
                filter.flavor.label()
            }
        )
        .fg(ui.controls.foreground),
        "/ ".fg(ui.controls.primary).bold(),
    ]);
    let remaining = (filters.width as usize).saturating_sub(spans.iter().map(Span::width).sum());
    spans.push(if filter.query.is_empty() {
        "Search".fg(ui.controls.muted_foreground)
    } else {
        middle(&filter.query, remaining).fg(ui.controls.primary)
    });
    ctx.paint_widget(Paragraph::new(Line::from(spans)), filters);
    let total = if available {
        app.releases.len()
    } else {
        app.builds.len()
    };
    let summary = if available && app.catalog_time.is_none() && total == 0 {
        if app.catalog_failed {
            " Catalog unavailable".into()
        } else {
            " Loading releases…".into()
        }
    } else {
        let active = filter.criteria.summary();
        if active.is_empty() {
            format!(" Showing {} of {total} · F Filters · S Storage", ids.len())
        } else {
            format!(" F {active} · Esc reset · {}/{total}", ids.len())
        }
    };
    ctx.paint_widget(
        Paragraph::new(summary).fg(ui.controls.muted_foreground),
        count,
    );
    ctx.component("builds", builds::Builds::default(), table);
    let panel = ui
        .panel("Build inspector", false)
        .padding(Padding::horizontal(1));
    let inner = panel.inner(right);
    ctx.paint_widget(panel, right);
    let Some(&id) = ids.get(app.row) else {
        let message = if available && app.catalog_failed && total == 0 {
            "Release data unavailable."
        } else if available && app.catalog_time.is_none() && total == 0 {
            "Loading releases…"
        } else if filter.criteria.flags[5] && app.references_unknown() {
            "Project references are incomplete. Unknown builds are excluded. Press Esc to reset."
        } else if !filter.query.is_empty()
            || filter.flavor != crate::app::Flavor::All
            || filter.criteria != Default::default()
        {
            "No matches. Press Esc to reset the filters."
        } else {
            "No releases found. Press p to switch channels or f to reload."
        };
        ctx.paint_widget(
            Paragraph::new(message)
                .fg(ui.controls.muted_foreground)
                .wrap(Wrap { trim: false }),
            inner,
        );
        return;
    };
    inspector(ctx, app, id, inner);
}

fn inspector_paths(ctx: &mut Surface<'_>, app: &App, id: &str, paths: Rect) {
    if app.page == Page::Installed {
        let [location, deps] = Layout::horizontal([Length(15), Min(0)]).areas(paths);
        action(ctx, 'P', "[P] Full paths", location, false);
        let count = app.projects.dependencies(id).len();
        let suffix = if app.projects.scanning() || app.projects.incomplete || app.projects.readonly
        {
            "+"
        } else {
            ""
        };
        let label = if deps.width >= 25 {
            "Pinned projects"
        } else {
            "Pinned"
        };
        action(
            ctx,
            'j',
            &format!("[j] {label} {count}{suffix}"),
            deps,
            false,
        );
    } else {
        action(ctx, 'P', "[P] Full paths", paths, false);
    }
}
fn inspector(ctx: &mut Surface<'_>, app: &App, id: &str, area: Rect) {
    let ui = Theme::new(app.theme());
    let entry = app.entry(id);
    let build = entry.and_then(|e| e.build.as_ref());
    if let Some(problem) = entry.and_then(|e| e.problem.as_ref()) {
        let [details, paths, refresh, remove] =
            Layout::vertical([Min(0), Length(1), Length(1), Length(1)]).areas(area);
        ctx.paint_widget(
            Paragraph::new(format!("{id}\n{}\n{}", problem.label, problem.detail))
                .fg(ui.controls.destructive)
                .wrap(Wrap { trim: false }),
            details,
        );
        inspector_paths(ctx, app, id, paths);
        if app.page == Page::Installed {
            action(
                ctx,
                'f',
                "[f] Refresh library",
                refresh,
                app.progress.is_some(),
            );
        }
        if let Some(b) = build {
            action(
                ctx,
                'd',
                if b.custom {
                    "[d] Unregister"
                } else {
                    "[d] Delete"
                },
                remove,
                app.progress.is_some() || app.downloads.busy(),
            );
        }
        return;
    }
    let sha = app
        .checks
        .get(id)
        .map(String::as_str)
        .unwrap_or(match build {
            Some(b) if b.custom => "Local baseline",
            Some(_) => "Checked on install",
            None => "On install",
        });
    let engine = build
        .map(|b| b.binary.clone())
        .unwrap_or_else(|| app.paths.versions().join(id));
    let templates = build
        .map(|b| b.templates.clone())
        .unwrap_or_else(|| app.paths.folder(id));
    let status = app.templates(id);
    let installed = matches!(
        status,
        crate::core::templates::TemplateStatus::Installed
            | crate::core::templates::TemplateStatus::Custom
    );
    let progress = app.downloads.find(id, true).map(|i| i.status());
    let export = if let Some(text) = &progress {
        text.as_str()
    } else if build.is_some() {
        status.label()
    } else {
        "Not checked"
    };
    let width = area.width as usize;
    let mut meta = vec![
        Line::from(middle(id, width).fg(ui.controls.primary).bold()),
        Line::from(vec![
            "SHA-512: ".fg(ui.controls.muted_foreground),
            sha.to_owned().fg(match sha {
                "Verified" => ui.success,
                "Failed" => ui.controls.destructive,
                _ => ui.controls.foreground,
            }),
        ]),
        Line::from(vec![
            "Export templates: ".fg(ui.controls.muted_foreground),
            export.to_owned().fg(if installed {
                ui.success
            } else {
                ui.controls.warning
            }),
        ]),
    ];
    if github::channel(id) == "DEV" && build.is_none_or(|b| !b.custom) {
        meta.insert(1, Line::from("Development build".fg(ui.controls.warning)));
    }
    let busy = app.progress.is_some();
    let stage = app.stage(id);
    let pending = app.downloads.using(id);
    let fallback = build.is_some() && app.missing_pin();
    let show_templates = build.is_some_and(|b| !b.custom);
    let extra = if stage.is_some() || build.is_none() {
        0
    } else {
        2 + u16::from(show_templates)
    };
    let launch = if fallback {
        format!("Launch {id} (fallback)")
    } else {
        "[Enter] Launch".into()
    };
    let long_launch = fallback && launch.len() > width && stage.is_none();
    let alternative_rows = if long_launch {
        wrap_lines(id, width)
    } else {
        vec![]
    };
    let [details, paths, divider, primary, alternative, others] = Layout::vertical([
        Min(0),
        Length(1),
        Length(1),
        Length(1),
        Length((alternative_rows.len() as u16).min(area.height.saturating_sub(6 + extra))),
        Length(extra),
    ])
    .areas(area);
    let separate_labels = details.height as usize >= meta.len() + 4;
    for (label, location) in [
        (if build.is_some() { "Editor" } else { "Install" }, engine),
        ("Export", templates),
    ] {
        let value = app.paths.display_path(&location);
        if separate_labels {
            meta.push(Line::from(label.fg(ui.controls.muted_foreground)));
            let leaf = value.rsplit(['/', '\\']).next().unwrap_or_default();
            if Span::raw(leaf).width() + 2 > width && details.height >= 9 {
                let abbreviated = middle(&value, width * 2);
                let rows = wrap_lines(&abbreviated, width);
                meta.extend(rows.into_iter().map(Line::raw));
            } else {
                meta.push(Line::raw(middle(&value, width)));
            }
        } else {
            meta.push(Line::from(vec![
                format!("{label:<8}").fg(ui.controls.muted_foreground),
                middle(&value, width.saturating_sub(8)).fg(ui.controls.foreground),
            ]));
        }
    }
    if build.is_some_and(|b| b.custom) {
        meta.push(Line::raw("Custom templates are local."));
    }
    ctx.paint_widget(Paragraph::new(meta), details);
    inspector_paths(ctx, app, id, paths);
    if app.page == Page::Available {
        action(ctx, 'n', "[n] Release notes", divider, busy);
    } else if app.update_channel(id).is_some() {
        action(ctx, 'U', &app.update_summary(id), divider, busy);
    } else {
        ctx.paint_widget(
            Paragraph::new("─".repeat(divider.width as usize)).fg(ui.controls.border),
            divider,
        );
    }
    if let Some(phase) = stage {
        ctx.paint_widget(
            Paragraph::new(phase)
                .bold()
                .centered()
                .fg(ui.controls.primary),
            primary,
        );
    } else if let Some(b) = build {
        if long_launch {
            action(ctx, 'o', "Launch (fallback)", primary, busy);
            ctx.paint_widget(
                Paragraph::new(alternative_rows.join("\n"))
                    .centered()
                    .bold(),
                alternative,
            );
        } else {
            action(ctx, 'o', &launch, primary, busy);
        }
        let [download, select, manage] =
            Layout::vertical([Length(u16::from(show_templates)), Length(1), Length(1)])
                .areas(others);
        if let Some(i) = app.downloads.find(id, true) {
            action(
                ctx,
                'D',
                &format!("[D] Templates · {}", i.status()),
                download,
                false,
            )
        } else if show_templates {
            action(
                ctx,
                't',
                if status == crate::core::templates::TemplateStatus::Missing {
                    "[t] Get export templates"
                } else {
                    "[t] Compare templates"
                },
                download,
                busy,
            );
        }
        let [default, pin] = Layout::horizontal([Fill(1); 2]).areas(select);
        let [verify, remove] = Layout::horizontal([Fill(1); 2]).areas(manage);
        action(ctx, 'g', "[g] Default", default, busy);
        action(ctx, 'l', "[l] Pin here", pin, busy);
        action(ctx, 'v', "[v] Verify", verify, busy || pending);
        action(
            ctx,
            'd',
            if b.custom {
                "[d] Unregister"
            } else {
                "[d] Delete"
            },
            remove,
            busy || pending || app.downloads.busy(),
        );
    } else if let Some(i) = app.downloads.find(id, false) {
        let [view, add] = Layout::horizontal([Fill(1); 2]).areas(primary);
        action(ctx, 'D', &format!("[D] {}", i.stage()), view, false);
        if i.pending() {
            action(ctx, 'i', "[i] Add templates", add, false)
        }
    } else {
        action(ctx, 'i', "[Enter/i] Install", primary, busy);
    }
}

fn footer(f: &mut Frame, app: &App, area: Rect) {
    let ui = Theme::new(app.theme());
    let busy = app.progress.is_some();
    let hints = match app.modal {
        Some(Modal::Palette) => "[↑↓] Select   [Enter] Run   [Esc] Close".into(),
        Some(Modal::Storage) => "[↑↓] Select   [Enter] Review   [Esc] Close".into(),
        Some(Modal::Criteria) => {
            "[↑↓] Select   [Space] Toggle   [r] Reset   [Enter] Apply   [Esc] Cancel".into()
        }
        Some(Modal::Notes) => "[↑↓] Scroll   [b] Browser   [Esc] Back".into(),
        Some(Modal::Updates) => "[↑↓] Select   [Enter] Review   [n] Notes   [f] Refresh".into(),
        Some(Modal::Downloads) => "[↑↓] Select   [PgUp/PgDn] Details   [Esc] Close".into(),
        Some(Modal::Discovery) => {
            "[Space] Toggle   [↑↓] Directory   [Tab] Focus   [Esc] Back".into()
        }
        Some(Modal::ChoosePin | Modal::OpenWith | Modal::Dependencies) => {
            "[↑↓] Select   [Enter] Choose   [Esc] Cancel".into()
        }
        Some(Modal::Download) if app.preview.is_some() => {
            "[Tab] Focus   [Space] Toggle   [y] Confirm   [Esc] Cancel".into()
        }
        Some(Modal::Help | Modal::Paths) => "[↑↓] Scroll   [Esc] Close".to_owned(),
        Some(_) if app.pending_confirmation() => "[Esc] Cancel".into(),
        Some(Modal::Register) if busy => "Checking registration…".into(),
        Some(m) if m.confirmation() => {
            "[Tab/←→] Focus   [Enter] Activate   [y] Confirm   [n/Esc] Cancel".into()
        }
        Some(_) => "[Tab/Shift+Tab] Focus   [←→] Edit   [Enter] Activate   [Esc] Cancel".into(),
        None if app.editing() => {
            "[←→] Caret   [Tab/Shift+Tab] Fields   [Enter/Esc] Finish editing".into()
        }
        None if app.quitting => "Waiting for active job before quitting…".into(),
        None => {
            let mut keys = vec![];
            if app.log_offset.is_some() {
                keys.extend(["[↑↓] Scroll", "[Esc] Back"]);
            } else {
                if matches!(app.page, Page::Installed | Page::Projects) {
                    keys.push("[r] Register");
                }
                if matches!(app.page, Page::Installed | Page::Available) && app.can_unpin() {
                    keys.push("[u] Unpin");
                }
                if !busy {
                    keys.push(if app.page == Page::Settings {
                        "[↑↓] Fields"
                    } else {
                        "[↑↓] Select"
                    });
                }
                if app.settings_traversal() {
                    keys.extend(["[Tab] Focus", "[←→] View"]);
                } else {
                    keys.push("[Tab] View");
                }
                if !busy {
                    keys.push("[D] Downloads");
                }
                if !busy && !app.can_unpin() && area.width >= 100 {
                    keys.push("[a] Activity");
                }
                if area.width >= 112 {
                    keys.push("[Ctrl+P] Commands");
                }
                keys.push("[?] Help");
            }
            keys.push(if busy {
                "[q] Quit (waits for active job)"
            } else {
                "[q] Quit"
            });
            if area.width < 100 {
                keys.retain(|s| !matches!(*s, "[↑↓] Select" | "[↑↓] Fields"))
            }
            keys.join("  ")
        }
    };
    f.render_widget(Paragraph::new(hints).bold().fg(ui.controls.primary), area);
}

fn status(f: &mut Frame, app: &App, area: Rect, banner_area: Rect) {
    let ui = Theme::new(app.theme());
    if app.page == Page::Available && app.catalog_failed && app.log_offset.is_none() {
        let mut banner = "Couldn't load releases · [f] Retry · [a] Activity details".to_owned();
        if app.catalog_incomplete {
            banner = "Incomplete catalog · [f] Retry · [a] Activity details".into();
        } else if let Some(timestamp) = app.catalog_time {
            let seconds = timestamp.elapsed().unwrap_or_default().as_secs();
            let age = match seconds {
                0..60 => format!("{seconds}s"),
                60..3600 => format!("{}m", seconds / 60),
                _ => format!("{}h", seconds / 3600),
            };
            banner.push_str(&format!(" · Cache: {age} old"));
        }
        f.render_widget(
            Paragraph::new(banner).fg(ui.controls.warning).bold(),
            banner_area,
        );
    }
    if let Some(notice) = &app.notice {
        let (label, color) = if notice.error {
            ("Error", ui.controls.destructive)
        } else {
            ("OK", ui.success)
        };
        let text = format!("{label}  {}", notice.message);
        f.render_widget(
            Paragraph::new(middle(&text, area.width as usize))
                .fg(color)
                .bold(),
            area,
        );
    }
}

pub fn render(
    f: &mut Frame,
    app: &App,
    runtime: &mut Ratcn<App, Msg>,
    spinner: &mut ThrobberState,
) {
    let area = f.area();
    let ui = Theme::new(app.theme());
    f.render_widget(
        Block::default()
            .fg(ui.controls.foreground)
            .bg(ui.controls.background),
        area,
    );
    let loading = app.catalog_loading || matches!(app.progress, Some(Progress::Releases));
    let log_height = if app.progress.is_some() && !matches!(app.progress, Some(Progress::Releases))
    {
        4
    } else {
        0
    };
    let header_height = 1 + u16::from(app.local.is_some()) + u16::from(app.missing_pin());
    let [head, nav, banner, body, log, notice, queue, foot] = Layout::vertical([
        Length(header_height),
        Length(1),
        Length(u16::from(
            app.page == Page::Available && app.catalog_failed && app.log_offset.is_none(),
        )),
        Min(0),
        Length(log_height),
        Length(1),
        Length(u16::from(app.downloads.busy())),
        Length(1),
    ])
    .areas(area);
    header(f, app, head);
    footer(f, app, foot);
    let ids = app.ids();
    let count = if loading {
        " (…)".to_owned()
    } else if app.catalog_time.is_some() || !app.releases.is_empty() {
        format!(" ({})", app.releases.len())
    } else {
        String::new()
    };
    let tabs = [
        (Page::Installed, format!("Installed ({})", app.builds.len())),
        (Page::Available, format!("Available Releases{count}")),
        (Page::Projects, "Projects".to_owned()),
        (Page::Settings, "Settings".to_owned()),
    ]
    .map(|(page, label)| {
        Tab::new(
            page,
            if app.page == page {
                format!("▶ {label}")
            } else {
                label
            },
        )
    });
    if app.log_offset.is_some() {
        activity(f, app, body, spinner);
    }
    if log_height > 0 {
        activity(f, app, log, spinner);
    }
    status(f, app, notice, banner);
    runtime.render(f, area, app, &ui.controls, |ctx| {
        if let Some(item) = app.downloads.current() {
            management::progress(ctx, item, queue)
        }
        if app.missing_pin()
            && app.page != Page::Projects
            && !app.broken_pin()
            && app.page != Page::Settings
            && app.log_offset.is_none()
        {
            let hint = Layout::vertical([Min(0), Length(1)]).areas::<2>(head)[1];
            let mut remaining = hint;
            for (index, &(key, title)) in app.pin_hint().iter().enumerate() {
                if index > 0 {
                    let [separator, rest] =
                        Layout::horizontal([Length(3), Min(0)]).areas(remaining);
                    ctx.paint_widget(" · ".fg(ui.controls.warning), separator);
                    remaining = rest;
                }
                let [label, rest] =
                    Layout::horizontal([Length(Span::raw(title).width() as u16), Min(0)])
                        .areas(remaining);
                remaining = rest;
                if let Some(key) = key {
                    ctx.component(
                        format!("pin-{key}"),
                        Button::new(title)
                            .ghost()
                            .style(move |_| ui.button(key))
                            .disabled(app.progress.is_some())
                            .on_press(move || Msg::Action(key)),
                        label,
                    );
                } else {
                    ctx.paint_widget(title.fg(ui.controls.warning), label);
                }
            }
        }
        ctx.component(
            "tabs",
            Tabs::new(tabs.clone())
                .style(move |_| ui.tabs())
                .selection(|a: &App| Some(a.page), Msg::Tab)
                .item_focus(|a| Some(a.page), Msg::Tab),
            nav,
        );
        if app.log_offset.is_none() {
            if app.page == Page::Settings {
                settings(ctx, app, body)
            } else if app.page == Page::Projects {
                projects::browser(ctx, app, body)
            } else {
                browser(ctx, app, body, &ids)
            }
        }
        if let Some(kind) = app.modal {
            let dialog = Dialog::new(kind);
            let rect = dialog.area(area);
            ctx.modal("dialog", dialog, rect)
        }
    });
}
