mod builds;
mod dialog;
mod theme;
use crate::core::paths::ThemeChoice;
use crate::{
    app::{App, Modal, Msg, Page, settings::FIELDS},
    core::{github, installer::Progress},
};
use dialog::{Dialog, Field};
use ratatui::{
    Frame,
    layout::{Constraint::*, Layout, Rect},
    style::Stylize,
    text::{Line, Span},
    widgets::{Block, Padding, Paragraph, Wrap},
};
use ratcn::{
    Button, Checkbox, Cycle, Input, ProgressWidget, Tab, Tabs, ToastPosition, ToasterWidget,
    runtime::{DeclareCtx, Ratcn},
};
use theme::Theme;
use throbber_widgets_tui::{Throbber, ThrobberState};

pub fn toast_fade(area: Rect, theme: ThemeChoice) -> tachyonfx::Effect {
    let ui = Theme::new(theme);
    tachyonfx::fx::fade_to_fg(ui.controls.border, 160)
        .with_area(toast_area(area))
        .with_filter(tachyonfx::CellFilter::FgColor(ui.controls.primary))
}

pub fn toast_area(area: Rect) -> Rect {
    let foot = FOOTER_HEIGHT;
    let height = area.height.saturating_sub(foot + 8).min(5);
    let width = area.width.min(44);
    Rect::new(
        area.right() - width,
        area.bottom().saturating_sub(foot + height),
        width,
        height,
    )
}

fn size(n: u64) -> String {
    format!("{:.1} MiB", n as f64 / 1048576.)
}
fn activity(f: &mut Frame, app: &App, area: Rect, spinner: &mut ThrobberState) {
    let ui = Theme::new(app.form.theme);
    let panel = ui.panel(
        if app.log_offset.is_some() {
            "Activity · newest first · ↑/↓ scroll · Esc back"
        } else {
            "Activity  [a]"
        },
        false,
    );
    let inner = panel.inner(area);
    f.render_widget(panel, area);
    if let Some(progress) = &app.progress
        && area.height == 4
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
                    Throbber::default().label(app.operation.as_str().fg(ui.controls.primary)),
                    title,
                    spinner,
                );
                f.render_widget(Paragraph::new(*stage), detail);
            }
            Progress::Bytes(n, Some(total)) | Progress::Extract(n, total) if *total > 0 => {
                let phase = if matches!(progress, Progress::Extract(..)) {
                    "Extract + SHA-512"
                } else {
                    "Download + SHA-512"
                };
                let label = format!(
                    "{phase}   {} / {}   ·   {}",
                    size(*n),
                    size(*total),
                    app.operation
                );
                f.render_widget(Paragraph::new(label.fg(ui.controls.primary)), title);
                f.render_widget(
                    ProgressWidget::new((*n as f64 / *total as f64).min(1.))
                        .themed(&ui.controls)
                        .show_value(true),
                    detail,
                );
            }
            Progress::Bytes(n, _) | Progress::Extract(n, _) => {
                f.render_stateful_widget(
                    Throbber::default().label(app.operation.as_str()),
                    title,
                    spinner,
                );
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

fn action(ctx: &mut Surface<'_>, key: char, title: &'static str, rect: Rect, busy: bool) {
    let ui = Theme::new(ctx.state().form.theme);
    ctx.component(
        title,
        Button::new(title)
            .ghost()
            .style(move |_| ui.button(key))
            .disabled(busy)
            .on_press(move || Msg::Action(key)),
        rect,
    )
}

fn settings(ctx: &mut Surface<'_>, app: &App, area: Rect) {
    let ui = Theme::new(app.form.theme);
    let panel = ui
        .panel("Preferences", false)
        .padding(Padding::horizontal(1));
    let inner = panel.inner(area);
    ctx.paint_widget(panel, area);
    let [
        options,
        _,
        fields,
        _,
        command,
        description,
        status,
        notes,
        actions,
    ] = Layout::vertical([
        Length(1),
        Length(1),
        Length(6),
        Length(1),
        Length(1),
        Length(1),
        Length(1),
        Min(0),
        Length(1),
    ])
    .areas(inner);
    let [channel, theme] = Layout::horizontal([Fill(1); 2]).areas(options);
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
    for (i, id) in FIELDS.iter().copied().enumerate() {
        let rows = Layout::vertical([Length(3); 2]).split(fields);
        let cols = Layout::horizontal([Percentage(50); 2]).split(rows[i / 2]);
        let mut input = Input::new().value(
            move |a: &App| &a.form.fields[i],
            move |value| Msg::Setting(i, value),
        );
        if i == 3 {
            input = input
                .mask_char('•')
                .placeholder("Optional · or set GITHUB_TOKEN")
        }
        ctx.component(
            id,
            Field {
                title: id,
                input: Some(input),
            },
            cols[i % 2],
        );
    }
    ctx.component(
        "command",
        Checkbox::new("[g] Enable godot command").checked(|a: &App| a.form.command, Msg::Command),
        command,
    );
    ctx.paint_widget(
        Paragraph::new(
            "   Run godot in a terminal using the project pin or global default."
                .fg(ui.controls.muted_foreground),
        ),
        description,
    );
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
        Paragraph::new(format!("   Status: {state}").fg(ui.controls.primary)),
        status,
    );
    if notes.height >= 2 {
        ctx.paint_widget(
            Paragraph::new(vec![
                Line::from(
                    " Clear a path to restore its default. Existing files stay in place."
                        .fg(ui.controls.muted_foreground),
                ),
                Line::from(
                    " Tokens are saved in config.toml. Use GITHUB_TOKEN to avoid storing one."
                        .fg(ui.controls.muted_foreground),
                ),
            ]),
            notes,
        );
    }
    let [save, cache, clear] = Layout::horizontal([Length(20), Min(0), Length(18)]).areas(actions);
    ctx.paint_widget(
        Paragraph::new(format!("Cache: {}", size(app.cache)))
            .right_aligned()
            .fg(ui.controls.muted_foreground),
        cache,
    );
    let busy = app.progress.is_some();
    action(ctx, 's', "[s] Save settings", save, busy);
    action(ctx, 'c', "[c] Clear cache", clear, busy);
}

