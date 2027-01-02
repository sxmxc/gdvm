use super::{App, Msg, Surface, Theme, middle};
use ratatui::{
    layout::{Constraint::*, Layout},
    style::{Color, Style, Stylize},
    text::Line,
    widgets::{
        Cell, Row, Scrollbar, ScrollbarOrientation, ScrollbarState, StatefulWidget, Table,
        TableState,
    },
};
use ratcn::runtime::{
    Component, Event, EventCtx, EventResult, KeyCode, MouseButton, MouseKind, PaintCtx,
    ScopeOptions, ScrollDirection,
};

#[derive(Default)]
pub(super) struct Builds {
    offset: usize,
    height: usize,
    count: usize,
}

impl Builds {
    fn offset_for(&self, row: usize) -> usize {
        self.offset
            .min(row)
            .max((row + 1).saturating_sub(self.height))
            .min(self.count.saturating_sub(self.height))
    }
}

fn row(app: &App, id: &str, width: u16, wide: bool, hovered: bool, selected: bool) -> Row<'static> {
    let ui = Theme::new(app.theme());
    let version = id.strip_suffix("-mono").unwrap_or(id);
    let mono = version != id;
    let active = app.local.as_deref() == Some(id);
    let queued = app.downloads.find(id, false).or_else(|| {
        if wide {
            None
        } else {
            app.downloads.find(id, true)
        }
    });
    let label = if let Some(i) = queued {
        let mut text = i.compact();
        if i.templates {
            text = format!("T {text}")
        }
        text.fg(ui.controls.primary)
    } else if let Some(stage) = app.stage(id) {
        stage.fg(ui.controls.primary)
    } else if let Some(entry) = app.entry(id) {
        if let Some(problem) = &entry.problem {
            problem.label.fg(ui.controls.destructive)
        } else if entry.build.as_ref().is_some_and(|b| b.custom) {
            "Custom".fg(ui.success)
        } else if wide {
            "Installed".fg(ui.success)
        } else {
            let status = app.templates(id);
            let label = match status {
                crate::core::templates::TemplateStatus::WrongVersion => "Mismatch",
                crate::core::templates::TemplateStatus::Unavailable => "No access",
                _ => status.label(),
            };
            format!("T {label}").fg(
                if status == crate::core::templates::TemplateStatus::Installed {
                    ui.success
                } else {
                    ui.controls.warning
                },
            )
        }
    } else {
        "Available".fg(ui.controls.muted_foreground)
    };
    let mut status = vec![label];
    if active {
        status.insert(0, "★ ".fg(ui.controls.primary));
    }
    let display = if app.view.history.favorites.contains(id) {
        format!("♥ {version}")
    } else {
        version.to_owned()
    };
    let mut name = Cell::from(middle(&display, width as usize));
    if selected && ui.controls.background == Color::Reset {
        name = name.bg(ui.selection).fg(ui.selected_text());
    } else if active {
        name = name.fg(ui.controls.primary);
    }
    if let Some(value) = app.sort_value(id) {
        status = vec![value.fg(ui.controls.primary)];
    }
    let mut cells = vec![
        name,
        Cell::from(if mono { ".NET" } else { "Standard" }).fg(if mono {
            ui.mono
        } else {
            ui.controls.muted_foreground
        }),
        Cell::from(Line::from(status)),
    ];
    if wide {
        cells.push(Cell::from(if let Some(i) = app.downloads.find(id, true) {
            i.compact()
        } else if app.entry(id).is_some_and(|e| e.problem.is_none()) {
            app.templates(id).label().to_owned()
        } else {
            "—".to_owned()
        }));
    }
    let row = Row::new(cells).height(1);
    if hovered { row.underlined() } else { row }
}

impl Component<App, Msg> for Builds {
    fn scope_options(&self, _: &App) -> ScopeOptions {
        ScopeOptions::default().focusable(true)
    }

    fn declare(&mut self, ctx: &mut Surface<'_>) {
        self.height = ctx.area().height.saturating_sub(1) as usize;
        self.count = ctx.state().ids().len();
        self.offset = ctx.state().scroll;
        self.offset = self.offset_for(ctx.state().row);
    }

