use ratatui::{
    style::{Color, Stylize},
    widgets::{Block, BorderType},
};
use ratcn::{BorderStyle, ButtonStyle, ButtonVariant, CycleStyle, TabsStyle, ToasterStyle};

use crate::core::paths::ThemeChoice;
use Color::{Reset, Rgb};

#[derive(Clone, Copy)]
pub(super) struct Theme {
    pub rounded: bool,
    pub controls: ratcn::Theme,
    pub success: Color,
    pub mono: Color,
    pub selection: Color,
    pub hover: Color,
}

impl Theme {
    pub fn new(choice: ThemeChoice) -> Self {
        let mut c = ratcn::Theme::terminal();
        let (success, mono, selection, hover) = match choice {
            ThemeChoice::Terminal => {
                c.background = Reset;
                c.foreground = Reset;
                c.muted_foreground = Reset;
                c.surface = Reset;
                c.primary = Color::Cyan;
                c.primary_foreground = Color::Black;
                c.border = Color::DarkGray;
                c.warning = Color::Yellow;
                c.destructive = Color::Red;
                (Color::Green, Color::Magenta, Color::Cyan, Color::DarkGray)
            }
            ThemeChoice::Nord => {
                c = ratcn::Theme::nord();
                (
                    Rgb(163, 190, 140),
                    Rgb(180, 142, 173),
                    Rgb(62, 78, 96),
                    Rgb(58, 68, 85),
                )
            }
            ThemeChoice::TokyoNight => {
                c = ratcn::Theme::tokyo_night();
                (Rgb(158, 206, 106), c.accent, c.secondary, c.field)
            }
            ThemeChoice::Gruvbox => {
                c = ratcn::Theme::gruvbox();
                (Rgb(184, 187, 38), Rgb(211, 134, 155), c.secondary, c.field)
            }
            ThemeChoice::Dracula => {
                c.background = Rgb(40, 42, 54);
                c.foreground = Rgb(248, 248, 242);
                c.muted_foreground = Rgb(189, 198, 224);
                c.surface = Rgb(52, 55, 70);
                c.primary = Rgb(189, 147, 249);
                c.primary_foreground = c.background;
                c.border = Rgb(98, 114, 164);
                c.warning = Rgb(255, 184, 108);
                c.destructive = Rgb(255, 85, 85);
                c.destructive_foreground = c.background;
                (
                    Rgb(80, 250, 123),
                    Rgb(255, 121, 198),
                    Rgb(68, 71, 90),
                    c.surface,
                )
            }
            ThemeChoice::SolarizedDark => {
                c = ratcn::Theme::solarized();
                c.primary = Rgb(85, 174, 230);
                c.primary_foreground = c.background;
                c.destructive = Rgb(255, 110, 99);
                (
                    Rgb(159, 181, 38),
                    Rgb(202, 155, 234),
                    Rgb(12, 65, 79),
                    c.field,
                )
            }
            ThemeChoice::SolarizedLight => {
                c = ratcn::Theme::solarized();
                c.background = Rgb(253, 246, 227);
                c.foreground = Rgb(7, 54, 66);
                c.muted_foreground = Rgb(75, 99, 106);
                c.surface = Rgb(238, 232, 213);
                c.primary = Rgb(16, 99, 153);
                c.warning = Rgb(138, 94, 0);
                c.destructive = Rgb(177, 38, 35);
                (
                    Rgb(76, 108, 0),
                    Rgb(133, 70, 140),
                    Rgb(207, 228, 220),
                    c.surface,
                )
            }
            ThemeChoice::Light => {
                c.background = Rgb(250, 251, 252);
                c.foreground = Rgb(36, 44, 56);
                c.muted_foreground = Rgb(78, 92, 111);
                c.surface = Rgb(238, 242, 246);
                c.primary = Rgb(15, 88, 145);
                c.primary_foreground = Color::White;
                c.border = Rgb(154, 170, 183);
                c.warning = Rgb(137, 86, 11);
                c.destructive = Rgb(163, 45, 47);
                (
                    Rgb(12, 111, 75),
                    Rgb(110, 68, 157),
                    Rgb(204, 229, 245),
                    Rgb(227, 237, 244),
                )
            }
        };
        c.field = c.background;
        c.secondary = c.surface;
        c.secondary_foreground = c.foreground;
        c.accent = c.primary;
        c.cursor = c.primary;
        c.ring = c.primary;
        Self {
            controls: c,
            success,
            mono,
            selection,
            hover,
            rounded: choice == ThemeChoice::Nord,
        }
    }

    pub fn selected_text(self) -> Color {
        if self.controls.background == Reset {
            self.controls.primary_foreground
        } else {
            self.controls.primary
        }
    }

    pub fn panel(&self, title: &'static str, focused: bool) -> Block<'static> {
        let border = if focused {
            self.controls.ring
        } else {
            self.controls.border
        };
        let block = Block::bordered()
            .border_type(if self.rounded {
                BorderType::Rounded
            } else {
                BorderType::Plain
            })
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
        style.focused_foreground = self.controls.primary_foreground;
        style.hovered_background = self.selection;
        style.hovered_foreground = self.selected_text();
        style
    }

    pub fn cycle(self) -> CycleStyle {
        let mut style = CycleStyle::from_theme(&self.controls);
        style.focused_foreground = self.controls.primary;
        style.focused_background = self.controls.background;
        style.hovered_foreground = self.selected_text();
        style.hovered_background = self.selection;
        style
    }

    pub fn tabs(&self) -> TabsStyle {
        let mut tabs = TabsStyle::from_theme(&self.controls);
        tabs.background = self.controls.background;
        tabs.foreground = self.controls.muted_foreground;
        tabs.selected_background = self.selection;
        tabs.selected_foreground = self.selected_text();
        tabs.selected_focused_background = self.selection;
        tabs.selected_focused_foreground = self.selected_text();
        tabs.hovered_background = self.hover;
        tabs.selected_hovered_background = self.selection;
        tabs.selected_hovered_foreground = self.selected_text();
        tabs
    }

    pub fn toast(&self) -> ToasterStyle {
        let mut style = ToasterStyle::from_theme(&self.controls);
        style.border_style = if self.rounded {
            BorderStyle::Rounded
        } else {
            BorderStyle::Single
        };
        style.success = self.success;
        style
    }
}
