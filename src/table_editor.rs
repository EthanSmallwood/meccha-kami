use std::ops::Range;

use eframe::egui::{
    self, Color32, Id, Rect, RichText, Sense, TextEdit, Ui, UiBuilder,
    text::{CCursor, CCursorRange},
};

use crate::{
    edit_history, formatting,
    highlight::{self, Palette},
    preview_edit::{Patch, escape_cell},
    tables::{self, Table},
};

#[derive(Default)]
pub struct TableEditor {
    document: Option<Id>,
    source: String,
    tables: Vec<(Table, Grid)>,
    selection: Option<(usize, Selection)>,
    editing: Option<CellEdit>,
}

#[derive(Clone, Copy)]
enum Selection {
    Cell(usize, usize),
    Row(usize),
    Column(usize),
}

impl Selection {
    fn contains(self, row: usize, column: usize) -> bool {
        match self {
            Self::Cell(r, c) => r == row && c == column,
            Self::Row(r) => r == row,
            Self::Column(c) => c == column,
        }
    }
}

struct CellEdit {
    table: usize,
    row: usize,
    column: usize,
    text: String,
    expected: String,
    focus: bool,
}

#[derive(Clone)]
struct Grid {
    rows: Vec<Vec<Range<usize>>>,
    alignment: Vec<Range<usize>>,
    columns: usize,
}

#[derive(Clone, Copy)]
enum Action {
    InsertRow(usize),
    DeleteRow(usize),
    InsertColumn(usize),
    DeleteColumn(usize),
    Clear(Selection),
    DeleteTable,
}

impl TableEditor {
    pub fn reset_interaction(&mut self) {
        self.selection = None;
        self.editing = None;
    }

    fn refresh(&mut self, editor: Id, text: &str) {
        if self.document == Some(editor) && self.source == text {
            return;
        }
        if self.document != Some(editor) {
            self.reset_interaction();
            self.document = Some(editor);
        }
        self.source.clear();
        self.source.push_str(text);
        self.tables = tables::parse(text)
            .0
            .into_iter()
            .filter_map(|table| {
                let grid = Grid::parse(&text[table.span.clone()], table.columns(), table.rows())?;
                Some((table, grid))
            })
            .collect();
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        editor: Id,
        text: &mut String,
        palette: Option<&Palette>,
        raw: bool,
    ) -> bool {
        if raw {
            return raw_editor(ui, editor, text, palette, true)
                .response
                .changed();
        }
        self.refresh(editor, text);
        if self.tables.is_empty() {
            return raw_editor(ui, editor, text, palette, true)
                .response
                .changed();
        }

        if edit_history::shortcuts(ui.ctx(), editor, text) {
            self.reset_interaction();
            self.refresh(editor, text);
            return true;
        }

        let mut start = 0;
        let mut patch = None;
        let mut edit_cursor = None;
        for (index, (table, grid)) in self.tables.iter().enumerate() {
            if let Some((edit, cursor)) = fragment(
                ui,
                editor,
                editor.with(("text", index)),
                text,
                start..table.span.start,
                palette,
            ) {
                patch = Some(edit);
                edit_cursor = cursor;
            }
            let source = &text[table.span.clone()];
            if let Some(change) = show_grid(
                ui,
                editor.with(("grid", index)),
                index,
                table,
                grid,
                source,
                &mut self.selection,
                &mut self.editing,
            ) {
                patch = Some(change);
                edit_cursor = None;
            }
            ui.add_space(6.0);
            start = table.span.end;
        }
        if let Some((edit, cursor)) = fragment(
            ui,
            editor,
            editor.with("trailing text"),
            text,
            start..text.len(),
            palette,
        ) {
            patch = Some(edit);
            edit_cursor = cursor;
        }
        if let Some(patch) = patch {
            patch.apply_with_cursor(ui.ctx(), editor, text, edit_cursor);
            return true;
        }
        false
    }
}

