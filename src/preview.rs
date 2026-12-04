use std::{
    collections::{HashMap, HashSet},
    fs,
    ops::Range,
    path::{Component, Path, PathBuf},
};

use eframe::egui::{self, Align, Pos2, Rect};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use url::Url;

use crate::{
    preview_edit::{self, EditRequest, Patch, PreviewActions, PreviewEdit},
    tables::{self, Table},
};

pub enum Action {
    Open(egui::OpenUrl),
    Edit(Patch),
}

struct ImageSpan {
    source: Range<usize>,
    rendered: Range<usize>,
}

#[derive(Default)]
pub struct Preview {
    path: PathBuf,
    source: String,
    rendered: String,
    image_spans: Vec<ImageSpan>,
    blocks: Vec<Range<usize>>,
    edit: Option<PreviewEdit>,
    tables: Vec<Table>,
    references: String,
    headings: HashMap<String, usize>,
    images: HashSet<PathBuf>,
    cache: CommonMarkCache,
    anchor: Option<String>,
    jump: bool,
}

impl Preview {
    pub fn has_pending_changes(&self) -> bool {
        self.edit.as_ref().is_some_and(PreviewEdit::is_dirty)
    }

    pub fn go_to(&mut self, anchor: Option<String>) {
        self.anchor = anchor;
        self.jump = true;
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        folder: &Path,
        path: &Path,
        text: &str,
        actions: Option<&PreviewActions>,
    ) -> Option<Action> {
        if self.path != path || self.source != text {
            self.path = path.to_owned();
            self.source.clear();
            self.source.push_str(text);
            self.rendered = self.with_local_images(ui.ctx(), folder, path, text);
            self.headings = heading_offsets(&self.rendered);
            (self.tables, self.references) = tables::parse(&self.rendered);
            self.blocks = preview_edit::blocks(&self.rendered);
        }

        let split = self
            .anchor
            .as_ref()
            .and_then(|anchor| self.headings.get(anchor))
            .copied();
        let jump = std::mem::take(&mut self.jump);
        let width = (ui.available_width() - 12.0).max(100.0) as usize;
        if let Some(hint) = actions.and_then(|actions| actions.hint.as_ref()) {
            ui.label(egui::RichText::new(hint).small().weak());
        }
        let mut requested = None;
        let output_start = ui.ctx().output(|output| output.commands.len());
        egui::ScrollArea::both()
            .id_salt(("preview-scroll", path))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(width as f32);
                // Separate the linked section so egui can target its actual rendered position.
                if let Some(offset) = split {
                    requested = self.render(ui, width, 0..offset, actions);
                }
                if jump {
                    let position: Pos2 = ui.next_widget_position();
                    ui.scroll_to_rect(
                        Rect::from_min_size(position, egui::Vec2::ZERO),
                        Some(Align::TOP),
                    );
                }
                requested = self
                    .render(ui, width, split.unwrap_or(0)..self.rendered.len(), actions)
                    .or(requested.take());
            });

        let navigation = ui.ctx().output_mut(|output| {
            let index = output
                .commands
                .iter()
                .enumerate()
                .skip(output_start)
                .find_map(|(index, command)| {
                    matches!(command, egui::OutputCommand::OpenUrl(_)).then_some(index)
                })?;
            match output.commands.remove(index) {
                egui::OutputCommand::OpenUrl(link) => Some(link),
                _ => unreachable!(),
            }
        });
        if self.edit.is_none() {
            if let Some(request) = requested {
                if let Some(span) = original_range(&self.image_spans, request.span) {
                    self.edit = PreviewEdit::new(
                        path,
                        &self.source,
                        EditRequest {
                            span,
                            cell: request.cell,
                            label: request.label,
                        },
                    );
                }
            }
        }
        if let Some(editor) = &mut self.edit {
            let (close, patch) = editor.show(ui.ctx(), path, text);
            if close {
                self.edit = None;
            }
            return patch.map(Action::Edit);
        }
        navigation.map(Action::Open)
    }

    fn render(
        &mut self,
        ui: &mut egui::Ui,
        width: usize,
        range: Range<usize>,
        actions: Option<&PreviewActions>,
    ) -> Option<EditRequest> {
        if let Some(actions) = actions {
            return self.render_editable(ui, width, range, actions);
        }
        let mut start = range.start;
        for table in self
            .tables
            .iter()
            .filter(|table| table.span.start >= range.start && table.span.end <= range.end)
        {
            Self::render_fragment(
                ui,
                width,
                &mut self.cache,
                &self.rendered[start..table.span.start],
                &self.references,
            );
            let spacing = ui.spacing_mut().item_spacing.y;
            ui.spacing_mut().item_spacing.y = 0.0;
            table.show(ui, width as f32, None);
            ui.spacing_mut().item_spacing.y = spacing;
            ui.add_space(spacing);
            start = table.span.end;
        }
        let references = if start == 0 && range.end == self.rendered.len() {
            ""
        } else {
            &self.references
        };
        Self::render_fragment(
            ui,
            width,
            &mut self.cache,
            &self.rendered[start..range.end],
            references,
        );
        None
    }

    fn render_editable(
        &mut self,
        ui: &mut egui::Ui,
        width: usize,
        range: Range<usize>,
        actions: &PreviewActions,
    ) -> Option<EditRequest> {
        let mut start = range.start;
        let mut request = None;
        for block in self
            .blocks
            .iter()
            .filter(|block| block.start >= range.start && block.end <= range.end)
        {
            Self::render_fragment(
                ui,
                width,
                &mut self.cache,
                &self.rendered[start..block.start],
                &self.references,
            );
            if let Some(table) = self.tables.iter().find(|table| table.span == *block) {
                let spacing = ui.spacing_mut().item_spacing.y;
                ui.spacing_mut().item_spacing.y = 0.0;
                if let Some(span) = table.show(ui, width as f32, Some(actions))
                    && let Some(label) = &actions.table_cell
                {
                    request = Some(EditRequest {
                        span,
                        cell: true,
                        label: label.clone(),
                    });
                }
                ui.spacing_mut().item_spacing.y = spacing;
                ui.add_space(spacing);
            } else if let Some(label) = &actions.block {
                let block_view = ui.scope_builder(
                    egui::UiBuilder::new()
                        .id_salt(("edit-block", block.start))
                        .sense(egui::Sense::click()),
                    |ui| {
                        Self::render_fragment(
                            ui,
                            width,
                            &mut self.cache,
                            &self.rendered[block.clone()],
                            &self.references,
                        )
                    },
                );
                block_view.response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
                });
                if preview_edit::activate(ui, &block_view.response, label, actions) {
                    request = Some(EditRequest {
                        span: block.clone(),
                        cell: false,
                        label: label.clone(),
                    });
                }
            } else {
                Self::render_fragment(
                    ui,
                    width,
                    &mut self.cache,
                    &self.rendered[block.clone()],
                    &self.references,
                );
            }
            start = block.end;
        }
        Self::render_fragment(
            ui,
            width,
            &mut self.cache,
            &self.rendered[start..range.end],
            &self.references,
        );
        request
    }

    fn render_fragment(
        ui: &mut egui::Ui,
        width: usize,
        cache: &mut CommonMarkCache,
        markdown: &str,
        references: &str,
    ) {
        if markdown.trim().is_empty() {
            return;
        }
        let with_references;
        let markdown = if !references.is_empty() {
            with_references = format!("{markdown}\n\n{references}");
            &with_references
        } else {
            markdown
        };
        let viewer = CommonMarkViewer::new()
            .default_width(Some(width))
            .max_image_width(Some(width.saturating_sub(12)));
        if let Some((formatted, render_inline)) = crate::formatting::preview_text(markdown) {
            viewer
                .render_math_fn(Some(&render_inline))
                .show(ui, cache, &formatted);
        } else {
            viewer.show(ui, cache, markdown);
        }
    }

    fn with_local_images(
        &mut self,
        ctx: &egui::Context,
        folder: &Path,
        document: &Path,
        text: &str,
    ) -> String {
        let mut replacements = Vec::new();
        let mut image = None;
        for (event, range) in Parser::new_ext(text, markdown_options()).into_offset_iter() {
            match event {
                Event::Start(Tag::Image { dest_url, .. }) if image.is_none() => {
                    image = Some((range, dest_url, String::new()));
                }
                Event::Text(value) | Event::Code(value) => {
                    if let Some((_, _, alt)) = &mut image {
                        alt.push_str(&value);
                    }
                }
                Event::End(TagEnd::Image) => {
                    if let Some((span, url, alt)) = image.take() {
                        let escaped = alt
                            .replace('\\', "\\\\")
                            .replace('[', "\\[")
                            .replace(']', "\\]");
                        let rendered = image_path(folder, document, &url)
                            .and_then(|path| self.register_image(ctx, path))
                            .map_or_else(
                                || format!("*[Image unavailable: {escaped}]*"),
                                |uri| format!("![{escaped}]({uri})"),
                            );
                        replacements.push((span, rendered));
                    }
                }
                _ => (),
            }
        }
        self.image_spans.clear();
        let mut result = String::with_capacity(text.len());
        let mut start = 0;
        for (span, replacement) in replacements {
            result.push_str(&text[start..span.start]);
            let rendered_start = result.len();
            result.push_str(&replacement);
            start = span.end;
            self.image_spans.push(ImageSpan {
                source: span,
                rendered: rendered_start..result.len(),
            });
        }
        result.push_str(&text[start..]);
        result
    }

    fn register_image(&mut self, ctx: &egui::Context, path: PathBuf) -> Option<String> {
        let uri = format!("bytes://{}", Url::from_file_path(&path).ok()?.path());
        if !self.images.contains(&path) {
            ctx.include_bytes(uri.clone(), fs::read(&path).ok()?);
            self.images.insert(path);
        }
        Some(uri)
    }
}

