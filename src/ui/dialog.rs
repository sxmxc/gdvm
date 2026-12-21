use super::{App, Modal, Msg, Surface, Theme};
use ratatui::{
    layout::{Constraint::*, Layout, Rect},
    style::Stylize,
    widgets::{Clear, Padding, Paragraph, Wrap},
};
use ratcn::{
    Button, Input,
    runtime::{Component, Event, EventCtx, EventResult, KeyCode, PaintCtx, ScopeOptions, TabWrap},
};

pub(super) struct Field {
    pub title: &'static str,
    pub input: Option<Input<App, Msg>>,
}
impl Component<App, Msg> for Field {
    fn declare(&mut self, ctx: &mut Surface<'_>) {
        let ui = Theme::new(ctx.state().form.theme);
        let inner = ui.panel("", false).inner(ctx.area());
        ctx.component("input", self.input.take().unwrap(), inner);
    }

    fn paint(&mut self, ctx: &mut PaintCtx<'_, App>) {
        let ui = Theme::new(ctx.state().form.theme);
        ctx.widget(ui.panel(self.title, ctx.contains_focus()), ctx.area());
    }
}

pub(super) struct Dialog(pub Modal);

impl Dialog {
    fn content(&self, selected: &str) -> (&'static str, String, &'static str) {
        match self.0 {
            Modal::Help => ("Keyboard shortcuts", [
                "Tab / Shift+Tab    Next / previous view",
                "↑ ↓ / PgUp PgDn   Move by row / page",
                "Home / End         First / last row",
                "Enter              Install or launch",
                "p / m              Change channel / edition",
                "/                  Search builds",
                "Esc                Clear filters or dismiss",
                "r / d              Register / remove",
                "g / l              Global default / project pin",
                "t / v              Templates / verify",
                "f / c              Reload releases / clear cache",
                "a                  Activity and errors",
                "Settings           p Channel   t Theme   s Save",
                "q                  Quit when idle",
            ].join("\n"), "Close"),
            Modal::Register => ("Register custom build", String::new(), "Register"),
            Modal::Filter => ("Search builds", String::new(), "Apply"),
            Modal::Delete => ("Confirm delete", format!("Remove {selected}? Custom files and export templates will stay in place."), "Remove"),
            Modal::Clear => ("Clear download cache", "Delete downloaded ZIP and TPZ files? Installed editors and templates will stay in place.".into(), "Clear cache"),
            Modal::Conflict => ("Another godot command is on PATH", "Enabling gdvm may change which editor opens when you type godot. The existing program will stay in place.".into(), "Enable command"),
        }
    }

    pub fn area(&self, area: Rect) -> Rect {
        let height = match self.0 {
            Modal::Help => 20,
            Modal::Register => 16,
            Modal::Filter => 9,
            _ => 10,
        };
        area.centered(Length(62), Length(height))
    }
}

impl Component<App, Msg> for Dialog {
    fn scope_options(&self, _: &App) -> ScopeOptions {
        ScopeOptions::default().tab_wrap(TabWrap::Wrap)
    }

    fn declare(&mut self, ctx: &mut Surface<'_>) {
        let ui = Theme::new(ctx.state().form.theme);
        let (title, description, submit) = self.content(ctx.state().selected().unwrap_or(""));
        let block = ui
            .panel(title, true)
            .padding(Padding::symmetric(2, 1))
            .bg(ui.controls.surface);
        let area = ctx.area();
        let inner = block.inner(area);
        ctx.paint_widget(Clear, area);
        ctx.paint_widget(block, area);
        let [content, hint, buttons] =
            Layout::vertical([Min(0), Length(1), Length(1)]).areas(inner);
        let fields: &[&'static str] = match self.0 {
            Modal::Register => &[
                "Version ID",
                "Executable path",
                "Template directory (optional)",
            ],
            Modal::Filter => &["Filter by version"],
            _ => &[],
        };
        if fields.is_empty() {
            ctx.paint_widget(
                Paragraph::new(description)
                    .fg(ui.controls.foreground)
                    .wrap(Wrap { trim: false }),
                content,
            );
        } else {
            let rows = Layout::vertical(vec![Length(3); fields.len()]).split(content);
            for (i, &title) in fields.iter().enumerate() {
                let input = Input::new()
                    .value(move |a: &App| &a.inputs[i], move |v| Msg::Edit(i, v))
                    .on_submit(|| Msg::Accept);
                ctx.component(
                    title,
                    Field {
                        title,
                        input: Some(input),
                    },
                    rows[i],
                );
            }
        }
        if self.0 == Modal::Register && !ctx.state().toasts.is_empty() {
            ctx.paint_widget(
                Paragraph::new("Enter a version ID and executable path.")
                    .fg(ui.controls.destructive),
                hint,
            );
        }
        if self.0 == Modal::Help {
            ctx.component(
                "close",
                Button::new("Close")
                    .style(move |_| ui.button('x'))
                    .on_press(|| Msg::Close),
                buttons,
            );
            return;
        }
        let [_, accept, _, cancel] =
            Layout::horizontal([Min(0), Length(19), Length(2), Length(12)]).areas(buttons);
        let key = if matches!(self.0, Modal::Clear | Modal::Delete) {
            'd'
        } else {
            's'
        };
        ctx.component(
            "submit",
            Button::new(submit)
                .style(move |_| ui.button(key))
                .on_press(|| Msg::Accept),
            accept,
        );
        ctx.component(
            "cancel",
            Button::new("Cancel")
                .style(move |_| ui.button('x'))
                .on_press(|| Msg::Close),
            cancel,
        );
    }

    fn handle_event(&mut self, event: &Event, _: &App, _: &mut EventCtx<'_>) -> EventResult<Msg> {
        let Event::Key(key) = event else {
            return EventResult::Ignored;
        };
        match key.code {
            KeyCode::Char('?') if self.0 == Modal::Help => EventResult::Emit(Msg::Close),
            KeyCode::Esc => EventResult::Emit(Msg::Close),
            KeyCode::Char('y' | 'Y') if self.0.confirmation() => EventResult::Emit(Msg::Accept),
            KeyCode::Char('n' | 'N') if self.0.confirmation() => EventResult::Emit(Msg::Close),
            _ => EventResult::Ignored,
        }
    }
}
