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

fn row(app: &App, id: &str, width: u16, hovered: bool, selected: bool) -> Row<'static> {
    let ui = Theme::new(app.theme());
    let version = id.strip_suffix("-mono").unwrap_or(id);
    let mono = version != id;
    let active = app.local.as_deref() == Some(id);
    let label = if let Some(stage) = app.stage(id) {
        stage.fg(ui.controls.primary)
    } else if let Some(build) = app.builds.iter().find(|b| b.id == id) {
        (if build.custom { "Custom" } else { "Installed" }).fg(ui.success)
    } else {
        "Available".fg(ui.controls.muted_foreground)
    };
    let mut status = vec![label];
    if active {
        status.push(" ★".fg(ui.controls.primary));
    }
    let mut name = Cell::from(middle(version, width as usize));
    if selected && ui.controls.background == Color::Reset {
        name = name.bg(ui.selection).fg(ui.selected_text());
    } else if active {
        name = name.fg(ui.controls.primary);
    }
    let row = Row::new([
        name,
        Cell::from(if mono { ".NET" } else { "Standard" }).fg(if mono {
            ui.mono
        } else {
            ui.controls.muted_foreground
        }),
        Cell::from(Line::from(status)),
    ])
    .height(1);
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
        let status = 14;
        let version_width = area.width.saturating_sub(status + 8 + 4);
        let widths = [Min(6), Length(8), Length(status)];
        let header = Row::new(["Version", "Edition", "Status"])
            .fg(ui.controls.muted_foreground)
            .bold();
        let rows = ids
            .iter()
            .enumerate()
            .skip(self.offset)
            .take(self.height)
            .map(|(i, id)| row(app, id, version_width, hover == Some(i), app.row == i));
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