fn header(f: &mut Frame, app: &App, area: Rect) {
    let ui = Theme::new(app.form.theme);
    let mut context = vec![];
    for (label, id) in [("Global", &app.global), ("Project", &app.local)] {
        if let Some(id) = id {
            context.push(format!("  {label} ").fg(ui.controls.muted_foreground));
            context.push(id.as_str().fg(ui.controls.primary));
        }
    }
    let context = Line::from(context);
    let [title, versions] =
        Layout::horizontal([Min(12), Length(context.width() as u16)]).areas(area);
    f.render_widget(
        Line::from(vec![
            "gdvm  ".fg(ui.controls.primary).bold(),
            app.paths
                .display_path(&app.paths.cwd)
                .fg(ui.controls.foreground),
        ]),
        title,
    );
    f.render_widget(context.right_aligned(), versions);
}

fn browser(ctx: &mut Surface<'_>, app: &App, area: Rect, ids: &[&str]) {
    let ui = Theme::new(app.form.theme);
    let available = app.page == Page::Available;
    if !available && app.builds.is_empty() {
        let panel = ui.panel("Editors", false);
        let welcome = panel.inner(area).centered(Length(36), Length(4));
        ctx.paint_widget(panel, area);
        let [heading, _, browse, custom] =
            Layout::vertical([Length(1), Length(1), Length(1), Length(1)]).areas(welcome);
        ctx.paint_widget(
            Paragraph::new("No editors installed").centered().bold(),
            heading,
        );
        ctx.component(
            "builds",
            Button::new("[Tab] Browse Godot releases")
                .style(move |_| ui.button('i'))
                .on_press(|| Msg::Tab(Page::Available)),
            browse,
        );
        action(
            ctx,
            'r',
            "[r] Register an existing editor",
            custom,
            app.progress.is_some(),
        );
        return;
    }
    let right_width = (area.width.saturating_mul(2) / 5)
        .clamp(34, 56)
        .min(area.width / 2);
    let [left, right] = Layout::horizontal([Min(0), Length(right_width)])
        .spacing(1)
        .areas(area);
    let list = ui.panel(if available { "Releases" } else { "Editors" }, false);
    let [filters, table] = Layout::vertical([Length(2), Min(0)]).areas(list.inner(left));
    ctx.paint_widget(list, left);
    let mut spans = vec![Span::raw(" ")];
    let gap = if filters.width < 46 { " " } else { "   " };
    if available {
        spans.push("p ".fg(ui.controls.primary).bold());
        spans.push(format!("Channel: {}{gap}", app.channel.label()).fg(ui.controls.foreground));
    }
    spans.extend([
        "m ".fg(ui.controls.primary).bold(),
        format!(
            "{}{gap}",
            if app.flavor == crate::app::Flavor::All {
                "All editions"
            } else {
                app.flavor.label()
            }
        )
        .fg(ui.controls.foreground),
        "/ ".fg(ui.controls.primary).bold(),
        if app.filter.is_empty() {
            "Search".fg(ui.controls.muted_foreground)
        } else {
            app.filter.clone().fg(ui.controls.primary)
        },
    ]);
    ctx.paint_widget(Paragraph::new(Line::from(spans)), filters);
    ctx.component("builds", builds::Builds::default(), table);

    let panel = ui
        .panel("Build inspector", false)
        .padding(Padding::horizontal(1));
    let inner = panel.inner(right);
    ctx.paint_widget(panel, right);
    let Some(&id) = ids.get(app.row) else {
        let message = if !app.filter.is_empty() || app.flavor != crate::app::Flavor::All {
            "No matches. Press Esc to reset the filters."
        } else if app.progress.is_some() {
            "Loading releases…"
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

fn inspector(ctx: &mut Surface<'_>, app: &App, id: &str, area: Rect) {
    let ui = Theme::new(app.form.theme);
    let build = app.builds.iter().find(|b| b.id == id);
    let channel = github::channel(id);
    let edition = if id.ends_with("-mono") { ".NET" } else { "STD" };
    let sha = app
        .checks
        .get(id)
        .map(String::as_str)
        .unwrap_or(match build {
            Some(b) if b.custom => "Local baseline",
            Some(_) => "Checked on install",
            None => "On install",
        });
    let label = |name: &str| format!("{name:<11}").fg(ui.controls.muted_foreground);
    let path = |path: &std::path::Path| {
        let mut value = app.paths.display_path(path);
        let width = area.width.saturating_sub(11) as usize;
        if Span::raw(&value).width() > width {
            let mut tail = String::new();
            for c in value.chars().rev().take(width) {
                if Span::raw(&tail).width() + Span::raw(c.to_string()).width() >= width {
                    break;
                }
                tail.insert(0, c);
            }
            value = format!("…{tail}");
        }
        value.fg(ui.controls.foreground)
    };
    let engine = build
        .map(|b| b.binary.clone())
        .unwrap_or_else(|| app.paths.versions().join(id));
    let templates = build
        .map(|b| b.templates.clone())
        .unwrap_or_else(|| app.paths.folder(id));
    let meta = vec![
        Line::from(vec![
            label("Version"),
            id.to_string().fg(ui.controls.primary).bold(),
        ]),
        Line::from(vec![
            label("Channel"),
            channel.fg(builds::channel_color(ui, channel)),
        ]),
        Line::from(vec![
            label("Edition"),
            edition.fg(if edition == ".NET" {
                ui.mono
            } else {
                ui.controls.foreground
            }),
        ]),
        Line::from(vec![
            label("SHA-512"),
            sha.to_owned().fg(match sha {
                "Verified" => ui.success,
                "Failed" => ui.controls.destructive,
                _ => ui.controls.foreground,
            }),
        ]),
        Line::from(vec![label("Engine"), path(&engine)]),
        Line::from(vec![label("Templates"), path(&templates)]),
    ];
    let mut buttons = vec![];
    if let Some(b) = build {
        buttons.push(('o', "[Enter] Launch"));
        if !b.custom {
            buttons.push(('t', "[t] Templates"));
        }
        buttons.extend([
            ('g', "[g] Set Global"),
            ('l', "[l] Pin Local"),
            ('v', "[v] Verify"),
            ('d', "[d] Remove"),
        ]);
    } else {
        buttons.push(('i', "[Enter/i] Install"));
    }
    let n = buttons.len().div_ceil(2) as u16;
    let [details, divider, grid] = Layout::vertical([Min(0), Length(1), Length(n)]).areas(area);
    ctx.paint_widget(Paragraph::new(meta), details);
    ctx.paint_widget(
        Paragraph::new("─".repeat(divider.width as usize)).fg(ui.controls.border),
        divider,
    );
    let columns = if buttons.len() == 1 { 1 } else { 2 };
    let rows = Layout::vertical(vec![Length(1); n as usize]).split(grid);
    for (i, (key, title)) in buttons.into_iter().enumerate() {
        let cols = Layout::horizontal(vec![Fill(1); columns]).split(rows[i / columns]);
        action(ctx, key, title, cols[i % columns], app.progress.is_some());
    }
}

const FOOTER_HEIGHT: u16 = 1;
fn footer(f: &mut Frame, app: &App, area: Rect) {
    let ui = Theme::new(app.form.theme);
    let hints: &[(&str, &str)] = match app.modal {
        Some(Modal::Help) => &[("Esc", "Close")],
        Some(m) if m.confirmation() => &[
            ("y", "Confirm"),
            ("n", "Cancel"),
            ("←/→", "Focus"),
            ("Enter", "Select"),
        ],
        Some(_) => &[
            ("Tab", "Next"),
            ("Shift+Tab", "Back"),
            ("Enter", "Submit"),
            ("Esc", "Cancel"),
        ],
        None if app.log_offset.is_some() => &[("↑↓", "Scroll"), ("Esc", "Back")],
        None if app.page == Page::Settings => &[
            ("↑↓", "Fields"),
            ("Tab", "View"),
            ("?", "Help"),
            ("q", "Quit"),
        ],
        None if app.page == Page::Installed && app.builds.is_empty() => {
            &[("?", "Help"), ("q", "Quit")]
        }
        None => &[
            ("↑↓", "Select"),
            ("Tab", "View"),
            ("a", "Activity"),
            ("?", "Help"),
            ("q", "Quit"),
        ],
    };
    let mut spans = vec![];
    for &(key, label) in hints {
        spans.push(key.fg(ui.controls.primary).bold());
        spans.push(format!(" {label}   ").fg(ui.controls.muted_foreground));
    }
    f.render_widget(Line::from(spans), area);
}

pub fn render(
    f: &mut Frame,
    app: &App,
    runtime: &mut Ratcn<App, Msg>,
    spinner: &mut ThrobberState,
) {
    let area = f.area();
    let ui = Theme::new(app.form.theme);
    f.render_widget(
        Block::default()
            .fg(ui.controls.foreground)
            .bg(ui.controls.background),
        area,
    );
    let loading = matches!(app.progress, Some(Progress::Releases));
    let log_height = if app.progress.is_some() && !loading {
        4
    } else {
        0
    };
    let [head, nav, body, log, foot] = Layout::vertical([
        Length(1),
        Length(1),
        Min(0),
        Length(log_height),
        Length(FOOTER_HEIGHT),
    ])
    .areas(area);
    header(f, app, head);
    footer(f, app, foot);
    let ids = app.ids();
    let count = if loading {
        "…".into()
    } else {
        app.releases.len().to_string()
    };
    let tabs = [
        Tab::new(Page::Installed, format!("Installed ({})", app.builds.len())),
        Tab::new(Page::Available, format!("Available Releases ({count})")),
        Tab::new(Page::Settings, "Settings"),
    ];
    if app.log_offset.is_some() {
        activity(f, app, body, spinner);
    }
    if log_height > 0 {
        activity(f, app, log, spinner);
    }
    runtime.render(f, area, app, &ui.controls, |ctx| {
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
            } else {
                browser(ctx, app, body, &ids)
            }
        }
        if let Some(kind) = app.modal {
            let dialog = Dialog(kind);
            let rect = dialog.area(area);
            ctx.modal("dialog", dialog, rect)
        }
    });
    if !app.toasts.is_empty() && app.log_offset.is_none() && app.modal.is_none() {
        f.render_widget(
            ToasterWidget::new(&app.toasts, app.since.elapsed())
                .toast_width(44)
                .inset(0, 0)
                .position(ToastPosition::BottomRight)
                .style(ui.toast()),
            toast_area(area),
        );
    }
}
