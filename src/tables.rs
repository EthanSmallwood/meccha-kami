use std::ops::Range;

use eframe::egui::{
    self, Align, OpenUrl, Pos2, Rect, ScrollArea, Sense, Stroke, TextFormat, TextStyle, Ui, Vec2,
    text::{Galley, LayoutJob},
};
use pulldown_cmark::{Alignment, Event, Parser, Tag, TagEnd};

use crate::{
    formatting::{self, InlineStyles},
    preview::markdown_options,
    preview_edit::{self, PreviewActions},
};

const CELL_PAD_X: f32 = 9.0;
const CELL_PAD_Y: f32 = 5.0;
const MIN_COLUMN_WIDTH: f32 = 76.0;

pub struct Table {
    pub span: Range<usize>,
    columns: Vec<Alignment>,
    rows: Vec<Vec<Cell>>,
}

struct Cell {
    span: Option<Range<usize>>,
    events: Vec<Event<'static>>,
}

pub fn parse(markdown: &str) -> (Vec<Table>, String) {
    let parser = Parser::new_ext(markdown, markdown_options());
    let definitions = parser
        .reference_definitions()
        .iter()
        .map(|(_, definition)| &markdown[definition.span.clone()])
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut tables = Vec::new();
    let mut table = None;
    let mut is_supported = true;
    let mut depth = 0;

    for (event, span) in parser.into_offset_iter() {
        match &event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            _ => {}
        }

        match event {
            Event::Start(Tag::Table(columns)) if depth == 1 => {
                table = Some(Table {
                    span,
                    columns,
                    rows: Vec::new(),
                });
                is_supported = true;
            }
            Event::End(TagEnd::Table) if depth == 0 => {
                if let Some(table) = table.take().filter(|_| is_supported) {
                    tables.push(table);
                }
            }
            event => {
                let Some(table) = table.as_mut() else {
                    continue;
                };
                match event {
                    Event::Start(Tag::TableHead | Tag::TableRow) => table.rows.push(Vec::new()),
                    Event::Start(Tag::TableCell) => {
                        if let Some(row) = table.rows.last_mut() {
                            // GFM pads short rows with synthetic cells that have no source delimiter.
                            let span = (!span.is_empty()
                                || span
                                    .start
                                    .checked_sub(1)
                                    .and_then(|offset| markdown.as_bytes().get(offset))
                                    == Some(&b'|'))
                            .then_some(span);
                            row.push(Cell {
                                span,
                                events: Vec::new(),
                            });
                        }
                    }
                    Event::Text(_)
                    | Event::Code(_)
                    | Event::SoftBreak
                    | Event::HardBreak
                    | Event::Start(
                        Tag::Strong | Tag::Emphasis | Tag::Strikethrough | Tag::Link { .. },
                    )
                    | Event::End(
                        TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough | TagEnd::Link,
                    ) => {
                        if let Some(cell) = table.rows.last_mut().and_then(|row| row.last_mut()) {
                            cell.events.push(event.into_static());
                        }
                    }
                    Event::InlineHtml(ref tag) if formatting::parse_tag(tag).is_some() => {
                        if let Some(cell) = table.rows.last_mut().and_then(|row| row.last_mut()) {
                            cell.events.push(event.into_static());
                        }
                    }
                    Event::End(TagEnd::TableHead | TagEnd::TableRow | TagEnd::TableCell) => {}
                    // Rich-media cells keep the standard renderer and its image handling.
                    _ => is_supported = false,
                }
            }
        }
    }
    (tables, definitions)
}

impl Table {
    pub fn columns(&self) -> usize {
        self.columns.len()
    }

    pub fn rows(&self) -> usize {
        self.rows.len()
    }

