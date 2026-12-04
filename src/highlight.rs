use std::sync::Arc;

use eframe::egui::{
    Color32, TextBuffer, TextFormat, TextStyle, Ui,
    text::{Galley, LayoutJob},
};
use pulldown_cmark::{Event, Parser, Tag};
use serde::Deserialize;

use crate::preview::markdown_options;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Syntax {
    #[default]
    Text,
    Heading,
    Emphasis,
    Link,
    Code,
    Marker,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    heading: Option<Tint>,
    emphasis: Option<Tint>,
    link: Option<Tint>,
    code: Option<Tint>,
    marker: Option<Tint>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Tint {
    Link,
    Muted,
    Rgb { light: [u8; 3], dark: [u8; 3] },
}

pub fn layout(ui: &Ui, buffer: &dyn TextBuffer, wrap_width: f32, palette: &Palette) -> Arc<Galley> {
    let mut job = layout_job(ui, buffer.as_str(), palette);
    job.wrap.max_width = wrap_width;
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

fn layout_job(ui: &Ui, text: &str, palette: &Palette) -> LayoutJob {
    let mut job = LayoutJob::default();
    let font = TextStyle::Monospace.resolve(ui.style());
    let styles = syntax_styles(text);
    let mut start = 0;
    for run in styles.chunk_by(|first, second| first == second) {
        let end = start + run.len();
        job.append(
            &text[start..end],
            0.0,
            TextFormat::simple(font.clone(), palette.colour(run[0], ui)),
        );
        start = end;
    }
    if text.is_empty() {
        job.append("", 0.0, TextFormat::simple(font, ui.visuals().text_color()));
    }
    job
}

fn syntax_styles(text: &str) -> Vec<Syntax> {
    let mut styles = vec![Syntax::Text; text.len()];
    // Pulldown-cmark supplies byte ranges into the original UTF-8 source. Outer
    // spans are visited first, so a link or code span can keep its own colour inside a heading.
    for (event, mut range) in Parser::new_ext(text, markdown_options()).into_offset_iter() {
        let style = match event {
            Event::Start(Tag::Heading { .. }) => Syntax::Heading,
            Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough) => Syntax::Emphasis,
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => Syntax::Link,
            Event::Start(Tag::CodeBlock(_)) | Event::Code(_) => Syntax::Code,
            Event::Start(Tag::BlockQuote(_) | Tag::Table(_))
            | Event::Rule
            | Event::TaskListMarker(_) => Syntax::Marker,
            Event::Start(Tag::TableCell) => Syntax::Text,
            Event::Start(Tag::Item) => {
                if let Some(marker) = text[range.clone()].split_ascii_whitespace().next() {
                    let offset =
                        text[range.clone()].len() - text[range.clone()].trim_ascii_start().len();
                    range.start += offset;
                    range.end = range.start + marker.len();
                }
                Syntax::Marker
            }
            _ => continue,
        };
        styles[range].fill(style);
    }
    styles
}

impl Palette {
    fn colour(&self, syntax: Syntax, ui: &Ui) -> Color32 {
        let visuals = ui.visuals();
        let tint = match syntax {
            Syntax::Text => None,
            Syntax::Heading => self.heading.as_ref(),
            Syntax::Emphasis => self.emphasis.as_ref(),
            Syntax::Link => self.link.as_ref(),
            Syntax::Code => self.code.as_ref(),
            Syntax::Marker => self.marker.as_ref(),
        };
        match tint {
            None => visuals.text_color(),
            Some(Tint::Muted) => visuals.weak_text_color(),
            Some(Tint::Link) => visuals.hyperlink_color,
            Some(Tint::Rgb { light, dark }) => {
                let [r, g, b] = if visuals.dark_mode { dark } else { light };
                Color32::from_rgb(*r, *g, *b)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_and_nested_markdown_keep_their_source_ranges() {
        let text = "# Température `5 kΩ`\r\n\r\n- **Chauffage** [Schéma](Diagram)\r\n\r\n```mermaid\r\n# code\r\n```\r\n";
        let styles = syntax_styles(text);
        let assert_style = |fragment: &str, expected| {
            let start = text.find(fragment).unwrap();
            assert!(
                styles[start..start + fragment.len()]
                    .iter()
                    .all(|style| *style == expected),
                "{fragment}"
            );
        };
        assert_style("# Température", Syntax::Heading);
        assert_style("`5 kΩ`", Syntax::Code);
        assert_style("-", Syntax::Marker);
        assert_style("**Chauffage**", Syntax::Emphasis);
        assert_style("[Schéma](Diagram)", Syntax::Link);
        assert_style("# code", Syntax::Code);
        let mut index = 0;
        for run in styles.chunk_by(|first, second| first == second) {
            index += run.len();
            assert!(text.is_char_boundary(index));
        }
    }
}