fn original_range(images: &[ImageSpan], range: Range<usize>) -> Option<Range<usize>> {
    let original_offset = |offset| {
        let (mut previous_source, mut previous_rendered) = (0, 0);
        for image in images {
            if offset <= image.rendered.start {
                break;
            }
            if offset < image.rendered.end {
                return None;
            }
            previous_source = image.source.end;
            previous_rendered = image.rendered.end;
        }
        Some(previous_source + (offset - previous_rendered))
    };
    Some(original_offset(range.start)?..original_offset(range.end)?)
}

pub(crate) fn markdown_options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}

fn heading_offsets(markdown: &str) -> HashMap<String, usize> {
    let mut headings = HashMap::new();
    let mut heading = None;
    for (event, range) in Parser::new_ext(markdown, markdown_options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { .. }) => heading = Some((range.start, String::new())),
            Event::Text(value) | Event::Code(value) => {
                if let Some((_, title)) = &mut heading {
                    title.push_str(&value);
                }
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((offset, title)) = heading.take() {
                    let slug: String = title
                        .to_lowercase()
                        .chars()
                        .filter_map(|character| {
                            if character.is_whitespace() {
                                Some('-')
                            } else {
                                (character.is_alphanumeric() || matches!(character, '-' | '_'))
                                    .then_some(character)
                            }
                        })
                        .collect();
                    let mut unique = slug.clone();
                    let mut suffix = 1;
                    while headings.contains_key(&unique) {
                        unique = format!("{slug}-{suffix}");
                        suffix += 1;
                    }
                    headings.insert(unique, offset);
                }
            }
            _ => (),
        }
    }
    headings
}

