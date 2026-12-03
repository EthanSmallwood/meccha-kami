use std::ops::Range;

use eframe::egui::{
    self, Area, Color32, Frame, Order, Pos2, Rect, RichText, TextFormat, Ui,
    text::{CCursor, CCursorRange},
    text_edit::TextEditOutput,
};
use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};

use crate::preview::markdown_options;

const COLOURS: [(&str, u32); 5] = [
    ("Red", 0xB94455),
    ("Orange", 0xA15A26),
    ("Green", 0x327A50),
    ("Blue", 0x3976BA),
    ("Purple", 0x8660B4),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Underline,
    Highlight,
    Colour(u32),
}

impl Format {
    fn tags(self) -> (String, &'static str) {
        match self {
            Self::Underline => ("<u>".to_owned(), "</u>"),
            Self::Highlight => ("<mark>".to_owned(), "</mark>"),
            Self::Colour(rgb) => (format!("<span style=\"color:#{rgb:06X}\">"), "</span>"),
        }
    }

    fn same_kind(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

pub fn selection_menu(ui: &Ui, output: &mut TextEditOutput, text: &mut String) -> bool {
    let ctx = ui.ctx();
    let id = output.response.id.with("selection-formatting");
    let palette_id = id.with("palette");
    let mut palette_open = ctx
        .data(|data| data.get_temp::<bool>(palette_id))
        .unwrap_or(false);
    let last_menu = ctx.data(|data| data.get_temp::<(Rect, CCursorRange)>(id));
    let over_menu = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| last_menu.is_some_and(|(bounds, _)| bounds.contains(pos)));
    let range = if over_menu && !output.response.has_focus() {
        last_menu.map(|(_, selection)| selection)
    } else {
        output.cursor_range
    };
    let Some(range) = range.filter(|range| !range.is_empty()) else {
        ctx.data_mut(|data| {
            data.remove::<(Rect, CCursorRange)>(id);
            data.remove::<bool>(palette_id);
        });
        return false;
    };
    if !ui.is_enabled()
        || !(output.response.has_focus() || over_menu)
        || ctx.input(|input| input.pointer.primary_down() && !over_menu)
    {
        return false;
    }
    let [first, last] = range.sorted_cursors();
    let start = output
        .galley
        .pos_from_cursor(first)
        .translate(output.galley_pos.to_vec2());
    let end = output
        .galley
        .pos_from_cursor(last)
        .translate(output.galley_pos.to_vec2());
    let viewport = output.text_clip_rect;
    if !viewport.intersects(start.union(end).expand(1.0)) {
        return false;
    }
    let x = start.left().clamp(
        viewport.left(),
        (viewport.right() - 222.0).max(viewport.left()),
    );
    let y = if start.top() - viewport.top() >= 37.0 {
        start.top() - 37.0
    } else {
        end.bottom() + 5.0
    };
    let response = Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(Pos2::new(x, y.max(viewport.top())))
        .movable(false)
        .show(ctx, |ui| {
            Frame::popup(ui.style())
                .show(ui, |ui| {
                    let mut action = None;
                    ui.horizontal(|ui| {
                        if ui.button("Underline").clicked() {
                            action = Some(Format::Underline);
                        }
                        if ui.button("Highlight").clicked() {
                            action = Some(Format::Highlight);
                        }
                        if ui.button("Colour").clicked() {
                            palette_open = !palette_open;
                        }
                    });
                    if palette_open {
                        ui.horizontal(|ui| {
                            for (label, rgb) in COLOURS {
                                if ui
                                    .button(RichText::new(label).color(rgb_colour(rgb)))
                                    .clicked()
                                {
                                    action = Some(Format::Colour(rgb));
                                    palette_open = false;
                                }
                            }
                        });
                    }
                    action
                })
                .inner
        });
    ctx.data_mut(|data| {
        data.insert_temp(id, (response.response.rect, range));
        data.insert_temp(palette_id, palette_open);
    });
    let Some(action) = response.inner else {
        return false;
    };
    let before = text.clone();
    if let Some(selection) = apply(text, range.as_sorted_char_range(), action) {
        let after = CCursorRange::two(CCursor::new(selection.start), CCursor::new(selection.end));
        let mut undoer = output.state.undoer();
        undoer.add_undo(&(range, before));
        undoer.add_undo(&(after, text.clone()));
        output.state.set_undoer(undoer);
        output.state.cursor.set_char_range(Some(after));
        output.state.clone().store(ctx, output.response.id);
        output.response.request_focus();
        return true;
    }
    false
}

fn apply(text: &mut String, selection: Range<usize>, format: Format) -> Option<Range<usize>> {
    let byte_at = |index| {
        text.char_indices()
            .nth(index)
            .map_or(text.len(), |(byte, _)| byte)
    };
    let start = byte_at(selection.start);
    let end = byte_at(selection.end);
    if start >= end || text[start..end].trim().is_empty() {
        return None;
    }

    // Re-select the contents after inserting tags so formatting can be combined or toggled.
    let (opening, closing) = format.tags();
    let existing = text[..start].rfind('<').and_then(|tag_start| {
        if let Some(TagStyle::Open(previous)) = parse_tag(&text[tag_start..start]) {
            if previous.same_kind(format) && text[end..].starts_with(closing) {
                return Some((tag_start, previous));
            }
        }
        None
    });
    let contents = text[start..end].to_owned();
    let (range, replacement, prefix) = match existing {
        Some((before, previous)) if previous == format => {
            (before..end + closing.len(), contents, 0)
        }
        Some((before, _)) => (
            before..end + closing.len(),
            format!("{opening}{contents}{closing}"),
            opening.len(),
        ),
        None => (
            start..end,
            format!("{opening}{contents}{closing}"),
            opening.len(),
        ),
    };
    let position = text[..range.start].chars().count() + prefix;
    let count = selection.len();
    text.replace_range(range, &replacement);
    Some(position..position + count)
}

#[derive(Clone, Copy)]
pub enum TagStyle {
    Open(Format),
    Close(Format),
}

pub fn parse_tag(tag: &str) -> Option<TagStyle> {
    Some(match tag {
        "<u>" => TagStyle::Open(Format::Underline),
        "</u>" => TagStyle::Close(Format::Underline),
        "<mark>" => TagStyle::Open(Format::Highlight),
        "</mark>" => TagStyle::Close(Format::Highlight),
        "</span>" => TagStyle::Close(Format::Colour(0)),
        _ => {
            let hex = tag
                .strip_prefix("<span style=\"color:#")?
                .strip_suffix("\">")?;
            if hex.len() != 6 {
                return None;
            }
            let rgb = u32::from_str_radix(hex, 16).ok()?;
            TagStyle::Open(Format::Colour(rgb))
        }
    })
}

#[derive(Clone, Copy, Default)]
pub struct Styles {
    underline: bool,
    highlight: bool,
    colour: Option<u32>,
}

impl Styles {
    fn from_active(active: &[Format]) -> Self {
        let mut styles = Self::default();
        for style in active {
            match style {
                Format::Underline => styles.underline = true,
                Format::Highlight => styles.highlight = true,
                Format::Colour(rgb) => styles.colour = Some(*rgb),
            }
        }
        styles
    }

