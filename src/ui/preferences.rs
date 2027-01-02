use super::*;
use crate::app::settings::CATEGORIES;
use ratcn::{List, ListItem, ListStyle, Select, SelectStyle};

fn picker(ctx: &mut Surface<'_>, id: &'static str, label: &str, choices: &[&str], area: Rect) {
    let app = ctx.state();
    let ui = Theme::new(app.theme());
    let c = ui.controls;
    let focused = app.focus.contains_path([id]);
    let [title, field, _] = Layout::horizontal([
        Length(label.len() as u16 + 3),
        Length(if id == "theme" { 19 } else { 14 }),
        Min(0),
    ])
    .areas(area);
    ctx.paint_widget(
        if focused {
            label.to_owned().bold().fg(c.primary)
        } else {
            label.to_owned().fg(c.muted_foreground)
        },
        title,
    );
    let items = choices
        .iter()
        .enumerate()
        .map(|(i, s)| ListItem::new(i, *s));
    let select = Select::new(items)
        .open(
            move |a: &App| a.form.picker == Some(id),
            move |open| Msg::Picker(open.then_some(id)),
        )
        .item_focus(|a| Some(a.form.cursor), Msg::Cursor)
        .selection(
            move |a| {
                Some(match id {
                    "layout" => a.form.layout as usize,
                    "theme" => a.form.theme as usize,
                    _ => a.form.channel as usize,
                })
            },
            move |i| match id {
                "layout" => Msg::Layout(i),
                "theme" => Msg::Theme(i),
                _ => Msg::Channel(i),
            },
        )
        .style(move |t| SelectStyle {
            focused_trigger_background: t.primary,
            active_value_foreground: t.primary_foreground,
            trigger_background: t.surface,
            indicator: if focused {
                t.primary_foreground
            } else {
                t.primary
            },
            focused_option_background: ui.selection,
            focused_option_foreground: ui.selected_text(),
            ..SelectStyle::from_theme(t)
        });
    ctx.component(id, select, field);
    emphasize(ctx, field, focused);
}

fn preview(ctx: &mut Surface<'_>, area: Rect) {
    use ratatui::widgets::{Row, Table};
    let app = ctx.state();
    let ui = Theme::new(app.theme());
    let c = ui.controls;
    let stacked = app.stacked();
    let (table, details) = if stacked {
        let [rule, table, details] = Layout::vertical([Length(1), Min(3), Length(4)]).areas(area);
        ctx.paint_widget("─".repeat(rule.width as usize).fg(c.border), rule);
        (table.inner(ratatui::layout::Margin::new(2, 0)), details)
    } else {
        let [table, details] = Layout::horizontal([Percentage(55), Min(0)])
            .spacing(1)
            .areas(area);
        let border = ui
            .panel("", false)
            .padding(Padding::horizontal(u16::from(table.width >= 22)));
        let inner = border.inner(table);
        ctx.paint_widget(border, table);
        (inner, details)
    };
    let name_width = 16.min(
        table
            .width
            .saturating_sub(if table.width < 20 { 6 } else { 7 }),
    );
    let rows = ["Harbor", "Café Racer", "Mirage"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            let selected = i == 1;
            let row = Row::new([
                if selected { "▸" } else { "" }.to_owned(),
                middle(name, name_width.saturating_sub(1) as usize),
                "Ready".to_owned(),
            ]);
            if selected {
                row.style(ui.highlight(stacked))
            } else {
                row
            }
        });
    ctx.paint_widget(
        Table::new(rows, [Length(1), Length(name_width), Min(0)])
            .column_spacing(0)
            .header(
                Row::new([
                    "",
                    "Project",
                    if table.width < 20 { "State" } else { "Status" },
                ])
                .fg(c.muted_foreground),
            ),
        table,
    );
    let block = if stacked {
        Block::default()
    } else {
        ui.panel("", false)
    }
    .bg(c.surface)
    .padding(Padding::horizontal(1));
    let body = block.inner(details);
    ctx.paint_widget(block, details);
    let [_, name, meta, _, buttons, _, actions, _] = Layout::vertical([
        Length(u16::from(!stacked && body.height >= 7)),
        Length(1),
        Length(u16::from(!stacked)),
        Max(1),
        Length(1),
        Max(1),
        Length(u16::from(!stacked)),
        Min(0),
    ])
    .areas(body);
    ctx.paint_widget(
        if stacked && name.width < 42 {
            "Café Racer · 4.5 .NET · Pin"
        } else if stacked {
            "Café Racer   ·   4.5 .NET   ·   Project pin"
        } else {
            "Café Racer"
        }
        .bold(),
        name,
    );
    ctx.paint_widget(
        if meta.width < 14 {
            "4.5 .NET"
        } else if meta.width < 22 {
            "4.5 .NET · Pin"
        } else {
            "4.5 .NET · Project pin"
        }
        .fg(c.muted_foreground),
        meta,
    );
    let [primary, _, other] =
        Layout::horizontal([Length(20), Length(if stacked { 4 } else { 0 }), Min(0)])
            .areas(buttons);
    ctx.paint_widget(
        if primary.width < 17 {
            "Enter Open"
        } else if primary.width < 20 {
            "Enter Open editor"
        } else {
            " Enter  Open editor "
        }
        .bg(c.primary)
        .fg(c.primary_foreground)
        .bold(),
        primary,
    );
    let target = if stacked { other } else { actions };
    if target.width >= 10 {
        ctx.paint_widget(
            Line::from(vec![
                "Space ".fg(c.primary).bold(),
                if target.width >= 13 {
                    "Actions"
                } else {
                    "Menu"
                }
                .into(),
            ]),
            target,
        );
    }
}

