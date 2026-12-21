mod builds;
mod dialog;
mod theme;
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
    Button, Checkbox, Input, ProgressWidget, Tab, Tabs, ToastPosition, ToasterWidget,
    runtime::{DeclareCtx, Ratcn},
};
use theme::UI;
use throbber_widgets_tui::{Throbber, ThrobberState};

pub fn toast_fade(area: Rect) -> tachyonfx::Effect {
    tachyonfx::fx::fade_to_fg(UI.controls.surface, 160)
        .with_area(toast_area(area))
        .with_filter(tachyonfx::CellFilter::BgColor(UI.controls.surface))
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
    if area.height == 1 {
        let line = app.activity.front().map_or("Ready", String::as_str);
        f.render_widget(
            Paragraph::new(Line::from(vec![
                " [a] Activity  ".fg(UI.controls.primary),
                line.into(),
            ])),
            area,
        );
        return;
    }
    let panel = UI.panel(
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
            Progress::Hash(name, n, total) => {
                f.render_stateful_widget(
                    Throbber::default().label(format!("SHA-512   {name}")),
                    title,
                    spinner,
                );
                f.render_widget(
                    ProgressWidget::new((*n as f64 / (*total).max(1) as f64).min(1.))
                        .themed(&UI.controls)
                        .show_value(true),
                    detail,
                );
            }
            Progress::Stage(stage) => {
                f.render_stateful_widget(
                    Throbber::default().label(app.operation.as_str().fg(UI.controls.primary)),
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
                f.render_widget(Paragraph::new(label.fg(UI.controls.primary)), title);
                f.render_widget(
                    ProgressWidget::new((*n as f64 / *total as f64).min(1.))
                        .themed(&UI.controls)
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
                UI.controls.destructive
            } else if s.starts_with("OK") {
                UI.success
            } else {
                UI.controls.muted_foreground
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
    ctx.component(
        title,
        Button::new(title)
            .ghost()
            .style(move |_| UI.button(key))
            .disabled(busy)
            .on_press(move || Msg::Action(key)),
        rect,
    )
}

fn settings(ctx: &mut Surface<'_>, app: &App, area: Rect) {
    let panel = UI.panel("Settings · ~/.gdvm/config.toml", false);
    let inner = panel.inner(area);
    ctx.paint_widget(panel, area);
    let [
        fields,
        channel,
        command,
        description,
        status,
        notes,
        actions,
    ] = Layout::vertical([
        Length(6),
        Length(1),
        Length(1),
        Length(1),
        Length(1),
        Min(0),
        Length(1),
    ])
    .areas(inner);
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
        "channel",
        Checkbox::new("[p] Include beta, RC and dev releases by default")
            .checked(|a: &App| a.form.previews, Msg::Previews),
        channel,
    );
    ctx.component(
        "command",
        Checkbox::new("[g] Enable godot command").checked(|a: &App| a.form.command, Msg::Command),
        command,
    );
    ctx.paint_widget(
        Paragraph::new(
            "   Run godot in a terminal using the project pin or global default."
                .fg(UI.controls.muted_foreground),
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
        Paragraph::new(format!("   Status: {state}").fg(UI.controls.primary)),
        status,
    );
    if notes.height >= 2 {
        ctx.paint_widget(
            Paragraph::new(vec![
                Line::from(
                    " Clear a path to restore its default. Existing files stay in place."
                        .fg(UI.controls.muted_foreground),
                ),
                Line::from(
                    " Tokens are saved in config.toml. Use GITHUB_TOKEN to avoid storing one."
                        .fg(UI.controls.muted_foreground),
                ),
            ]),
            notes,
        );
    }
    let [save, clear] = Layout::horizontal([Ratio(1, 2); 2]).areas(actions);
    let busy = app.progress.is_some();
    action(ctx, 's', "[s] Save settings", save, busy);
    action(ctx, 'c', "[c] Clear cache", clear, busy);
}

fn header(f: &mut Frame, app: &App, area: Rect) -> Rect {
    let block = UI.panel("", false).padding(Padding::horizontal(1));
    let [upper, lower] = Layout::vertical([Length(1), Min(0)]).areas(block.inner(area));
    f.render_widget(block, area);
    let cache = format!("Cache: {} ", size(app.cache));
    let [title, cache_area, button] =
        Layout::horizontal([Min(0), Length(cache.len() as u16), Length(11)]).areas(upper);
    f.render_widget(
        Line::from(vec![
            "GDVM  ".fg(UI.controls.primary).bold(),
            app.paths
                .display_path(&app.paths.cwd)
                .fg(UI.controls.foreground),
        ]),
        title,
    );
    f.render_widget(cache.fg(UI.controls.muted_foreground), cache_area);
    f.render_widget(
        Line::from(vec![
            "Global: ".fg(UI.controls.muted_foreground),
            app.global
                .as_deref()
                .unwrap_or("none")
                .fg(UI.controls.primary),
            "    Local (.godot-version): ".fg(UI.controls.muted_foreground),
            app.local.as_deref().unwrap_or("none").fg(UI.success),
        ]),
        lower,
    );
    button
}

fn browser(ctx: &mut Surface<'_>, app: &App, area: Rect, ids: &[&str]) {
    let [filters, body] = Layout::vertical([Length(1), Min(0)]).areas(area);
    let right_width = (body.width.saturating_mul(2) / 5)
        .clamp(34, 56)
        .min(body.width / 2);
    let [left, right] = Layout::horizontal([Min(0), Length(right_width)]).areas(body);
    let available = app.page == Page::Available;
    let channel = if !available {
        ""
    } else if app.previews {
        "[p] Channel: All   "
    } else {
        "[p] Channel: Stable   "
    };
    ctx.paint_widget(
        Paragraph::new(Line::from(vec![
            format!(" {channel}").fg(UI.controls.warning),
            format!("[m] Edition: {}   ", app.flavor.label()).fg(UI.controls.primary),
            format!("[/] Search {}", app.filter).fg(UI.controls.muted_foreground),
        ])),
        filters,
    );
    let frame = UI.panel(
        if available { "Releases" } else { "Editors" },
        app.modal.is_none(),
    );
    let table = frame.inner(left);
    ctx.paint_widget(frame, left);
    ctx.component("builds", builds::Builds::default(), table);
    let panel = UI
        .panel("Build inspector", false)
        .padding(Padding::horizontal(1));
    let inner = panel.inner(right);
    ctx.paint_widget(panel, right);
    let Some(&id) = ids.get(app.row) else {
        let message = if !app.filter.is_empty() || app.flavor != crate::app::Flavor::All {
            "No matches. Press Esc to reset the filters."
        } else if available {
            if app.progress.is_some() {
                "Loading releases…"
            } else {
                "Press f to reload releases."
            }
        } else {
            "Press Tab to browse releases, then Enter to install.\n\nPress r to register a custom build."
        };
        ctx.paint_widget(
            Paragraph::new(message)
                .fg(UI.controls.muted_foreground)
                .wrap(Wrap { trim: false }),
            inner,
        );
        return;
    };
    inspector(ctx, app, id, inner);
}

fn inspector(ctx: &mut Surface<'_>, app: &App, id: &str, area: Rect) {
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
    let label = |name: &str| format!("{name:<11}").fg(UI.controls.muted_foreground);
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
        value.fg(UI.controls.foreground)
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
            id.to_string().fg(UI.controls.primary).bold(),
        ]),
        Line::from(vec![
            label("Channel"),
            channel.fg(builds::channel_color(channel)),
        ]),
        Line::from(vec![
            label("Edition"),
            edition.fg(if edition == ".NET" {
                UI.mono
            } else {
                UI.controls.foreground
            }),
        ]),
        Line::from(vec![
            label("SHA-512"),
            sha.to_owned().fg(match sha {
                "Verified" => UI.success,
                "Failed" => UI.controls.destructive,
                _ => UI.controls.foreground,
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
        Paragraph::new("─".repeat(divider.width as usize)).fg(UI.controls.border),
        divider,
    );
    let columns = if buttons.len() == 1 { 1 } else { 2 };
    let rows = Layout::vertical(vec![Length(1); n as usize]).split(grid);
    for (i, (key, title)) in buttons.into_iter().enumerate() {
        let cols = Layout::horizontal(vec![Fill(1); columns]).split(rows[i / columns]);
        action(ctx, key, title, cols[i % columns], app.progress.is_some());
    }
}

const FOOTER_HEIGHT: u16 = 2;

fn footer(f: &mut Frame, app: &App, area: Rect) {
    let hints = if let Some(modal) = app.modal {
        if modal.confirmation() {
            vec![" [←/→] Focus   [Enter] Select   [y] Confirm   [n/Esc] Cancel"]
        } else {
            vec![" [Tab/Shift+Tab] Next/Back   [←/→] Focus   [Enter] Submit   [Esc] Cancel"]
        }
    } else if app.page == Page::Settings && app.log_offset.is_none() {
        vec![
            " [↑/↓] Fields   [Enter/Esc] End edit   [p] Channel   [g] Command",
            " [s] Save settings   [c] Clear cache   [Tab] View   [a] Activity   [q] Quit",
        ]
    } else if app.log_offset.is_some() {
        vec![" [↑/↓] Scroll   [Esc] Back   [q] Quit"]
    } else {
        let action = if app.page == Page::Available {
            " [↑/↓] Move   [PgUp/PgDn] Page   [f] Reload   [Esc] Reset filters"
        } else {
            " [↑/↓] Move   [PgUp/PgDn] Page   [r] Register custom   [Esc] Reset filters"
        };
        vec![
            action,
            " [Tab] Next view   [Shift+Tab] Previous   [a] Activity   [q] Quit",
        ]
    };
    f.render_widget(
        Paragraph::new(
            hints
                .into_iter()
                .map(|line| {
                    let mut parts = vec![];
                    for item in line.split_inclusive(']') {
                        if let Some((text, key)) = item.split_once('[') {
                            parts.push(text.fg(UI.controls.muted_foreground));
                            parts.push(format!("[{key}").fg(UI.controls.primary));
                        } else {
                            parts.push(item.fg(UI.controls.muted_foreground));
                        }
                    }
                    Line::from(parts)
                })
                .collect::<Vec<_>>(),
        ),
        area,
    );
}

pub fn render(
    f: &mut Frame,
    app: &App,
    runtime: &mut Ratcn<App, Msg>,
    spinner: &mut ThrobberState,
) {
    let area = f.area();
    f.render_widget(
        Block::default()
            .fg(UI.controls.foreground)
            .bg(UI.controls.background),
        area,
    );
    let head_height = 4;
    let log_height = if app.progress.is_some() { 4 } else { 1 };

    let [head, nav, body, log, foot] = Layout::vertical([
        Length(head_height),
        Length(1),
        Min(0),
        Length(log_height),
        Length(FOOTER_HEIGHT),
    ])
    .areas(area);
    let clear = header(f, app, head);
    footer(f, app, foot);
    let ids = app.ids();
    let count = app
        .releases
        .iter()
        .filter(|id| app.previews || !github::preview(id))
        .count();
    let tabs = [
        Tab::new(Page::Installed, format!("Installed ({})", app.builds.len())),
        Tab::new(Page::Available, format!("Available Releases ({count})")),
        Tab::new(Page::Settings, "Settings"),
    ];
    if app.log_offset.is_some() {
        if app.progress.is_some() {
            activity(f, app, body, spinner);
            activity(f, app, log, spinner);
        } else {
            activity(f, app, body.union(log), spinner);
        }
    } else {
        activity(f, app, log, spinner);
    }
    runtime.render(f, area, app, &UI.controls, |ctx| {
        ctx.component(
            "tabs",
            Tabs::new(tabs.clone())
                .style(|_| UI.tabs())
                .selection(|a: &App| Some(a.page), Msg::Tab)
                .item_focus(|a| Some(a.page), Msg::Tab),
            nav,
        );
        action(ctx, 'c', "[c] Clear", clear, app.progress.is_some());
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
                .style(UI.toast()),
            toast_area(area),
        );
    }
}
