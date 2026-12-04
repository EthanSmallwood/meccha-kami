use std::{
    ops::Range,
    path::{Path, PathBuf},
};

use eframe::egui::{
    self, Context, Id, Modal, Response, RichText, TextEdit, Ui,
    text::{CCursor, CCursorRange},
};
use pulldown_cmark::{Event, Parser, Tag};
use serde::Deserialize;

use crate::preview::markdown_options;

pub struct EditRequest {
    pub span: Range<usize>,
    pub cell: bool,
    pub label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewActions {
    pub hint: Option<String>,
    pub block: Option<String>,
    pub table_cell: Option<String>,
    #[serde(default)]
    double_click: bool,
    #[serde(default)]
    context_menu: bool,
    #[serde(default)]
    enter: bool,
}

impl PreviewActions {
    pub fn is_valid(&self) -> bool {
        (self.block.is_some() || self.table_cell.is_some())
            && self
                .block
                .iter()
                .chain(&self.table_cell)
                .all(|label| !label.trim().is_empty())
            && (self.double_click || self.context_menu || self.enter)
    }
}

pub struct PreviewEdit {
    path: PathBuf,
    original: String,
    span: Range<usize>,
    text: String,
    editing_cell: bool,
    label: String,
    focus: bool,
}

pub struct Patch {
    span: Range<usize>,
    replacement: String,
}

impl PreviewEdit {
    pub fn new(path: &Path, source: &str, request: EditRequest) -> Option<Self> {
        let content = source.get(request.span.clone())?;
        // Keep all leading cell padding and block indentation, as well as trailing newlines.
        let leading = if request.cell {
            content.len() - content.trim_start_matches([' ', '\t']).len()
        } else {
            0
        };
        let end = content
            .trim_end_matches(if request.cell {
                &[' ', '\t'][..]
            } else {
                &['\r', '\n'][..]
            })
            .len()
            .max(leading);
        Some(Self {
            path: path.to_owned(),
            original: source.to_owned(),
            span: request.span.start + leading..request.span.start + end,
            text: content[leading..end].to_owned(),
            editing_cell: request.cell,
            label: request.label,
            focus: true,
        })
    }

    pub fn is_dirty(&self) -> bool {
        self.original[self.span.clone()] != self.text
    }