    fn paint(&mut self, ctx: &mut PaintCtx<'_, App>) {
        let [area, bar] = Layout::horizontal([Min(0), Length(1)]).areas(ctx.area());
        let app = ctx.state();
        let ui = Theme::new(app.theme());
        let ids = app.ids();
        let hover = ctx
            .hover_position()
            .filter(|p| area.contains(*p))
            .and_then(|p| p.y.checked_sub(area.y + 1))
            .map(|r| self.offset + r as usize);
        let wide = area.width >= 58;
        let status = 14;
        let version_width = area
            .width
            .saturating_sub(status + 8 + 4 + if wide { 15 } else { 0 });
        let mut widths = vec![Min(6), Length(8), Length(status)];
        let mut titles = vec![
            "Version",
            "Edition",
            match app.filter().criteria.sort {
                crate::app::library::Sort::Launch => "Last launch",
                crate::app::library::Sort::Installed => "Installed on",
                crate::app::library::Sort::Size => "Disk usage",
                _ => {
                    if wide {
                        "Status"
                    } else {
                        "Status / Tpl"
                    }
                }
            },
        ];
        if wide {
            widths.push(Length(14));
            titles.push("Templates");
        }
        let projects = app.page == super::Page::Projects;
        if projects {
            (widths, titles) = if wide {
                (
                    vec![Min(6), Length(16), Length(7), Length(17)],
                    vec!["Project", "Engine", "Edition", "Status"],
                )
            } else {
                (
                    vec![Min(6), Length(10), Length(17)],
                    vec!["Project", "Engine", "Status"],
                )
            }
        }
        let header = Row::new(titles).fg(ui.controls.muted_foreground).bold();
        let rows = ids
            .iter()
            .enumerate()
            .skip(self.offset)
            .take(self.height)
            .map(|(i, id)| {
                if projects {
                    let row =
                        super::projects::row(app, app.projects.get(id).unwrap(), area.width, wide);
                    if hover == Some(i) {
                        row.underlined()
                    } else {
                        row
                    }
                } else {
                    row(app, id, version_width, wide, hover == Some(i), app.row == i)
                }
            });
        let highlight = if ui.controls.background == Color::Reset {
            Style::new().bold()
        } else {
            Style::new().bg(ui.selection).bold()
        };
        let table = Table::new(rows, widths)
            .header(header)
            .column_spacing(1)
            .highlight_symbol("▶ ".fg(ui.controls.primary))
            .row_highlight_style(highlight);
        let mut state = TableState::default()
            .with_selected((!ids.is_empty()).then_some(app.row.saturating_sub(self.offset)));
        ctx.with_buffer(area, |rect, buf| {
            StatefulWidget::render(table, rect, buf, &mut state)
        });
        if self.count > self.height && self.height > 0 {
            let track = Layout::vertical([Length(1), Min(0)]).areas::<2>(bar)[1];
            let mut scroll = ScrollbarState::new(self.count)
                .position(app.row)
                .viewport_content_length(self.height);
            let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .track_symbol(Some("│"))
                .thumb_symbol("┃")
                .track_style(ui.controls.border)
                .thumb_style(ui.controls.primary);
            ctx.with_buffer(track, |rect, buf| scrollbar.render(rect, buf, &mut scroll));
        }
    }

    fn handle_event(
        &mut self,
        event: &Event,
        app: &App,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult<Msg> {
        if self.count == 0 {
            return EventResult::Ignored;
        }
        let last = self.count - 1;
        let row = match event {
            Event::Key(key) => match key.code {
                KeyCode::Up => app.row.saturating_sub(1),
                KeyCode::Down => (app.row + 1).min(last),
                KeyCode::PageUp => app.row.saturating_sub(self.height),
                KeyCode::PageDown => (app.row + self.height).min(last),
                KeyCode::Home => 0,
                KeyCode::End => last,
                _ => return EventResult::Ignored,
            },
            Event::Mouse(mouse) => match mouse.kind {
                MouseKind::Scroll(ScrollDirection::Down) => (app.row + 3).min(last),
                MouseKind::Scroll(ScrollDirection::Up) => app.row.saturating_sub(3),
                MouseKind::Click(MouseButton::Left) if mouse.row > ctx.area().y => {
                    let row = self.offset + usize::from(mouse.row - ctx.area().y - 1);
                    if row > last {
                        return EventResult::Ignored;
                    }
                    row
                }
                _ => return EventResult::Ignored,
            },
            _ => return EventResult::Ignored,
        };
        EventResult::Emit(Msg::Move(row, self.offset_for(row)))
    }
}