fn raw_editor(
    ui: &mut Ui,
    id: Id,
    text: &mut String,
    palette: Option<&Palette>,
    full: bool,
) -> egui::text_edit::TextEditOutput {
    let size = ui.available_size();
    let mut edit = TextEdit::multiline(text)
        .code_editor()
        .margin(if full {
            egui::Margin::symmetric(14, 11)
        } else {
            egui::Margin::symmetric(14, 4)
        })
        .frame(false)
        .id(id)
        .desired_width(f32::INFINITY);
    edit = if full {
        edit.min_size(size)
    } else {
        edit.desired_rows(1)
    };
    let mut layouter = |ui: &Ui, buffer: &dyn egui::TextBuffer, width: f32| {
        highlight::layout(ui, buffer, width, palette.expect("editor palette"))
    };
    if palette.is_some() {
        edit = edit.layouter(&mut layouter);
    }
    let mut output = edit.show(ui);
    if formatting::selection_menu(ui, &mut output, text) {
        output.response.mark_changed();
    }
    output
}

fn fragment(
    ui: &mut Ui,
    editor: Id,
    id: Id,
    text: &str,
    span: Range<usize>,
    palette: Option<&Palette>,
) -> Option<(Patch, Option<CCursorRange>)> {
    let mut content = text[span.clone()].to_owned();
    let output = raw_editor(ui, id, &mut content, palette, false);
    if !output.response.changed() && !output.response.has_focus() {
        return None;
    }
    let start = text[..span.start].chars().count();
    let cursor = output.state.cursor.char_range().map(|range| {
        CCursorRange::two(
            CCursor::new(start + range.primary.index),
            CCursor::new(start + range.secondary.index),
        )
    });
    if output.response.changed() {
        Some((Patch::replace(span, content), cursor))
    } else {
        let mut state = TextEdit::load_state(ui.ctx(), editor).unwrap_or_default();
        state.cursor.set_char_range(cursor);
        TextEdit::store_state(ui.ctx(), editor, state);
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn show_grid(
    ui: &mut Ui,
    id: Id,
    index: usize,
    table: &Table,
    grid: &Grid,
    source: &str,
    selected: &mut Option<(usize, Selection)>,
    editing: &mut Option<CellEdit>,
) -> Option<Patch> {
    let mut patch = None;
    let mut action = None;
    let mut next_edit = None;
    let mut saw_editor = false;

    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(14, 0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            table.show_cells(ui, ui.available_width(), false, |ui, rect, row, column| {
                if selected.is_some_and(|(table, selection)| {
                    table == index && selection.contains(row, column)
                }) {
                    let color = ui.visuals().hyperlink_color;
                    ui.painter().rect_filled(
                        rect.shrink(1.0),
                        0.0,
                        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 48),
                    );
                }
                let raw = grid.cell(source, row, column);
                let cell_id = id.with((row, column));
                if let Some(edit) = editing.as_mut().filter(|edit| {
                    edit.table == index
                        && edit.row == row
                        && edit.column == column
                        && edit.expected == raw
                }) {
                    saw_editor = true;
                    let response = edit_cell(ui, rect, cell_id, edit);
                    if response.changed() {
                        let replacement =
                            escape_cell(&edit.text).trim_matches([' ', '\t']).to_owned();
                        if replacement != raw {
                            patch = Some(grid.set_cell(
                                source,
                                table.span.clone(),
                                row,
                                column,
                                &replacement,
                            ));
                            edit.expected = replacement;
                        }
                    }
                    if response.lost_focus()
                        || ui.input_mut(|input| {
                            input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                        })
                    {
                        *editing = None;
                    }
                    return;
                }

                let response = ui.interact(rect, cell_id, Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        ui.is_enabled(),
                        format!("Row {}, column {}. {}", row + 1, column + 1, raw),
                    )
                });
                if response.clicked()
                    || (response.secondary_clicked()
                        && !selected.is_some_and(|(table, selection)| {
                            table == index && selection.contains(row, column)
                        }))
                {
                    *selected = Some((index, Selection::Cell(row, column)));
                }
                let edit_with_keyboard =
                    response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                if response.double_clicked() || edit_with_keyboard {
                    next_edit = Some(CellEdit {
                        table: index,
                        row,
                        column,
                        text: raw.to_owned(),
                        expected: raw.to_owned(),
                        focus: true,
                    });
                }

                response.context_menu(|ui| {
                    if menu_button(ui, "Edit cell") {
                        next_edit = Some(CellEdit {
                            table: index,
                            row,
                            column,
                            text: raw.to_owned(),
                            expected: raw.to_owned(),
                            focus: true,
                        });
                    }
                    if menu_button(ui, "Select row") {
                        *selected = Some((index, Selection::Row(row)));
                    }
                    if menu_button(ui, "Select column") {
                        *selected = Some((index, Selection::Column(column)));
                    }
                    let current = selected
                        .filter(|(table, selection)| {
                            *table == index && selection.contains(row, column)
                        })
                        .map_or(Selection::Cell(row, column), |(_, selection)| selection);
                    if menu_button(ui, "Copy selection") {
                        ui.ctx().copy_text(grid.copy(source, current));
                    }
                    if menu_button(ui, "Clear selection") {
                        action = Some(Action::Clear(current));
                    }
                    ui.separator();
                    if ui
                        .add_enabled(row > 0, egui::Button::new("Insert row above"))
                        .clicked()
                    {
                        action = Some(Action::InsertRow(row));
                        ui.close();
                    }
                    if menu_button(ui, "Insert row below") {
                        action = Some(Action::InsertRow(row + 1));
                    }
                    if ui
                        .add_enabled(grid.rows.len() > 1, egui::Button::new("Delete row"))
                        .clicked()
                    {
                        action = Some(Action::DeleteRow(row));
                        ui.close();
                    }
                    ui.separator();
                    if menu_button(ui, "Insert column left") {
                        action = Some(Action::InsertColumn(column));
                    }
                    if menu_button(ui, "Insert column right") {
                        action = Some(Action::InsertColumn(column + 1));
                    }
                    if ui
                        .add_enabled(grid.columns > 1, egui::Button::new("Delete column"))
                        .clicked()
                    {
                        action = Some(Action::DeleteColumn(column));
                        ui.close();
                    }
                    ui.separator();
                    if menu_button(ui, "Delete table") {
                        action = Some(Action::DeleteTable);
                    }
                });
            });
        });

    if let Some(edit) = next_edit {
        *selected = Some((index, Selection::Cell(edit.row, edit.column)));
        *editing = Some(edit);
        ui.ctx().request_repaint();
    } else if !saw_editor && editing.as_ref().is_some_and(|edit| edit.table == index) {
        *editing = None;
    }
    if let Some(action) = action {
        *editing = None;
        *selected = None;
        patch = Some(Patch::replace(
            table.span.clone(),
            grid.apply(source, action),
        ));
    }
    patch
}