    pub fn show(&mut self, ctx: &Context, path: &Path, source: &str) -> (bool, Option<Patch>) {
        let same_page = self.path == path;
        let can_apply = same_page && source == self.original;
        let mut close = false;
        let mut patch = None;
        let modal = Modal::new(Id::new("preview-edit")).show(ctx, |ui| {
            let width = (ctx.content_rect().width() - 55.0).clamp(185.0, 435.0);
            ui.set_width(width);
            ui.heading(&self.label);
            if !can_apply {
                let message = if same_page {
                    "The source changed while this editor was open. Copy your edit, then reopen the block."
                } else {
                    "Return to the original page to apply this edit."
                };
                ui.label(RichText::new(message).color(ui.visuals().warn_fg_color));
            }
            let editor = if self.editing_cell {
                TextEdit::singleline(&mut self.text)
            } else {
                TextEdit::multiline(&mut self.text).desired_rows(5)
            };
            let response = ui.add(editor.id(Id::new("preview-edit-text")).desired_width(width));
            if std::mem::take(&mut self.focus) {
                response.request_focus();
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(can_apply, egui::Button::new("Apply to draft")).clicked() {
                    let replacement = if self.editing_cell {
                        escape_cell(&self.text)
                    } else {
                        self.text.clone()
                    };
                    if self.original[self.span.clone()] != replacement {
                        patch = Some(Patch { span: self.span.clone(), replacement });
                    }
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        // A click outside the dialog should not discard text that has not been applied.
        let escape = modal.is_top_modal
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        (close || escape, patch)
    }
}

impl Patch {
    pub fn replace(span: Range<usize>, replacement: String) -> Self {
        Self { span, replacement }
    }

    pub fn insert(ctx: &Context, editor_id: Id, text: &str, replacement: String) -> Self {
        let selected =
            TextEdit::load_state(ctx, editor_id).and_then(|state| state.cursor.char_range());
        let span = selected.map_or(text.len()..text.len(), |selection| {
            let characters = selection.as_sorted_char_range();
            let mut indices = text.char_indices().map(|(index, _)| index);
            let start = indices.nth(characters.start).unwrap_or(text.len());
            let end = if characters.is_empty() {
                start
            } else {
                indices.nth(characters.len() - 1).unwrap_or(text.len())
            };
            start..end
        });
        Self { span, replacement }
    }

    pub fn apply(self, ctx: &Context, editor_id: Id, text: &mut String) {
        self.apply_with_cursor(ctx, editor_id, text, None);
    }

    pub fn apply_with_cursor(
        self,
        ctx: &Context,
        editor_id: Id,
        text: &mut String,
        cursor: Option<CCursorRange>,
    ) {
        if text[self.span.clone()] == self.replacement {
            return;
        }
        let mut state = TextEdit::load_state(ctx, editor_id).unwrap_or_default();
        let start = text[..self.span.start].chars().count();
        let before = state
            .cursor
            .char_range()
            .unwrap_or_else(|| CCursorRange::one(CCursor::new(start)));
        let after = cursor.unwrap_or_else(|| {
            CCursorRange::one(CCursor::new(start + self.replacement.chars().count()))
        });
        let mut undoer = state.undoer();
        undoer.add_undo(&(before, text.clone()));
        text.replace_range(self.span, &self.replacement);
        undoer.add_undo(&(after, text.clone()));
        state.set_undoer(undoer);
        state.cursor.set_char_range(Some(after));
        TextEdit::store_state(ctx, editor_id, state);
    }
}

pub fn activate(ui: &Ui, response: &Response, name: &str, actions: &PreviewActions) -> bool {
    let mut open = false;
    if actions.context_menu {
        response.context_menu(|ui| {
            if ui.button(name).clicked() {
                open = true;
                ui.close();
            }
        });
    }
    let double_click = actions.double_click
        && ui.input(|input| {
            input
                .pointer
                .button_double_clicked(egui::PointerButton::Primary)
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|pos| response.rect.intersect(ui.clip_rect()).contains(pos))
        });
    open || double_click
        || (actions.enter
            && response.has_focus()
            && ui.input(|input| input.key_pressed(egui::Key::Enter)))
}

pub fn blocks(markdown: &str) -> Vec<Range<usize>> {
    let mut result = Vec::new();
    let mut depth = 0;
    for (event, range) in Parser::new_ext(markdown, markdown_options()).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                if depth == 0
                    && matches!(
                        tag,
                        Tag::Paragraph
                            | Tag::Heading { .. }
                            | Tag::BlockQuote(_)
                            | Tag::CodeBlock(_)
                            | Tag::List(_)
                            | Tag::Table(_)
                    )
                {
                    result.push(range);
                }
                depth += 1;
            }
            Event::End(_) => depth -= 1,
            _ => {}
        }
    }
    result
}

pub(crate) fn escape_cell(text: &str) -> String {
    let mut escaped = String::new();
    let mut backslashes = 0;
    for character in text.chars() {
        match character {
            '\\' => {
                backslashes += 1;
                escaped.push(character);
                continue;
            }
            '|' if backslashes % 2 == 0 => escaped.push('\\'),
            _ => {}
        }
        escaped.push(if matches!(character, '\n' | '\r') {
            ' '
        } else {
            character
        });
        backslashes = 0;
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_a_cell_preserves_pipe_delimiters_and_its_original_padding() {
        let source = "| A | B |\n| - | - |\n| old   | fixed |\n";
        let start = source.find(" old").unwrap();
        let mut edit = PreviewEdit::new(
            Path::new("Home.md"),
            source,
            EditRequest {
                span: start..start + 7,
                cell: true,
                label: "Edit cell".to_owned(),
            },
        )
        .unwrap();
        assert_eq!(edit.text, "old");
        edit.text = "A|B and C\\|D\nnext".to_owned();
        let patch = Patch {
            span: edit.span,
            replacement: escape_cell(&edit.text),
        };
        let mut result = source.to_owned();
        patch.apply(&Context::default(), Id::new("source"), &mut result);
        assert_eq!(
            result,
            "| A | B |\n| - | - |\n| A\\|B and C\\|D next   | fixed |\n"
        );
    }

    #[test]
    fn nested_list_markup_stays_in_one_editable_block() {
        let source = "# Head\n\n- item\n  - child\n\nBody\n";
        let spans = blocks(source);
        assert_eq!(spans.len(), 3);
        assert!(source[spans[1].clone()].contains("  - child"));
    }

    #[test]
    fn inserting_a_snippet_replaces_a_unicode_selection_as_one_undo() {
        let ctx = Context::default();
        let id = Id::new("snippet-test");
        let before = "前中後";
        let mut text = before.to_owned();
        let mut state = TextEdit::load_state(&ctx, id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::two(CCursor::new(1), CCursor::new(2))));
        TextEdit::store_state(&ctx, id, state);
        Patch::insert(&ctx, id, &text, "**選択**".to_owned()).apply(&ctx, id, &mut text);
        assert_eq!(text, "前**選択**後");
        let state = TextEdit::load_state(&ctx, id).unwrap();
        let cursor = state.cursor.char_range().unwrap();
        assert_eq!(state.undoer().undo(&(cursor, text)).unwrap().1, before);
    }
}