fn image_path(folder: &Path, document: &Path, destination: &str) -> Option<PathBuf> {
    let exported_asset = destination
        .split_once("/wiki/raw/assets/")
        .filter(|(base, _)| base.starts_with("https://") || base.starts_with("http://"))
        .map(|(_, asset)| asset);
    let (base, relative) = if let Some(asset) = exported_asset {
        (folder.join("assets").join("index.md"), asset)
    } else {
        (document.to_owned(), destination)
    };
    let path = relative_url(&base, relative)?.to_file_path().ok()?;
    let relative = path.strip_prefix(folder).ok()?;
    let mut candidate = folder.to_owned();
    for component in relative.components() {
        if let Component::Normal(name) = component {
            candidate.push(name);
            if fs::symlink_metadata(&candidate)
                .ok()?
                .file_type()
                .is_symlink()
            {
                return None;
            }
        } else {
            return None;
        }
    }
    candidate.is_file().then_some(candidate)
}

pub fn relative_url(document: &Path, target: &str) -> Option<Url> {
    if target.starts_with(['/', '\\']) || target.contains([':', '\\']) {
        return None;
    }
    Url::from_file_path(document).ok()?.join(target).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editable_blocks_map_to_the_markdown_on_either_side_of_local_images() {
        let images = [ImageSpan {
            source: 5..55,
            rendered: 5..20,
        }];
        assert_eq!(original_range(&images, 0..5), Some(0..5));
        assert_eq!(original_range(&images, 5..20), Some(5..55));
        assert_eq!(original_range(&images, 21..30), Some(56..65));
        assert_eq!(original_range(&images, 16..29), None);
    }

    #[test]
    fn wiki_diagrams_use_the_local_export_and_cannot_escape_it() -> std::io::Result<()> {
        let temp = tempfile::tempdir()?;
        let folder = temp.path();
        let assets = folder.join("assets");
        fs::create_dir(&assets)?;
        let diagram = assets.join("startup.png");
        fs::write(&diagram, b"fixture")?;
        let page = folder.join("Flowcharts.md");
        assert_eq!(
            image_path(
                folder,
                &page,
                "https://code.example.invalid/example/wiki/raw/assets/startup.png"
            ),
            Some(diagram.clone())
        );
        assert_eq!(
            image_path(folder, &page, "assets/startup.png"),
            Some(diagram)
        );
        assert_eq!(image_path(folder, &page, "../startup.png"), None);
        assert_eq!(
            image_path(folder, &page, "//server/share/startup.png"),
            None
        );
        assert!(
            heading_offsets("## Startup and power sequencing\n")
                .contains_key("startup-and-power-sequencing")
        );
        Ok(())
    }
}
