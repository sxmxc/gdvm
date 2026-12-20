use crate::{
    app::{App, Modal, Msg, Page, settings::FIELDS},
    core::{github, installer::Progress},
};
use ratatui::{
    Frame,
    layout::{Constraint::*, Layout, Rect},
    style::{Color, Stylize},
    text::{Line, Text},
    widgets::{Block, Paragraph, Wrap},
};
use ratcn::{
    Button, ButtonVariant, Checkbox, Dialog, Input, List, ListItem, ProgressWidget, Tab, Tabs,
    Theme, ToasterWidget,
    runtime::{DeclareCtx, Ratcn},
};
use throbber_widgets_tui::{Throbber, ThrobberState};

pub fn toast_area(area: Rect) -> Rect {
    let [_, bottom, _] = Layout::vertical([Length(5), Length(5), Min(0)]).areas(area);
    Layout::horizontal([Min(0), Length(46)]).areas::<2>(bottom)[1]
}
fn size(n: u64) -> String {
    format!("{:.1} MiB", n as f64 / 1048576.)
}
fn dialog(kind: Modal, selected: &str) -> Dialog<App, Msg> {
    let mut dialog = Dialog::new().outer_width(62).on_dismiss(|| Msg::Close);
    let action = match kind {
        Modal::Clear => {
            dialog=dialog.title("Clear download cache").description("Remove cached Godot ZIP and TPZ archives? Installed builds and templates will stay in place.");
            "Clear cache"
        }
        Modal::Delete => {
            dialog = dialog.title("Confirm delete").description(format!(
                "Remove {selected}? Custom files and export templates will be kept."
            ));
            "Remove"
        }
        Modal::Register | Modal::Filter => {
            let fields = if kind == Modal::Filter {
                vec!["Filter by version"]
            } else {
                vec![
                    "Version ID",
                    "Executable path",
                    "Template directory (optional)",
                ]
            };
            dialog = dialog
                .title(if kind == Modal::Filter {
                    "Filter builds"
                } else {
                    "Register custom build"
                })
                .content(fields.len() as u16 * 3, move |ctx| {
                    let rows = Layout::vertical(vec![Length(3); fields.len()]).split(ctx.area());
                    for (i, title) in fields.into_iter().enumerate() {
                        ctx.component(
                            title,
                            Input::new()
                                .title(title)
                                .value(move |a: &App| &a.inputs[i], move |v| Msg::Edit(i, v))
                                .on_submit(|| Msg::Accept),
                            rows[i],
                        )
                    }
                });
            if kind == Modal::Filter {
                "Apply"
            } else {
                "Register"
            }
        }
    };
    dialog
        .action("cancel", Button::new("Cancel").on_press(|| Msg::Close))
        .action("submit", Button::new(action).on_press(|| Msg::Accept))
}
fn activity(f: &mut Frame, app: &App, area: Rect, spinner: &mut ThrobberState) {
    if area.height == 1 {
        let line = app.activity.front().map_or("Ready", String::as_str);
        f.render_widget(
            Paragraph::new(Line::from(vec![" [a] Activity  ".cyan(), line.into()])),
            area,
        );
        return;
    }
    let panel = Block::bordered()
        .title(if app.log_offset.is_some() {
            " Activity · newest first · ↑/↓ scroll · Esc back "
        } else {
            " Activity  [a] "
        })
        .border_style(Color::DarkGray);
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
                        .themed(&Theme::default_dark())
                        .show_value(true),
                    detail,
                );
            }
            Progress::Stage(stage) => {
                f.render_stateful_widget(
                    Throbber::default().label(app.operation.as_str().cyan()),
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
                f.render_widget(Paragraph::new(label.cyan()), title);
                f.render_widget(
                    ProgressWidget::new((*n as f64 / *total as f64).min(1.))
                        .themed(&Theme::default_dark())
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
                Color::LightRed
            } else if s.starts_with("OK") {
                Color::LightGreen
            } else {
                Color::Gray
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
    let variant = match key {
        'd' => ButtonVariant::Destructive,
        's' | 'i' | 'o' => ButtonVariant::Default,
        _ => ButtonVariant::Secondary,
    };
    ctx.component(
        title,
        Button::new(title)
            .variant(variant)
            .disabled(busy)
            .on_press(move || Msg::Action(key)),
        rect,
    )
}

fn settings(ctx: &mut Surface<'_>, app: &App, area: Rect) {
    let panel = Block::bordered()
        .title(" Settings · ~/.gdvm/config.toml ")
        .border_style(Color::DarkGray);
    let inner = panel.inner(area);
    ctx.paint_widget(panel, area);
    let [fields, channel, notes, actions] =
        Layout::vertical([Length(6), Length(1), Min(0), Length(1)]).areas(inner);
    for (i, id) in FIELDS.iter().copied().enumerate() {
        let rows = Layout::vertical([Length(3); 2]).split(fields);
        let cols = Layout::horizontal([Percentage(50); 2]).split(rows[i / 2]);
        let mut input = Input::new().title(id).value(
            move |a: &App| &a.form.fields[i],
            move |value| Msg::Setting(i, value),
        );
        if i == 3 {
            input = input
                .mask_char('•')
                .placeholder("Optional · or set GITHUB_TOKEN")
        }
        ctx.component(id, input, cols[i % 2]);
    }
    ctx.component(
        "channel",
        Checkbox::new("[p] Include beta, RC and dev releases by default")
            .checked(|a: &App| a.form.previews, Msg::Previews),
        channel,
    );
    if notes.height >= 2 {
        ctx.paint_widget(
            Paragraph::new(vec![
                Line::from(
                    " Clear a path to restore its default. Existing files stay in place.".gray(),
                ),
                Line::from(
                    " Tokens are saved in config.toml. Use GITHUB_TOKEN to avoid storing one."
                        .gray(),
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
    let block = Block::bordered().border_style(Color::DarkGray);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let versions = Line::from(vec![
        format!(" Global: {} ", app.global.as_deref().unwrap_or("none"))
            .black()
            .on_cyan(),
        " ".into(),
        format!(
            " Local (.godot-version): {} ",
            app.local.as_deref().unwrap_or("none")
        )
        .black()
        .on_light_green(),
    ]);
    let cache = format!(" Cache: {} ", size(app.cache));
    let w = cache.len() as u16;
    let [upper, status] = Layout::vertical([Length(1), Min(0)]).areas(inner);
    let [space, size_area, button] =
        Layout::horizontal([Min(0), Length(w), Length(11)]).areas(upper);
    let (title, status) = if area.height == 3 {
        let [title, versions] =
            Layout::horizontal([Min(0), Length(versions.width() as u16 + 1)]).areas(space);
        (title, versions)
    } else {
        (space, status)
    };
    f.render_widget(Paragraph::new(cache.white().on_dark_gray()), size_area);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            " GDVM   ".cyan().bold(),
            app.paths.cwd.display().to_string().into(),
        ])),
        title,
    );
    f.render_widget(Paragraph::new(versions).right_aligned(), status);
    button
}

fn browser(ctx: &mut Surface<'_>, app: &App, area: Rect, ids: &[&str]) {
    let [filters, body] = Layout::vertical([Length(1), Min(0)]).areas(area);
    let [left, right] = Layout::horizontal([Percentage(59), Percentage(41)]).areas(body);
    let available = app.page == Page::Available;
    let channel = if !available {
        ""
    } else if app.previews {
        "[p] Channel: Stable + beta/rc/dev   "
    } else {
        "[p] Channel: Stable only   "
    };
    ctx.paint_widget(
        Paragraph::new(Line::from(vec![
            format!(" {channel}").yellow(),
            format!("[m] Edition: {}   ", app.flavor.label()).cyan(),
            format!("[/] Search {}", app.filter).white(),
        ])),
        filters,
    );

    let [columns, list] = Layout::vertical([Length(1), Min(0)]).areas(left);
    let compact = left.width < 76;
    let version_width = if compact { 14 } else { 20 };
    let heading = format!(
        "  {:<version_width$} {:<7} {:<7} Status",
        "Version", "Channel", "Edition"
    );
    ctx.paint_widget(Paragraph::new(heading.bold().cyan()), columns);
    let items = ids.iter().copied().enumerate().map(|(i, id)| {
        let version = id.strip_suffix("-mono").unwrap_or(id);
        let edition = if id.ends_with("-mono") { ".NET" } else { "STD" };
        let mut tags = String::new();
        if app
            .local
            .as_ref()
            .or(app.global.as_ref())
            .is_some_and(|s| s == id)
        {
            tags.push_str("[ACTIVE] ")
        }
        if let Some(b) = app.builds.iter().find(|b| b.id == id) {
            tags.push_str(if b.custom {
                "[CUSTOM] "
            } else {
                "[INSTALLED] "
            });
            tags.push_str(if app.template_ids.contains(id) {
                "[TPL: OK]"
            } else {
                "[TPL: MISSING]"
            });
        }
        if tags.is_empty() {
            tags.push_str("Available")
        }
        let sep = if compact { "\n  " } else { " " };
        ListItem::new(
            i,
            format!(
                "  {version:<version_width$.version_width$} {:<7} {edition:<7}{sep}{tags}",
                github::channel(id)
            ),
        )
    });
    ctx.component(
        "builds",
        List::new(items)
            .row_height(if compact { 2 } else { 1 })
            .paint_item(|_, row| {
                let mut text = Text::from(row.label.to_owned());
                if let Some(line) = text.lines.get_mut(1) {
                    line.style =
                        ratatui::style::Style::new().fg(if row.label.contains("[ACTIVE]") {
                            Color::LightGreen
                        } else {
                            Color::Gray
                        });
                }
                text
            })
            .item_focus(|a: &App| Some(a.row), Msg::Move)
            .selection(|a| Some(a.row), Msg::Row)
            .scroll(|a| a.scroll, Msg::Scroll),
        list,
    );
    let panel = Block::bordered()
        .title(" Build inspector ")
        .border_style(Color::DarkGray);
    let inner = panel.inner(right);
    ctx.paint_widget(panel, right);
    let Some(&id) = ids.get(app.row) else {
        let text = if !app.filter.is_empty() || app.flavor != crate::app::Flavor::All {
            "No matches. Esc clears filters."
        } else if available {
            if app.progress.is_some() {
                "Loading releases…"
            } else {
                "No releases loaded. Press f to retry."
            }
        } else {
            "Choose Available Releases with Tab, then press Enter to install.\n\nPress r to register a local build."
        };
        ctx.paint_widget(Paragraph::new(text).wrap(Wrap { trim: false }), inner);
        return;
    };
    let path_line = |label: &str, path: &std::path::Path| {
        let text = path
            .strip_prefix(app.paths.root.parent().unwrap_or(&app.paths.root))
            .map(|p| format!("~/{}", p.display()))
            .unwrap_or_else(|_| path.display().to_string());
        let space = (inner.width as usize).saturating_sub(label.len() + 2);
        let short = if text.chars().count() > space {
            format!(
                "…{}",
                text.chars()
                    .skip(text.chars().count().saturating_sub(space.saturating_sub(1)))
                    .collect::<String>()
            )
        } else {
            text
        };
        Line::from(vec![format!("{label}  ").gray(), short.into()])
    };
    let mut lines = vec![Line::from(id.to_owned().bold().cyan())];
    let mut buttons = vec![];
    if let Some(build) = app.builds.iter().find(|b| b.id == id) {
        let status = app.checks.get(id).cloned().unwrap_or_else(|| {
            if build.custom {
                "Local baseline".into()
            } else {
                "Checked on install".into()
            }
        });
        lines.push(Line::raw(format!("SHA-512   {status}")));
        lines.push(path_line("Engine", &build.binary));
        buttons.push(('o', "[Enter] Launch editor"));
        lines.push(path_line("Templates", &build.templates));
        if !build.custom {
            buttons.push(('t', "[t] Download templates"))
        }
        buttons.extend([
            ('g', "[g] Set as global"),
            ('l', "[l] Pin to current project"),
            ('v', "[v] Verify SHA-512"),
            ('d', "[d] Remove"),
        ]);
    } else {
        lines.push(Line::raw(if id.ends_with("-mono") {
            "Godot .NET / Mono"
        } else {
            "Godot Standard"
        }));
        lines.push(path_line("Install to", &app.paths.versions().join(id)));
        lines.push(path_line("Templates", &app.paths.folder(id)));
        buttons.push(('i', "[Enter/i] Install engine"));
    }
    let [details, actions] = Layout::vertical([Min(0), Length(buttons.len() as u16)]).areas(inner);
    ctx.paint_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), details);
    for ((key, title), row) in buttons.iter().zip(
        Layout::vertical(vec![Length(1); buttons.len()])
            .split(actions)
            .iter(),
    ) {
        action(ctx, *key, title, *row, app.progress.is_some());
    }
}

fn footer(f: &mut Frame, app: &App, area: Rect) {
    let hints = if app.modal.is_some() {
        vec![" [Tab] Next   [Enter] Confirm   [Esc] Cancel"]
    } else if app.page == Page::Settings {
        vec![
            " [↑/↓] Fields   [Enter/Esc] End edit   [p] Channel",
            " [s] Save settings   [c] Clear cache   [Tab] View   [a] Activity   [q] Quit",
        ]
    } else {
        vec![
            if app
                .selected()
                .is_some_and(|id| app.builds.iter().any(|b| b.id == id))
            {
                " [Enter] Launch editor   [t] Get templates   [g] Set global   [l] Set local"
            } else {
                " [Enter/i] Install   [t] Get templates   [g] Set global   [l] Set local"
            },
            " [v] Verify   [r] Register custom   [d] Delete   [f] Reload   [c] Clear cache",
            " [Tab] View   [↑/↓] Move   [Esc] Reset   [a] Toggle activity   [q] Quit",
        ]
    };
    f.render_widget(
        Paragraph::new(hints.into_iter().map(Line::raw).collect::<Vec<_>>()).cyan(),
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
    let labels = app.global.as_deref().unwrap_or("none").len()
        + app.local.as_deref().unwrap_or("none").len();
    let head_height = if (area.width as usize) < 104 + labels {
        4
    } else {
        3
    };
    let log_height = if app.progress.is_some() { 4 } else { 1 };
    let footer_height = if app.page == Page::Settings { 2 } else { 3 };
    let [head, nav, body, log, foot] = Layout::vertical([
        Length(head_height),
        Length(1),
        Min(0),
        Length(log_height),
        Length(footer_height),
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
    runtime.render(f, area, app, &Theme::default_dark(), |ctx| {
        ctx.component(
            "tabs",
            Tabs::new(tabs.clone())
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
            ctx.modal(
                "dialog",
                dialog(kind, ids.get(app.row).copied().unwrap_or("")),
                area,
            )
        }
    });
    if !app.toasts.is_empty() && app.log_offset.is_none() && app.modal.is_none() {
        f.render_widget(
            ToasterWidget::new(&app.toasts, app.since.elapsed())
                .toast_width(44)
                .themed(&Theme::default_dark()),
            toast_area(area),
        );
    }
}