pub(super) fn settings(ctx: &mut Surface<'_>, app: &App, area: Rect) {
    let ui = Theme::new(app.theme());
    let c = ui.controls;
    let dirty = app.form.dirty(&app.paths);
    let area = area
        .centered(Max(112), Min(0))
        .inner(ratatui::layout::Margin::new(
            if area.width >= 80 { 3 } else { 1 },
            0,
        ));
    let [nav, _, body] = Layout::horizontal([
        Length(17),
        Length(if area.width >= 80 { 4 } else { 1 }),
        Min(0),
    ])
    .areas(area);
    let [_, heading, _, categories] =
        Layout::vertical([Max(1), Length(1), Max(1), Min(6)]).areas(nav);
    ctx.paint_widget("SETTINGS".bold().fg(c.primary), heading);
    ctx.component(
        "categories",
        List::new(
            CATEGORIES
                .into_iter()
                .enumerate()
                .map(|(i, s)| ListItem::new(i, s)),
        )
        .item_focus(
            |a: &App| Some(a.form.category),
            |i, _| Msg::CategoryCursor(i),
        )
        .selection(|a| Some(a.form.category), Msg::Category)
        .row_height(if categories.height >= 12 { 2 } else { 1 })
        .selected_marker(" ▸ ")
        .unselected_marker("   ")
        .focus_symbol("")
        .style(move |t| ListStyle {
            focused_background: c.background,
            selected_foreground: ui.selected_text(),
            selected_focused_background: c.primary,
            selected_focused_foreground: c.primary_foreground,
            ..ListStyle::from_theme(t)
        })
        .paint_item(move |_, item| {
            if item.selected {
                format!(" ▸ {:<14}", item.label)
                    .bold()
                    .bg(ui.selection)
                    .fg(ui.selected_text())
            } else {
                format!("   {}", item.label).fg(c.muted_foreground)
            }
        }),
        categories,
    );
    let [_, title, rule, _, form, actions] =
        Layout::vertical([Max(1), Length(1), Length(1), Max(1), Min(9), Length(1)]).areas(body);
    ctx.paint_widget(CATEGORIES[app.form.category].bold(), title);
    if dirty && title.width >= 30 {
        let [_, status] = Layout::horizontal([Min(0), Length(16)]).areas(title);
        ctx.paint_widget(
            Line::raw("Unsaved changes").right_aligned().fg(c.warning),
            status,
        )
    }
    ctx.paint_widget("─".repeat(rule.width as usize).fg(c.border), rule);
    let [save, discard, _] = Layout::horizontal([Length(9), Length(12), Min(0)]).areas(actions);
    browser::shortcut(ctx, save, 's', "Save", false, app.progress.is_none());
    browser::shortcut(ctx, discard, 'd', "Discard", false, dirty);
    let [first, second, third, extra] =
        Layout::vertical([Length(3), Length(3), Length(3), Min(0)]).areas(form);
    match app.form.category {
        0 => {
            let narrow = form.width < 53;
            let [options, _, caption, sample, _] = Layout::vertical([
                Length(if narrow { 2 } else { 1 }),
                Max(1),
                Length(1),
                Length(10),
                Min(0),
            ])
            .areas(form);
            let [layout, theme] = if narrow {
                Layout::vertical([Length(1), Length(1)])
            } else {
                Layout::horizontal([Percentage(51), Min(0)])
            }
            .areas(options);
            picker(ctx, "layout", "Layout", &["Split", "Stacked"], layout);
            picker(
                ctx,
                "theme",
                "Theme",
                &ThemeChoice::ALL.map(|t| t.label()),
                theme,
            );
            ctx.paint_widget("Preview".fg(c.muted_foreground), caption);
            preview(ctx, sample)
        }
        1 => {
            action(
                ctx,
                'j',
                "j  Project discovery",
                first,
                app.progress.is_some(),
            );
            ctx.paint_widget(
                Paragraph::new("Choose scan directories, startup behavior and Godot sources.")
                    .wrap(Wrap { trim: false })
                    .fg(c.muted_foreground),
                second,
            );
        }
        2 => {
            for (i, row) in [first, second, third].into_iter().enumerate() {
                field(ctx, app, i, row)
            }
            ctx.paint_widget("  Use absolute paths or ~/.".fg(c.muted_foreground), extra)
        }
        3 => {
            picker(
                ctx,
                "channel",
                "Default channel",
                &github::Channel::ALL.map(|c| c.label()),
                Rect { height: 1, ..first },
            );
            field(ctx, app, 4, second);
            ctx.component(
                "cleanup",
                Checkbox::new("[x] Delete archive after install")
                    .checked(|a: &App| a.form.discard_archives, Msg::DiscardArchives),
                Rect { height: 1, ..third },
            );
            action(
                ctx,
                'c',
                &format!("c  Clear cache · {}", size(app.cache)),
                Rect { height: 1, ..extra },
                app.progress.is_some() || app.downloads.busy(),
            );
        }
        4 => {
            field(ctx, app, 3, first);
            ctx.paint_widget(
                Paragraph::new("GitHub token is saved as plain text in config.toml.")
                    .wrap(Wrap { trim: false })
                    .fg(c.warning),
                second,
            )
        }
        _ => {
            let [mark, first] = Layout::horizontal([Length(2), Min(0)]).areas(first);
            if app.focus.contains_path(["command"]) {
                ctx.paint_widget("▶".fg(c.primary), mark)
            }
            ctx.component(
                "command",
                Checkbox::new("[g] Enable godot shim command")
                    .checked(|a: &App| a.form.command, Msg::Command),
                Rect { height: 1, ..first },
            );
            let state = if app.form.command && app.paths.settings.godot_command.is_none() {
                "Save to enable · adds ~/.gdvm/bin to PATH"
            } else if !app.form.command && app.paths.settings.godot_command.is_some() {
                "Save to disable"
            } else {
                &app.form.status
            };
            ctx.paint_widget(
                Paragraph::new(state.to_owned())
                    .wrap(Wrap { trim: false })
                    .fg(c.primary),
                second,
            )
        }
    }
}
fn field(ctx: &mut Surface<'_>, app: &App, i: usize, row: Rect) {
    let mut input = Input::new().value(
        move |a: &App| &a.form.fields[i],
        move |v| Msg::Setting(i, v),
    );
    if i == 4 {
        input = input.placeholder("Blank or 0 for unlimited")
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
        .map(|(_, e)| e.as_str());
    dialog::field(ctx, FIELDS[i], input, &app.form.fields[i], error, row)
}
