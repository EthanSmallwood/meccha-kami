use std::{fs, io, path::Path};

use eframe::egui::{self, Color32, Context, Stroke, TextStyle, Theme, Visuals};

use crate::settings;

pub fn configure(ctx: &Context) {
    for theme in [Theme::Light, Theme::Dark] {
        let mut style = egui::Style {
            visuals: visuals(theme),
            ..Default::default()
        };
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.text_styles.get_mut(&TextStyle::Body).unwrap().size = 15.0;
        style.text_styles.get_mut(&TextStyle::Button).unwrap().size = 14.0;
        style.text_styles.get_mut(&TextStyle::Heading).unwrap().size = 26.0;
        style
            .text_styles
            .get_mut(&TextStyle::Monospace)
            .unwrap()
            .size = 13.5;
        ctx.set_style_of(theme, style);
    }

    let theme = settings::path("theme")
        .and_then(|path| read(&path))
        .unwrap_or(Theme::Dark);
    ctx.set_theme(theme);
}

struct Palette {
    page: u8,
    chrome: u8,
    source: u8,
    text: u8,
    muted: u8,
    border: u8,
    selection: u8,
    button: u8,
    hover: u8,
    link: Color32,
    warning: Color32,
}

fn visuals(theme: Theme) -> Visuals {
    let (mut visuals, palette) = match theme {
        Theme::Light => (
            Visuals::light(),
            Palette {
                page: 255,
                chrome: 241,
                source: 250,
                text: 29,
                muted: 99,
                border: 195,
                selection: 218,
                button: 232,
                hover: 222,
                link: Color32::from_rgb(31, 78, 135),
                warning: Color32::from_rgb(143, 68, 10),
            },
        ),
        Theme::Dark => (
            Visuals::dark(),
            Palette {
                page: 32,
                chrome: 41,
                source: 27,
                text: 229,
                muted: 164,
                border: 76,
                selection: 69,
                button: 53,
                hover: 65,
                link: Color32::from_rgb(173, 204, 238),
                warning: Color32::from_rgb(250, 192, 135),
            },
        ),
    };
    let gray = Color32::from_gray;
    visuals.panel_fill = gray(palette.page);
    visuals.window_fill = gray(palette.chrome);
    visuals.extreme_bg_color = gray(palette.source);
    visuals.faint_bg_color = gray(palette.chrome);
    visuals.code_bg_color = gray(palette.source);
    visuals.widgets.noninteractive.fg_stroke.color = gray(palette.text);
    visuals.weak_text_color = Some(gray(palette.muted));
    visuals.hyperlink_color = palette.link;
    visuals.warn_fg_color = palette.warning;
    visuals.selection.bg_fill = gray(palette.selection);
    visuals.selection.stroke = Stroke::new(1.0_f32, gray(palette.text));
    let border = Stroke::new(1.0_f32, gray(palette.border));
    visuals.widgets.noninteractive.bg_stroke = border;
    visuals.window_stroke = border;
    visuals.widgets.inactive.bg_fill = gray(palette.button);
    visuals.widgets.inactive.weak_bg_fill = gray(palette.button);
    visuals.widgets.hovered.bg_fill = gray(palette.hover);
    visuals.widgets.hovered.weak_bg_fill = gray(palette.hover);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, gray(palette.muted));
    visuals
}

fn read(path: &Path) -> Option<Theme> {
    match fs::read_to_string(path).ok()?.trim() {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    }
}

pub fn remember(theme: Theme) -> io::Result<()> {
    let path = settings::path("theme")
        .ok_or_else(|| io::Error::other("Local settings folder unavailable"))?;
    write(&path, theme)
}

fn write(path: &Path, theme: Theme) -> io::Result<()> {
    let value = match theme {
        Theme::Light => "light",
        Theme::Dark => "dark",
    };
    settings::write(path, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_preference_survives_a_switch_in_either_direction() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("Margin").join("theme");
        assert_eq!(read(&path), None);
        write(&path, Theme::Light)?;
        assert_eq!(read(&path), Some(Theme::Light));
        write(&path, Theme::Dark)?;
        assert_eq!(read(&path), Some(Theme::Dark));
        Ok(())
    }
}