    pub fn show(
        &self,
        ui: &mut Ui,
        available: f32,
        actions: Option<&PreviewActions>,
    ) -> Option<Range<usize>> {
        let mut requested = None;
        self.show_cells(ui, available, true, |ui, rect, index, column| {
            if let Some(actions) = actions
                && let Some(label) = &actions.table_cell
                && let Some(span) = self.rows[index]
                    .get(column)
                    .and_then(|cell| cell.span.as_ref())
            {
                let id = ui.make_persistent_id(("edit-cell", self.span.start, index, column));
                let response = ui.interact(rect, id, Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
                });
                if preview_edit::activate(ui, &response, label, actions) {
                    requested = Some(span.clone());
                }
            }
        });
        requested
    }

    pub fn show_cells(
        &self,
        ui: &mut Ui,
        available: f32,
        follow_links: bool,
        mut interact: impl FnMut(&mut Ui, Rect, usize, usize),
    ) {
        let rows: Vec<Vec<CellLayout>> = self
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                row.iter()
                    .map(|cell| CellLayout::new(ui, &cell.events, index == 0))
                    .collect()
            })
            .collect();
        let mut natural_widths = vec![MIN_COLUMN_WIDTH; self.columns.len()];
        for row in &rows {
            for (cell, width) in row.iter().zip(&mut natural_widths) {
                let galley = ui.fonts_mut(|fonts| fonts.layout_job(cell.job.clone()));
                *width = width.max((galley.size().x + 2.0 * CELL_PAD_X).min(420.0));
            }
        }
        let widths = fit_columns(&natural_widths, available);
        let total: f32 = widths.iter().sum();
        if total > available + 0.5 {
            ScrollArea::horizontal()
                .id_salt(("table-scroll", self.span.start))
                .max_width(available)
                .auto_shrink([true, true])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .show(ui, |ui| {
                    self.draw(ui, rows, &widths, follow_links, &mut interact)
                });
        } else {
            self.draw(ui, rows, &widths, follow_links, &mut interact);
        }
    }

    fn draw(
        &self,
        ui: &mut Ui,
        rows: Vec<Vec<CellLayout>>,
        widths: &[f32],
        follow_links: bool,
        interact: &mut impl FnMut(&mut Ui, Rect, usize, usize),
    ) {
        let total = widths.iter().sum();
        let border = ui.visuals().window_stroke;
        let top = ui.next_widget_position();
        let text = ui.visuals().text_color();
        let header_fill = ui.visuals().widgets.inactive.bg_fill;
        let stripe = ui.visuals().faint_bg_color;

        for (index, row) in rows.into_iter().enumerate() {
            let row_height = ui.text_style_height(&TextStyle::Body);
            let mut height = row_height;
            let cells: Vec<_> = row
                .into_iter()
                .zip(widths)
                .zip(&self.columns)
                .map(|((mut cell, width), alignment)| {
                    cell.job.wrap.max_width = width - 2.0 * CELL_PAD_X;
                    cell.job.halign = horizontal_alignment(*alignment);
                    let galley = ui.fonts_mut(|fonts| fonts.layout_job(cell.job));
                    height = height.max(galley.size().y);
                    (galley, cell.links)
                })
                .collect();

            let (row, _) =
                ui.allocate_exact_size(Vec2::new(total, height + 2.0 * CELL_PAD_Y), Sense::hover());
            if index == 0 {
                ui.painter().rect_filled(row, 0.0, header_fill);
            } else if index % 2 == 0 {
                ui.painter().rect_filled(row, 0.0, stripe);
            }
            let weight: f32 = if index == 0 { 1.5 } else { 1.0 };
            ui.painter().hline(
                row.x_range(),
                row.bottom(),
                Stroke::new(weight, border.color),
            );
            let mut left = row.left();
            for (column, (width, alignment)) in widths.iter().zip(&self.columns).enumerate() {
                let right = left + width;
                ui.painter().vline(left, row.y_range(), border);
                let rect =
                    Rect::from_min_max(Pos2::new(left, row.top()), Pos2::new(right, row.bottom()));
                if follow_links {
                    interact(ui, rect, index, column);
                }
                if let Some((galley, links)) = cells.get(column) {
                    let x = match horizontal_alignment(*alignment) {
                        Align::Min => left + CELL_PAD_X,
                        Align::Center => (left + right) / 2.0,
                        Align::Max => right - CELL_PAD_X,
                    };
                    let position = Pos2::new(x, row.top() + CELL_PAD_Y);
                    ui.painter().galley(position, galley.clone(), text);
                    if follow_links {
                        show_links(ui, self.span.start, index, column, position, galley, links);
                    }
                }
                if !follow_links {
                    interact(ui, rect, index, column);
                }
                left = right;
            }
            ui.painter().vline(row.right(), row.y_range(), border);
            if index == 0 {
                ui.painter().hline(row.x_range(), top.y, border);
            }
        }
    }
}

fn fit_columns(natural: &[f32], available: f32) -> Vec<f32> {
    let minimum = MIN_COLUMN_WIDTH * natural.len() as f32;
    let desired: f32 = natural.iter().sum();
    if desired <= available {
        return natural.to_vec();
    }
    let fraction = (available - minimum).max(0.0) / (desired - minimum).max(1.0);
    natural
        .iter()
        .map(|width| MIN_COLUMN_WIDTH + (width - MIN_COLUMN_WIDTH) * fraction)
        .collect()
}

fn horizontal_alignment(alignment: Alignment) -> Align {
    match alignment {
        Alignment::None | Alignment::Left => Align::LEFT,
        Alignment::Center => Align::Center,
        Alignment::Right => Align::RIGHT,
    }
}

struct CellLayout<'a> {
    job: LayoutJob,
    links: Vec<(Range<usize>, &'a str)>,
}

