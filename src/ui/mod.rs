use crate::{
    app::{App, Flavor, Modal, Msg},
    core::installer::Progress,
};
use ratatui::{
    Frame,
    layout::{Constraint::*, Layout, Rect},
    style::{Color, Stylize},
    text::{Line, Text},
    widgets::{Block, Paragraph, Wrap},
};
use ratcn::{
    Button, Dialog, Input, List, ListItem, ProgressWidget, Tab, Tabs, Theme, ToasterWidget,
    runtime::Ratcn,
};
use throbber_widgets_tui::{Throbber, ThrobberState};

pub fn toast_area(area: Rect) -> Rect {
    let [_, bottom, _] = Layout::vertical([Min(0), Length(5), Length(6)]).areas(area);
    Layout::horizontal([Min(0), Length(46)]).areas::<2>(bottom)[1]
}
fn size(n: u64) -> String {
    format!("{:.1} MiB", n as f64 / 1048576.)
}
fn dialog(kind: Modal, selected: &str) -> Dialog<App, Msg> {
    let mut dialog = Dialog::new().outer_width(62).on_dismiss(|| Msg::Close);
    let action = match kind {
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
    let panel = Block::bordered()
        .title(if app.log_offset.is_some() {
            " Activity · newest first "
        } else {
            " Activity  [a] "
        })
        .border_style(Color::DarkGray);
    let inner = panel.inner(area);
    f.render_widget(panel, area);
    if let Some(progress) = &app.progress
        && app.log_offset.is_none()
    {
        let [title, detail] = Layout::vertical([Length(1), Min(0)]).areas(inner);
        match progress {
            Progress::Stage(stage) => {
                f.render_stateful_widget(
                    Throbber::default().label(app.operation.as_str().cyan()),
                    title,
                    spinner,
                );
                f.render_widget(Paragraph::new(*stage), detail);
            }
            Progress::Bytes(n, Some(total)) if *total > 0 => {
                let label = format!("{}   {} / {}", app.operation, size(*n), size(*total));
                f.render_widget(Paragraph::new(label.cyan()), title);
                f.render_widget(
                    ProgressWidget::new((*n as f64 / *total as f64).min(1.))
                        .themed(&Theme::default_dark())
                        .show_value(true),
                    detail,
                );
            }
            Progress::Bytes(n, _) => {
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

fn inspector(
    f: &mut Frame,
    app: &App,
    area: Rect,
    selected: &str,
    current: Option<&crate::core::Build>,
) {
    let panel = Block::bordered()
        .title(" Build inspector ")
        .border_style(Color::DarkGray);
    let mut lines = vec![];
    if selected.is_empty() {
        if app.flavor != Flavor::All || !app.filter.is_empty() {
            lines.extend([
                Line::from("No matches".yellow()),
                Line::raw("Esc clears both filters."),
            ]);
        } else if app.available {
            lines.push(Line::raw(if app.progress.is_some() {
                "Loading releases…"
            } else {
                "No releases loaded. Press f to retry."
            }));
        } else {
            lines.extend([
                Line::from("Get started".cyan().bold()),
                Line::raw(""),
                Line::raw("1  Open Available Releases with Tab."),
                Line::raw("2  Choose a build and press i."),
                Line::raw("3  Press u to set your default."),
                Line::raw(""),
                Line::raw("Already have Godot? Register it with r."),
            ]);
        }
    } else {
        lines.push(Line::from(selected.cyan().bold()));
        if let Some(b) = current {
            let status = app.checks.get(selected).map_or(
                if b.custom {
                    "Local baseline"
                } else {
                    "Checked on install"
                },
                String::as_str,
            );
            lines.push(Line::from(vec![
                "SHA-512  ".gray(),
                status.fg(match status {
                    "Failed" => Color::LightRed,
                    "Verified" => Color::LightGreen,
                    _ => Color::White,
                }),
            ]));
            lines.extend([
                Line::raw(""),
                Line::from("Executable".cyan()),
                Line::raw(b.executable().display().to_string()),
                Line::from(
                    if app.template_ids.contains(selected) {
                        "Templates · present"
                    } else {
                        "Templates · missing"
                    }
                    .cyan(),
                ),
                Line::raw(b.templates.display().to_string()),
            ]);
        } else {
            lines.push(Line::raw(if selected.ends_with("-mono") {
                "Godot .NET / Mono"
            } else {
                "Godot Standard"
            }));
            lines.extend([
                Line::raw(""),
                Line::from("Install location".cyan()),
                Line::raw(app.paths.versions().join(selected).display().to_string()),
                Line::from("Templates".cyan()),
                Line::raw(app.paths.folder(selected).display().to_string()),
                Line::raw(""),
                Line::raw("The archive is checked against the official SHA-512 digest."),
            ]);
        }
    }
    f.render_widget(
        Paragraph::new(Text::from(lines))
            .block(panel)
            .wrap(Wrap { trim: false }),
        area,
    );
}

pub fn render(
    f: &mut Frame,
    app: &App,
    runtime: &mut Ratcn<App, Msg>,
    spinner: &mut ThrobberState,
) {
    let theme = Theme::default_dark();
    let area = f.area();
    let [top, body, log, foot] =
        Layout::vertical([Length(2), Min(0), Length(4), Length(2)]).areas(area);
    let global = app.global.as_deref().unwrap_or("—");
    let local = app.local.as_deref().unwrap_or("—");
    f.render_widget(
        Paragraph::new(vec![
            Line::from(vec![
                " GDVM ".black().on_cyan().bold(),
                "   Global ".gray(),
                global.bold(),
                "   Local ".gray(),
                local.bold(),
                "   Cache ".gray(),
                size(app.cache).into(),
            ]),
            Line::from(format!(" {}", app.paths.cwd.display()).dark_gray()),
        ]),
        top,
    );
    if app.log_offset.is_some() {
        activity(f, app, body.union(log), spinner);
        f.render_widget(
            Paragraph::new(" [↑/↓] Browse entries   [Esc] Back".cyan()),
            foot,
        );
        return;
    }
    let [left, right] = Layout::horizontal([Percentage(54), Percentage(46)]).areas(body);
    let [tabs, filters, list] = Layout::vertical([Length(3), Length(1), Min(0)]).areas(left);
    let ids = app.ids();
    let selected = ids.get(app.row).copied().unwrap_or("");
    let current = app.builds.iter().find(|b| b.id == selected);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            " [m] ".cyan(),
            app.flavor.label().bold(),
            format!("  ·  {} builds  ", ids.len()).gray(),
            app.filter.as_str().yellow(),
        ])),
        filters,
    );
    inspector(f, app, right, selected, current);
    activity(f, app, log, spinner);
    let hint = if app.modal.is_some() {
        " [Tab] Next   [Enter] Confirm   [Esc] Cancel"
    } else if app.progress.is_some() {
        " [Tab] Switch view   [a] Activity   Wait for completion to quit"
    } else if current.is_some_and(|b| b.custom) {
        " [u] Global   [l] Local   [v] Verify   [d] Unregister"
    } else if current.is_some() {
        " [t] Templates   [u] Global   [l] Local   [v] Verify   [d] Remove"
    } else if selected.is_empty() && app.available {
        " [f] Retry   [Esc] Clear filters"
    } else if selected.is_empty() {
        " [Tab] Browse releases   [Esc] Clear filters"
    } else {
        " [i] Install engine   [f] Reload releases   [Esc] Clear filters"
    };
    let extra = if app.modal.is_some() || app.progress.is_some() {
        ""
    } else {
        " [Tab] View   [↑/↓] Move   [m] Edition   [/] Filter   [r] Register   [q] Quit"
    };
    f.render_widget(
        Paragraph::new(vec![Line::raw(hint), Line::from(extra.cyan())]),
        foot,
    );
    let items = ids.into_iter().enumerate().map(|(i, id)| {
        let build = app.builds.iter().find(|b| b.id == id);
        let mut label = id.to_string();
        if global == id {
            label.push_str(" [ACTIVE]")
        }
        if local == id {
            label.push_str(" [LOCAL]")
        }
        if id.ends_with("-mono") {
            label.push_str(" [.NET]")
        }
        if let Some(b) = build {
            if b.custom {
                label.push_str(" [CUSTOM]")
            }
            label.push_str(if app.template_ids.contains(id) {
                " [TPL: OK]"
            } else {
                " [TPL: MISSING]"
            });
        }
        ListItem::new(i, label)
    });
    runtime.render(f, area, app, &theme, |ctx| {
        ctx.component(
            "builds",
            List::new(items.clone())
                .item_focus(|a: &App| Some(a.row), Msg::Move)
                .selection(|a| Some(a.row), Msg::Row)
                .scroll(|a| a.scroll, Msg::Scroll),
            list,
        );
        ctx.component(
            "tabs",
            Tabs::new([
                Tab::new(false, "Installed"),
                Tab::new(true, "Available Releases"),
            ])
            .selection(|a: &App| Some(a.available), Msg::Tab)
            .item_focus(|a| Some(a.available), Msg::Tab),
            tabs,
        );
        if let Some(kind) = app.modal {
            ctx.modal("dialog", dialog(kind, selected), area)
        }
    });
    f.render_widget(
        ToasterWidget::new(&app.toasts, app.since.elapsed())
            .toast_width(44)
            .themed(&theme),
        toast_area(area),
    );
}