    pub fn apply_to(self, format: &mut TextFormat) {
        if self.highlight {
            format.background = Color32::from_rgb(248, 219, 111);
            format.color = Color32::from_gray(27);
        }
        if let Some(rgb) = self.colour {
            format.color = rgb_colour(rgb);
        }
        if self.underline {
            format.underline = egui::Stroke::new(1.0_f32, format.color);
        }
    }

    fn text(self, text: &str, ui: &Ui) -> RichText {
        let mut format = TextFormat::simple(
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().text_color(),
        );
        self.apply_to(&mut format);
        let mut rich = RichText::new(text).color(format.color);
        if self.highlight {
            rich = rich.background_color(format.background);
        }
        if self.underline {
            rich = rich.underline();
        }
        rich
    }
}

#[derive(Default)]
pub struct InlineStyles(Vec<Format>);

impl InlineStyles {
    pub fn handle(&mut self, tag: TagStyle) {
        match tag {
            TagStyle::Open(format) => self.0.push(format),
            TagStyle::Close(format) => {
                if let Some(index) = self.0.iter().rposition(|open| open.same_kind(format)) {
                    self.0.remove(index);
                }
            }
        }
    }

    pub fn current(&self) -> Styles {
        Styles::from_active(&self.0)
    }
}

#[derive(Clone, Copy, Default)]
struct MarkdownStyle {
    heading: Option<HeadingLevel>,
    strong: usize,
    emphasis: usize,
    strikethrough: usize,
}

impl MarkdownStyle {
    fn apply(self, mut text: RichText, code: bool) -> RichText {
        if let Some(level) = self.heading {
            text = match level {
                HeadingLevel::H1 => text.heading(),
                HeadingLevel::H2 => text.size(24.0),
                HeadingLevel::H3 => text.size(22.0),
                HeadingLevel::H4 => text.size(20.0),
                HeadingLevel::H5 => text.size(18.0),
                HeadingLevel::H6 => text.size(16.0),
            };
        }
        if self.strong > 0 || self.heading.is_some() {
            text = text.strong();
        }
        if self.emphasis > 0 {
            text = text.italics();
        }
        if self.strikethrough > 0 {
            text = text.strikethrough();
        }
        if code {
            text = text.monospace();
        }
        text
    }
}

fn rgb_colour(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

// The Markdown viewer provides an inline widget hook through its math callback.
// Only generated placeholders are interpreted. The source keeps ordinary HTML tags.
pub fn preview_text(markdown: &str) -> Option<(String, impl Fn(&mut Ui, &str, bool) + use<>)> {
    if !markdown.contains("<u>")
        && !markdown.contains("<mark>")
        && !markdown.contains("<span style=\"color:#")
    {
        return None;
    }
    let mut prefix = "MarginInline".to_owned();
    while markdown.contains(&prefix) {
        prefix.push('X');
    }
    let mut edits = Vec::new();
    let mut spans = Vec::new();
    let mut styles = InlineStyles::default();
    let mut linked = 0usize;
    let mut markdown_style = MarkdownStyle::default();
    for (event, range) in Parser::new_ext(markdown, markdown_options()).into_offset_iter() {
        match event {
            Event::InlineHtml(tag) => {
                if let Some(style) = parse_tag(&tag) {
                    styles.handle(style);
                    edits.push((range, String::new()));
                }
            }
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => linked += 1,
            Event::End(TagEnd::Link | TagEnd::Image) => linked = linked.saturating_sub(1),
            Event::Start(Tag::Heading { level, .. }) => markdown_style.heading = Some(level),
            Event::End(TagEnd::Heading(_)) => markdown_style.heading = None,
            Event::Start(Tag::Strong) => markdown_style.strong += 1,
            Event::End(TagEnd::Strong) => markdown_style.strong -= 1,
            Event::Start(Tag::Emphasis) => markdown_style.emphasis += 1,
            Event::End(TagEnd::Emphasis) => markdown_style.emphasis -= 1,
            Event::Start(Tag::Strikethrough) => markdown_style.strikethrough += 1,
            Event::End(TagEnd::Strikethrough) => markdown_style.strikethrough -= 1,
            Event::Text(text) | Event::Code(text)
                if linked == 0 && !styles.0.is_empty() && !text.trim().is_empty() =>
            {
                let code = markdown[range.clone()].starts_with('`');
                edits.push((range, format!("${prefix}{}$", spans.len())));
                spans.push((text.into_string(), styles.current(), markdown_style, code));
            }
            _ => {}
        }
    }
    let mut formatted = markdown.to_owned();
    for (range, value) in edits.into_iter().rev() {
        formatted.replace_range(range, &value);
    }
    Some((formatted, move |ui: &mut Ui, text: &str, inline: bool| {
        let span = text
            .strip_prefix(&prefix)
            .and_then(|index| index.parse::<usize>().ok())
            .and_then(|index| spans.get(index));
        if let Some((text, styles, markdown, code)) = span {
            ui.add(egui::Label::new(markdown.apply(styles.text(text, ui), *code)).wrap());
        } else {
            let delimiter = if inline { "$" } else { "$$" };
            ui.label(format!("{delimiter}{text}{delimiter}"));
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applying_and_toggling_keeps_utf8_text_selected() {
        let mut text = "Read 25 °C now".to_owned();
        let selected = apply(&mut text, 5..10, Format::Underline).unwrap();
        assert_eq!(text, "Read <u>25 °C</u> now");
        let selected = apply(&mut text, selected, Format::Underline).unwrap();
        assert_eq!(text, "Read 25 °C now");
        assert_eq!(selected, 5..10);
    }

    #[test]
    fn preview_preserves_code_and_turns_nested_tags_into_inline_widgets() {
        let original = "A <u><mark>sample</mark></u> with `<u>code</u>`.";
        let (rendered, _) = preview_text(original).unwrap();
        assert!(rendered.contains("$MarginInline0$"));
        assert!(rendered.contains("`<u>code</u>`"));
        assert!(!rendered.contains("<mark>"));
    }
}