impl<'a> CellLayout<'a> {
    fn new(ui: &Ui, events: &'a [Event<'static>], header: bool) -> Self {
        let visuals = ui.visuals();
        let mut font = TextStyle::Body.resolve(ui.style());
        if header {
            font.size += 0.5;
        }
        let base_colour = if header {
            visuals.strong_text_color()
        } else {
            visuals.text_color()
        };
        let mut job = LayoutJob::default();
        let mut links = Vec::new();
        let mut characters = 0;
        let mut link = None;
        let mut styles = InlineStyles::default();
        let mut strong = 0;
        let mut emphasis = 0;
        let mut strikethrough = 0;
        for event in events {
            let (text, code) = match event {
                Event::InlineHtml(tag) => {
                    if let Some(tag) = formatting::parse_tag(tag) {
                        styles.handle(tag);
                    }
                    continue;
                }
                Event::Text(text) => (text.as_ref(), false),
                Event::Code(text) => (text.as_ref(), true),
                Event::SoftBreak | Event::HardBreak => ("\n", false),
                Event::Start(Tag::Strong) => {
                    strong += 1;
                    continue;
                }
                Event::End(TagEnd::Strong) => {
                    strong -= 1;
                    continue;
                }
                Event::Start(Tag::Emphasis) => {
                    emphasis += 1;
                    continue;
                }
                Event::End(TagEnd::Emphasis) => {
                    emphasis -= 1;
                    continue;
                }
                Event::Start(Tag::Strikethrough) => {
                    strikethrough += 1;
                    continue;
                }
                Event::End(TagEnd::Strikethrough) => {
                    strikethrough -= 1;
                    continue;
                }
                Event::Start(Tag::Link { dest_url, .. }) => {
                    link = Some((characters, dest_url.as_ref()));
                    continue;
                }
                Event::End(TagEnd::Link) => {
                    if let Some((start, url)) = link.take() {
                        links.push((start..characters, url));
                    }
                    continue;
                }
                _ => continue,
            };
            let mut format = TextFormat::simple(font.clone(), base_colour);
            if strong > 0 {
                format.color = visuals.strong_text_color();
                format.extra_letter_spacing = 0.22;
            }
            format.italics = emphasis > 0;
            if code {
                format.font_id = TextStyle::Monospace.resolve(ui.style());
                format.background = visuals.code_bg_color;
            }
            if link.is_some() {
                format.color = visuals.hyperlink_color;
                format.underline = Stroke::new(1.0_f32, format.color);
            }
            if strikethrough > 0 {
                format.strikethrough = Stroke::new(1.0_f32, format.color);
            }
            styles.current().apply_to(&mut format);
            job.append(text, 0.0, format);
            characters += text.chars().count();
        }
        Self { job, links }
    }
}

fn show_links(
    ui: &Ui,
    table: usize,
    row: usize,
    column: usize,
    position: Pos2,
    galley: &Galley,
    links: &[(Range<usize>, &str)],
) {
    if links.is_empty() {
        return;
    }
    let mut offset = 0;
    for (line, text_row) in galley.rows.iter().enumerate() {
        let end = offset + text_row.char_count_excluding_newline();
        for (index, (range, url)) in links.iter().enumerate() {
            let start = range.start.max(offset);
            let stop = range.end.min(end);
            if start >= stop {
                continue;
            }
            let origin = position + text_row.pos.to_vec2();
            let rect = Rect::from_min_max(
                origin + Vec2::new(text_row.x_offset(start - offset), 0.0),
                origin + Vec2::new(text_row.x_offset(stop - offset), text_row.height()),
            );
            let id = ui.make_persistent_id(("table-link", table, row, column, line, index));
            let response = ui.interact(rect, id, Sense::click());
            let label: String = galley
                .job
                .text
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect();
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Link, ui.is_enabled(), &label)
            });
            let response = response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(*url);
            if response.clicked() {
                ui.ctx().open_url(OpenUrl::same_tab(*url));
            } else if response.middle_clicked() {
                ui.ctx().open_url(OpenUrl::new_tab(*url));
            }
        }
        offset += text_row.char_count_including_newline();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_alignment_and_gfm_cells_without_splitting_escaped_pipes() {
        let document = "## Header\n\n| Name | Reading |\n| :--- | ---: |\n| [A\\|B][ref] | `−25 °C` |\n\n[ref]: Timings\n";
        let (tables, definitions) = parse(document);
        assert_eq!(tables.len(), 1);
        let table = &tables[0];
        assert_eq!(table.columns, [Alignment::Left, Alignment::Right]);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[1].len(), 2);
        assert!(table.rows[1][0].events.iter().any(|event| matches!(event, Event::Start(Tag::Link { dest_url, .. }) if dest_url.as_ref() == "Timings")));
        let label = table.rows[1][0]
            .events
            .iter()
            .filter_map(|event| match event {
                Event::Text(text) => Some(text.as_ref()),
                _ => None,
            })
            .collect::<String>();
        assert_eq!(label, "A|B");
        assert!(definitions.contains("[ref]: Timings"));
        assert!(document[table.span.clone()].starts_with("| Name"));
    }

    #[test]
    fn padding_a_short_row_does_not_expose_the_next_row_as_an_editable_cell() {
        let (tables, _) = parse("| A | B |\n| - | - |\n| short |\n| next | row |\n");
        assert!(tables[0].rows[1][1].span.is_none());
        assert!(tables[0].rows[2][0].span.is_some());
    }

    #[test]
    fn columns_wrap_on_narrow_panes_without_becoming_unreadably_small() {
        let natural = [120.0, 360.0, 170.0];
        let fit = fit_columns(&natural, 400.0);
        assert!((fit.iter().sum::<f32>() - 400.0).abs() < 0.01);
        assert!(fit[1] > fit[2] && fit[2] > fit[0]);
        assert_eq!(fit_columns(&natural, 185.0), [76.0; 3]);
    }
}
