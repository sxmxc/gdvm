use super::{App, Msg, Surface, Theme, middle};
use ratatui::{
    layout::{Constraint::*, Layout},
    style::Stylize,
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
    pitch: usize,
}

impl Builds {
    fn offset_for(&self, row: usize) -> usize {
        self.offset
            .min(row)
            .max((row + 1).saturating_sub(self.height))
            .min(self.count.saturating_sub(self.height))
    }
}

fn columns(app: &App, width: u16) -> Vec<(&'static str, u16)> {
    use crate::app::{Page, library::Sort};
    let headings = match app.page {
        Page::Projects => ["Project", "Engine", "Source", "Status"],
        Page::Installed => ["Editor", "Edition", "Used as", "Templates"],
        _ => ["Release", "Edition", "Channel", "Status"],
    };
    let last = match app.filter().criteria.sort {
        Sort::Launch => "Last launch",
        Sort::Installed => "Installed on",
        Sort::Size => "Disk usage",
        _ => headings[3],
    };
    if width < 28 {
        let status = width.saturating_sub(11).clamp(5, 10).min(width);
        return vec![(headings[0], width - status), (last, status)];
    }
    if width < 38 {
        return vec![(headings[0], width - 17), (headings[1], 9), (last, 8)];
    }
    if width < 55 {
        return vec![
            (headings[0], width.saturating_sub(24)),
            (headings[1], 10),
            (last, 14),
        ];
    }
    let name = (u32::from(width) * 35 / 100) as u16;
    let engine = (u32::from(width) * 22 / 100) as u16;
    let status = if width < 80 {
        17.min(width - name - engine - 11)
    } else {
        20
    };
    let source = width - name - engine - status;
    vec![
        (headings[0], name),
        (headings[1], engine),
        (headings[2], source),
        (last, status),
    ]
}

fn row(app: &App, id: &str, cols: &[(&str, u16)], hover: bool) -> Row<'static> {
    use super::{Page, browser};
    let ui = Theme::new(app.theme());
    let c = ui.controls;
    let muted = c.muted_foreground;
    let (values, color) = if app.page == Page::Projects {
        let p = app.projects.get(id).unwrap();
        let resolved = p.engine(app.global.as_deref());
        let source = match p.source(app.global.as_deref()) {
            "Project pin" => "Pinned",
            "Inherited pin" => "Inherited",
            "Global default" => "Global",
            _ => "—",
        };
        let status = app.project_status(p);
        let color = match status.as_str() {
            "Ready" => ui.success,
            "Invalid project" | "Missing project" | "Failed" => c.destructive,
            _ => c.warning,
        };
        (
            [
                p.meta.name.clone(),
                resolved
                    .map(|id| browser::engine(id, false))
                    .unwrap_or_else(|| "—".into()),
                source.into(),
                status,
            ],
            color,
        )
    } else {
        let mut name = browser::version(id).to_owned();
        if app.view.history.favorites.contains(id) {
            name.insert_str(0, "♥ ")
        }
        let installed = app.page == Page::Installed;
        let source = if installed {
            browser::usage(app, id)
        } else {
            app.channel.label().into()
        };
        let (status, color) = if let Some(problem) = app.entry(id).and_then(|e| e.problem.as_ref())
        {
            (problem.label, c.destructive)
        } else if let Some(item) = app
            .downloads
            .find(id, false)
            .or_else(|| app.downloads.find(id, true))
        {
            (item.stage(), c.primary)
        } else if let Some(stage) = app.stage(id) {
            (stage, c.primary)
        } else if installed {
            let tpl = app.templates(id);
            (
                tpl.label(),
                match tpl {
                    crate::core::templates::TemplateStatus::Installed => ui.success,
                    crate::core::templates::TemplateStatus::Missing => muted,
                    _ => c.warning,
                },
            )
        } else if app.usable(id) {
            ("Installed", ui.success)
        } else {
            ("Available", muted)
        };
        (
            [
                name,
                browser::edition(id).into(),
                source,
                app.sort_value(id).unwrap_or_else(|| status.into()),
            ],
            color,
        )
    };
    let cells = cols.iter().enumerate().map(|(i, (_, width))| {
        let last = i + 1 == cols.len();
        let index = if last { 3 } else { i };
        let value = match values[index].as_str() {
            "Missing editor" if last && *width < 14 => "Missing",
            value => value,
        };
        Cell::from(middle(
            value,
            width.saturating_sub(u16::from(!last)) as usize,
        ))
        .fg([c.foreground, c.foreground, muted, color][index])
    });
    let row = Row::new(cells);
    if hover { row.underlined() } else { row }
}

impl Component<App, Msg> for Builds {
    fn scope_options(&self, _: &App) -> ScopeOptions {
        ScopeOptions::default().focusable(true)
    }

    fn declare(&mut self, ctx: &mut Surface<'_>) {
        self.pitch =
            if ctx.area().height >= 24 || (ctx.state().stacked() && ctx.area().height >= 19) {
                2
            } else {
                1
            };
        self.height = ctx.area().height.saturating_sub(1) as usize / self.pitch;
        self.count = ctx.state().ids().len();
        self.offset = ctx.state().scroll;
        self.offset = self.offset_for(ctx.state().row);
    }

    fn paint(&mut self, ctx: &mut PaintCtx<'_, App>) {
        let [area, bar] = Layout::horizontal([Min(0), Length(u16::from(self.count > self.height))])
            .areas(ctx.area());
        let app = ctx.state();
        let ui = Theme::new(app.theme());
        let ids = app.ids();
        let hover = ctx
            .hover_position()
            .filter(|p| area.contains(*p))
            .and_then(|p| p.y.checked_sub(area.y + 1))
            .map(|r| self.offset + r as usize / self.pitch);
        let pointer = if area.width < 55 { "▸ " } else { "▸  " };
        let cols = columns(
            app,
            area.width.saturating_sub(pointer.chars().count() as u16),
        );
        let header = Row::new(cols.iter().map(|(name, _)| *name))
            .fg(ui.controls.muted_foreground)
            .bold();
        let rows = ids
            .iter()
            .enumerate()
            .skip(self.offset)
            .take(self.height)
            .map(|(i, id)| {
                row(app, id, &cols, hover == Some(i)).bottom_margin(self.pitch as u16 - 1)
            });
        let table = Table::new(rows, cols.iter().map(|(_, w)| Length(*w)))
            .header(header)
            .column_spacing(0)
            .highlight_symbol(pointer.fg(ui.controls.primary))
            .row_highlight_style(ui.highlight(app.stacked()));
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
                    let row = self.offset + usize::from(mouse.row - ctx.area().y - 1) / self.pitch;
                    if row > last || row >= self.offset + self.height {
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