fn menu_button(ui: &mut Ui, title: &str) -> bool {
    let clicked = ui.button(title).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

fn edit_cell(ui: &mut Ui, rect: Rect, id: Id, edit: &mut CellEdit) -> egui::Response {
    let area = rect.shrink(1.0);
    ui.painter()
        .rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
    let mut child = ui.new_child(UiBuilder::new().max_rect(area));
    child.set_clip_rect(area.intersect(ui.clip_rect()));
    let response = child.add_sized(
        [
            area.width(),
            child.text_style_height(&egui::TextStyle::Body) + 4.0,
        ],
        TextEdit::singleline(&mut edit.text)
            .id(id.with("input"))
            .frame(false),
    );
    if std::mem::take(&mut edit.focus) {
        response.request_focus();
    }
    response.on_hover_text(RichText::new("Edit Markdown in this cell"))
}

impl Grid {
    fn parse(source: &str, columns: usize, row_count: usize) -> Option<Self> {
        let mut lines = source.split_inclusive('\n').scan(0, |start, line| {
            let cells = split_row(line, *start);
            *start += line.len();
            Some(cells)
        });
        let first = lines.next()?;
        let alignment = lines.next()?;
        let rows: Vec<_> = std::iter::once(first).chain(lines).collect();
        if alignment.len() != columns
            || rows.len() != row_count
            || rows.iter().any(|row| row.len() > columns)
        {
            return None;
        }
        Some(Self {
            rows,
            alignment,
            columns,
        })
    }

    fn cell<'a>(&self, source: &'a str, row: usize, column: usize) -> &'a str {
        self.rows[row]
            .get(column)
            .map_or("", |span| &source[span.clone()])
    }

    fn copy(&self, source: &str, selection: Selection) -> String {
        match selection {
            Selection::Cell(row, column) => self.cell(source, row, column).to_owned(),
            Selection::Row(row) => (0..self.columns)
                .map(|column| self.cell(source, row, column))
                .collect::<Vec<_>>()
                .join("\t"),
            Selection::Column(column) => (0..self.rows.len())
                .map(|row| self.cell(source, row, column))
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }

    fn set_cell(
        &self,
        source: &str,
        table: Range<usize>,
        row: usize,
        column: usize,
        value: &str,
    ) -> Patch {
        if let Some(span) = self.rows[row].get(column).filter(|span| {
            !span.is_empty()
                && !(value.ends_with('\\') && source.as_bytes().get(span.end) == Some(&b'|'))
        }) {
            return Patch::replace(
                table.start + span.start..table.start + span.end,
                value.to_owned(),
            );
        }
        let (mut rows, alignment) = self.values(source);
        rows[row][column] = value;
        Patch::replace(table, serialise(source, &rows, &alignment))
    }

    fn values<'a>(&self, source: &'a str) -> (Vec<Vec<&'a str>>, Vec<&'a str>) {
        let rows = (0..self.rows.len())
            .map(|row| {
                (0..self.columns)
                    .map(|column| self.cell(source, row, column))
                    .collect()
            })
            .collect();
        let alignment = self
            .alignment
            .iter()
            .map(|range| &source[range.clone()])
            .collect();
        (rows, alignment)
    }

    fn apply(&self, source: &str, action: Action) -> String {
        let (mut rows, mut alignment) = self.values(source);
        match action {
            Action::InsertRow(index) => rows.insert(index, vec![""; self.columns]),
            Action::DeleteRow(index) => {
                rows.remove(index);
            }
            Action::InsertColumn(index) => {
                alignment.insert(index, "---");
                for row in &mut rows {
                    row.insert(index, "");
                }
            }
            Action::DeleteColumn(index) => {
                alignment.remove(index);
                for row in &mut rows {
                    row.remove(index);
                }
            }
            Action::Clear(selection) => {
                for (index, row) in rows.iter_mut().enumerate() {
                    for (column, cell) in row.iter_mut().enumerate() {
                        if selection.contains(index, column) {
                            *cell = "";
                        }
                    }
                }
            }
            Action::DeleteTable => return String::new(),
        }
        serialise(source, &rows, &alignment)
    }
}

