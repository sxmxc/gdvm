use ratatui::{
    style::{Color, Stylize},
    widgets::{Block, BorderType},
};
use ratcn::{BorderStyle, ButtonStyle, ButtonVariant, TabsStyle, ToasterStyle};

pub(super) struct Theme {
    pub controls: ratcn::Theme,
    pub success: Color,
    pub mono: Color,
    pub selection: Color,
    pub hover: Color,
}

pub(super) const UI: Theme = {
    let mut controls = ratcn::Theme::default_dark();
    controls.background = Color::Rgb(16, 21, 30);
    controls.foreground = Color::Rgb(220, 229, 241);
    controls.muted_foreground = Color::Rgb(151, 169, 190);
    controls.surface = Color::Rgb(25, 34, 47);
    controls.field = controls.background;
    controls.border = Color::Rgb(64, 83, 104);
    controls.primary = Color::Rgb(121, 204, 228);
    controls.primary_foreground = controls.background;
    controls.secondary = controls.surface;
    controls.secondary_foreground = controls.foreground;
    controls.accent = controls.primary;
    controls.ring = controls.primary;
    controls.cursor = controls.primary;
    controls.destructive = Color::Rgb(237, 146, 146);
    controls.warning = Color::Rgb(225, 185, 119);
    Theme {
        controls,
        success: Color::Rgb(132, 207, 172),
        mono: Color::Rgb(187, 172, 234),
        selection: Color::Rgb(32, 57, 76),
        hover: Color::Rgb(28, 43, 59),
    }
};

impl Theme {
    pub fn panel(&self, title: &'static str, focused: bool) -> Block<'static> {
        let border = if focused {
            self.controls.ring
        } else {
            self.controls.border
        };
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(border);
        if title.is_empty() {
            block
        } else {
            block.title(
                format!(" {title} ")
                    .fg(if focused {
                        border
                    } else {
                        self.controls.foreground
                    })
                    .bold(),
            )
        }
    }

    pub fn button(&self, key: char) -> ButtonStyle {
        let mut style = ButtonStyle::from_theme(&self.controls, ButtonVariant::Ghost);
        style.foreground = match key {
            'd' => self.controls.destructive,
            'o' | 'i' | 's' => self.controls.primary,
            _ => self.controls.foreground,
        };
        style.background = self.controls.background;
        style.focused_background = self.controls.ring;
        style.focused_foreground = self.controls.background;
        style.hovered_background = self.selection;
        style.hovered_foreground = self.controls.primary;
        style
    }

    pub fn tabs(&self) -> TabsStyle {
        let mut tabs = TabsStyle::from_theme(&self.controls);
        tabs.background = self.controls.background;
        tabs.foreground = self.controls.muted_foreground;
        tabs.selected_background = self.selection;
        tabs.selected_foreground = self.controls.primary;
        tabs.selected_focused_background = self.selection;
        tabs.selected_focused_foreground = self.controls.primary;
        tabs.hovered_background = self.hover;
        tabs
    }

    pub fn toast(&self) -> ToasterStyle {
        let mut style = ToasterStyle::from_theme(&self.controls);
        style.border_style = BorderStyle::Rounded;
        style.success = self.success;
        style
    }
}
