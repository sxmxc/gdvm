mod browser;
mod builds;
mod dialog;
mod management;
mod preferences;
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
    Button, Checkbox, Input, ProgressWidget, Tab, Tabs,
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
    let span = Span::raw(value);
    let glyphs: Vec<_> = span
        .styled_graphemes(ratatui::style::Style::default())
        .map(|g| g.symbol)
        .collect();
    for glyph in glyphs.iter().rev() {
        let w = Span::raw(*glyph).width();
        if used + w > tail {
            break;
        }
        suffix.insert_str(0, glyph);
        used += w;
    }
    let mut prefix = String::new();
    for glyph in glyphs {
        let w = Span::raw(glyph).width();
        if used + w >= width {
            break;
        }
        prefix.push_str(glyph);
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

fn header(f: &mut Frame, app: &App, area: Rect) {
    let c = Theme::new(app.theme()).controls;
    let global = app
        .global
        .as_deref()
        .map(|id| {
            format!(
                "Global  {}{}  ",
                browser::engine(id, true),
                if app.usable(id) { "" } else { " (unavailable)" }
            )
        })
        .unwrap_or_default();
    let [title, right] = Layout::horizontal([
        Min(0),
        Length((Span::raw(&global).width() as u16).min(area.width / 2)),
    ])
    .areas(area);
    f.render_widget(Block::default().bg(c.surface), area);
    let path = middle(
        &app.paths.display_path(&app.paths.cwd),
        title.width.saturating_sub(14) as usize,
    );
    f.render_widget(
        Line::from(vec![
            " GDVM ".fg(c.primary_foreground).bg(c.primary).bold(),
            "  cwd ".fg(c.muted_foreground),
            path.bold(),
        ]),
        title,
    );
    f.render_widget(
        Line::raw(middle(&global, right.width as usize))
            .fg(c.muted_foreground)
            .right_aligned(),
        right,
    );
}

fn footer(f: &mut Frame, app: &App, area: Rect) {
    let ui = Theme::new(app.theme());
    let busy = app.progress.is_some();
    let hints = match app.modal {
        Some(Modal::Palette) => "Ctrl+P  All commands    Space  Selected item only".into(),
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
            "Tab  Focus    Space  Toggle    y  Install    Esc  Cancel".into()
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
        None if app.menu => "↑↓  Select    Enter  Run    Esc  Close".into(),
        None if app.form.picker.is_some() => "↑↓  Select    Enter  Choose    Esc  Close".into(),
        None if app.log_offset.is_some() => "↑↓  Scroll    Esc  Back    q  Quit".into(),
        None => {
            let c = ui.controls;
            let mut spans = vec!["  ".into()];
            for (key, label) in [
                ("Tab", "View"),
                ("Ctrl+P", "Commands"),
                ("D", "Downloads"),
                ("a", "Activity"),
                ("?", "Help"),
                ("q", "Quit"),
            ] {
                if area.width < 70 && matches!(key, "D" | "a") {
                    continue;
                }
                spans.push(key.fg(c.primary).bold());
                spans.push(format!(" {label}   ").fg(c.foreground));
            }
            f.render_widget(Paragraph::new(Line::from(spans)).bg(c.surface), area);
            return;
        }
    };
    f.render_widget(
        Paragraph::new(format!("  {}", hints.replace(['[', ']'], ""))).bg(ui.controls.surface),
        area,
    );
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
    let roomy = area.height >= 22;
    let log_height = if app.progress.is_some()
        && !matches!(app.progress, Some(Progress::Releases))
        && area.height >= 17
    {
        4
    } else {
        0
    };
    let [head, pin, nav, hint, banner, body, log, notice, queue, foot] = Layout::vertical([
        Length(1),
        Length(u16::from(roomy || app.missing_pin())),
        Length(1),
        Length(u16::from(roomy || app.missing_pin())),
        Length(u16::from(
            app.page == Page::Available && app.catalog_failed && app.log_offset.is_none(),
        )),
        Min(0),
        Length(log_height),
        Length(u16::from(
            app.notice.is_some() || (roomy && !app.downloads.busy()),
        )),
        Length(u16::from(
            app.downloads.busy() && app.modal != Some(Modal::Downloads),
        )),
        Length(1),
    ])
    .areas(area);
    header(f, app, head);
    footer(f, app, foot);
    if app.missing_pin() {
        let label = format!(
            "  cwd pin  {} (MISSING)  from {}",
            app.local.as_deref().unwrap_or_default(),
            app.pin_dir
                .as_deref()
                .map(|p| app.paths.display_path(p))
                .unwrap_or_default()
        );
        f.render_widget(Paragraph::new(label).fg(ui.controls.warning), pin);
        if app.page == Page::Projects || app.page == Page::Settings || app.broken_pin() {
            let recovery = if app.broken_pin() {
                app.pin_message()
            } else {
                "See Installed for current directory pin recovery".into()
            };
            f.render_widget(Paragraph::new(recovery).fg(ui.controls.warning), hint);
        }
    }
    let labels = if area.width < 54 {
        ["Local", "Get", "Projects", "Prefs"]
    } else {
        ["Installed", "Releases", "Projects", "Settings"]
    };
    let tabs = [
        Page::Installed,
        Page::Available,
        Page::Projects,
        Page::Settings,
    ]
    .into_iter()
    .zip(labels)
    .map(|(page, label)| Tab::new(page, label))
    .collect::<Vec<_>>();
    let nav = nav.inner(ratatui::layout::Margin::new(u16::from(area.width >= 54), 0));
    if app.log_offset.is_some() {
        activity(f, app, body, spinner);
    }
    if log_height > 0 {
        activity(f, app, log, spinner);
    }
    status(f, app, notice, banner);
    runtime.render(f, area, app, &ui.controls, |ctx| {
        if let Some(item) = app.downloads.current()
            && !queue.is_empty()
        {
            management::progress(ctx, item, queue)
        }
        if app.missing_pin()
            && app.page != Page::Projects
            && !app.broken_pin()
            && app.page != Page::Settings
            && app.log_offset.is_none()
        {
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
        ctx.paint(move |p| {
            p.with_buffer(nav, |r, b| {
                for cell in r.rows() {
                    for x in cell.x..cell.right() {
                        if b[(x, cell.y)].bg == ui.controls.primary {
                            b[(x, cell.y)].set_style(ratatui::style::Style::new().bold());
                        }
                    }
                }
            })
        });
        if app.log_offset.is_none() {
            if app.page == Page::Settings {
                preferences::settings(ctx, app, body)
            } else {
                browser::render(ctx, app, body)
            }
        }
        if let Some(kind) = app.modal {
            let backdrop = Rect {
                height: area.height.saturating_sub(1),
                ..area
            };
            ctx.paint(move |p| {
                p.with_buffer(backdrop, |r, b| {
                    b.set_style(
                        r,
                        ratatui::style::Style::new()
                            .fg(ui.controls.border)
                            .bg(ui.controls.background)
                            .remove_modifier(ratatui::style::Modifier::BOLD),
                    )
                })
            });
            let dialog = Dialog::new(kind);
            let rect = dialog.area(area, app);
            ctx.modal("dialog", dialog, rect)
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn truncation_preserves_graphemes_and_cell_width() {
        for text in ["木漏れ日 / Games / Cafe\u{301}", "long 🧑‍🚀 file 👩‍💻.godot"]
        {
            for width in 0..30 {
                let value = middle(text, width);
                assert!(Span::raw(&value).width() <= width);
                assert!(
                    !value.contains("…\u{301}")
                        && !value.contains("…\u{200d}")
                        && !value.contains("\u{200d}…")
                );
            }
        }
    }
}