fn split_row(line: &str, offset: usize) -> Vec<Range<usize>> {
    let content = line.trim_matches([' ', '\t', '\r', '\n']);
    let base = offset + line.len() - line.trim_start_matches([' ', '\t', '\r', '\n']).len();
    if content.is_empty() {
        return vec![base..base];
    }
    let mut cells = Vec::new();
    let mut start = 0;
    let mut backslashes = 0;
    let mut last_delimiter = None;
    for (index, byte) in content.bytes().enumerate() {
        if byte == b'|' && backslashes % 2 == 0 {
            if index != 0 {
                cells.push(trimmed_span(content, base, start..index));
            }
            start = index + 1;
            last_delimiter = Some(index);
        }
        backslashes = if byte == b'\\' { backslashes + 1 } else { 0 };
    }
    if last_delimiter != Some(content.len() - 1) {
        cells.push(trimmed_span(content, base, start..content.len()));
    }
    cells
}

fn trimmed_span(line: &str, base: usize, range: Range<usize>) -> Range<usize> {
    let raw = &line[range.clone()];
    let start = range.start + raw.len() - raw.trim_start_matches([' ', '\t']).len();
    let end = range.start + raw.trim_end_matches([' ', '\t']).len();
    base + start..base + end.max(start)
}

fn serialise(previous: &str, rows: &[Vec<&str>], alignment: &[&str]) -> String {
    let newline = if previous.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut lines = Vec::with_capacity(rows.len() + 1);
    let line = |cells: &[&str]| format!("| {} |", cells.join(" | "));
    lines.push(line(&rows[0]));
    lines.push(line(alignment));
    lines.extend(rows[1..].iter().map(|row| line(row)));
    let mut table = lines.join(newline);
    if previous.ends_with('\n') {
        table.push_str(newline);
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Vec2};

    #[test]
    fn structural_edits_preserve_markdown_cells_and_alignment() {
        let source =
            "| A | B | C |\r\n| ---: | :---: | --- |\r\n| A\\|B | **Yes** | Ω |\r\n| short |\r\n";
        let table = &tables::parse(source).0[0];
        let grid = Grid::parse(source, table.columns(), table.rows()).unwrap();
        assert_eq!(grid.copy(source, Selection::Row(1)), "A\\|B\t**Yes**\tΩ");
        let deleted = grid.apply(source, Action::DeleteColumn(1));
        assert_eq!(
            deleted,
            "| A | C |\r\n| ---: | --- |\r\n| A\\|B | Ω |\r\n| short |  |\r\n"
        );
        assert_eq!(tables::parse(&deleted).0[0].columns(), 2);
        let inserted = grid.apply(source, Action::InsertRow(2));
        let new_table = &tables::parse(&inserted).0[0];
        assert_eq!(new_table.rows(), 4);
        let promoted = grid.apply(source, Action::DeleteRow(0));
        assert!(promoted.starts_with("| A\\|B | **Yes** | Ω |\r\n| ---:"));
        assert_eq!(tables::parse(&promoted).0[0].rows(), 2);
    }

    #[test]
    fn short_cells_can_be_filled_and_table_patches_undo_without_changing_prose() {
        let source = "Intro\n\n| A | B |\n| - | - |\n|短|\n\nAfter\n";
        let table = &tables::parse(source).0[0];
        let grid = Grid::parse(&source[table.span.clone()], 2, 2).unwrap();
        let context = Context::default();
        let id = Id::new("grid-undo");
        let mut document = source.to_owned();
        grid.set_cell(
            &source[table.span.clone()],
            table.span.clone(),
            1,
            1,
            &escape_cell("新|列"),
        )
        .apply(&context, id, &mut document);
        assert!(document.contains("| 短 | 新\\|列 |"));
        assert!(document.starts_with("Intro\n\n") && document.ends_with("\n\nAfter\n"));
        let state = TextEdit::load_state(&context, id).unwrap();
        let cursor = state.cursor.char_range().unwrap();
        assert_eq!(state.undoer().undo(&(cursor, document)).unwrap().1, source);
    }

    #[test]
    fn grid_context_menu_deletes_a_column_in_the_editor() {
        let context = Context::default();
        context.enable_accesskit();
        let editor = Id::new("table-menu-test");
        let mut grid = TableEditor::default();
        let mut source = "| Name | Value |\n| --- | ---: |\n| A | 100 |\n| B | 200 |\n".to_owned();
        let mut frame = |events| {
            context.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 700.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        grid.show(ui, editor, &mut source, None, false);
                    });
                },
            )
        };
        let click = |pos, button| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos,
                    button,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        frame(Vec::new());
        let target = context
            .read_response(editor.with(("grid", 0usize)).with((1usize, 1usize)))
            .unwrap()
            .rect
            .center();
        frame(click(target, PointerButton::Secondary));
        let menu = frame(Vec::new());
        let tree = menu.platform_output.accesskit_update.unwrap();
        let delete = tree
            .nodes
            .iter()
            .find_map(|(_, node)| {
                (node.label() == Some("Delete column"))
                    .then(|| node.bounds())
                    .flatten()
            })
            .expect("right-click shows Delete column");
        let position = Pos2::new(
            ((delete.x0 + delete.x1) / 2.0) as f32,
            ((delete.y0 + delete.y1) / 2.0) as f32,
        );
        frame(click(position, PointerButton::Primary));
        assert_eq!(source, "| Name |\n| --- |\n| A |\n| B |\n");
    }

    #[test]
    fn the_inline_cell_editor_updates_the_shared_markdown_draft() {
        let context = Context::default();
        let editor = Id::new("table-cell-test");
        let mut grid = TableEditor::default();
        let mut source = "| Name | Value |\n| --- | --- |\n| A | 100 |\n".to_owned();
        let mut frame = |events| {
            let _ = context.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        grid.show(ui, editor, &mut source, None, false);
                    });
                },
            );
        };
        frame(Vec::new());
        let cell = editor.with(("grid", 0usize)).with((1usize, 1usize));
        let position = context.read_response(cell).unwrap().rect.center();
        for _ in 0..2 {
            frame(vec![
                Event::PointerMoved(position),
                Event::PointerButton {
                    pos: position,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos: position,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        frame(Vec::new());
        assert!(
            context
                .read_response(cell.with("input"))
                .unwrap()
                .has_focus()
        );
        frame(vec![Event::Text(" test|value".to_owned())]);
        assert!(source.contains("test\\|value"), "{source}");
        assert_eq!(tables::parse(&source).0[0].columns(), 2);
    }
}
