#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod document;
mod edit_history;
mod formatting;
mod highlight;
mod plugins;
mod preview;
mod preview_edit;
mod settings;
mod table_editor;
mod tables;
mod theme;
mod workspaces;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use document::{Document, find_pages, is_markdown};
use eframe::egui::{
    self, Align, Button, Context, Frame, Id, Key, Layout, Margin, Modal, Modifiers, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Theme, Ui, ViewportBuilder, ViewportCommand, ViewportId,
};
use preview::{Preview, relative_url};
use workspaces::{History, Location};

const LOGO: &[u8] = include_bytes!("../assets/meccha-kami.png");
const APP_NAME: &str = "meccha kami";
const JAPANESE_NAME: &str = "めっちゃ紙";
const BRAND_FONT: &str = "meccha-kami-japanese";

enum Transition {
    Open(Location, Option<String>),
    Close,
    Quit,
}

impl Transition {
    fn description(&self) -> &'static str {
        match self {
            Self::Open(..) => "open the new workspace",
            Self::Close => "close the workspace",
            Self::Quit => "quit meccha kami",
        }
    }
}

fn main() {
    let initial = std::env::args_os().nth(1).map(PathBuf::from);
    let icon =
        Arc::new(eframe::icon_data::from_png_bytes(LOGO).expect("bundled app logo is valid"));
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(format!("{APP_NAME} / {JAPANESE_NAME}"))
            .with_icon(icon.clone())
            .with_inner_size([1340.0, 740.0])
            .with_min_inner_size([810.0, 460.0]),
        centered: true,
        ..Default::default()
    };
    if let Err(error) = eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| {
            let import = settings::import_legacy();
            theme::configure(&cc.egui_ctx);
            configure_brand_font(&cc.egui_ctx);
            let mut editor = Editor::new(initial, &cc.egui_ctx, icon);
            if let Err(error) = import {
                editor.error(format!("Could not import settings from Margin. {error}"));
            }
            Ok(Box::new(editor))
        }),
    ) {
        rfd::MessageDialog::new()
            .set_title(format!("{APP_NAME} could not start"))
            .set_description(error.to_string())
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}

fn configure_brand_font(ctx: &Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        BRAND_FONT.to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/brand-ja.ttf"
        ))),
    );
    fonts.families.insert(
        egui::FontFamily::Name(BRAND_FONT.into()),
        vec![BRAND_FONT.to_owned()],
    );
    ctx.set_fonts(fonts);
}

#[derive(Clone, Copy)]
enum Pane {
    Editor,
    Preview,
}

impl Pane {
    fn label(self) -> &'static str {
        match self {
            Self::Editor => "Markdown",
            Self::Preview => "Live preview",
        }
    }

    fn viewport(self) -> ViewportId {
        ViewportId::from_hash_of(self.label())
    }
}

struct Notice {
    message: String,
    error: bool,
}

struct Editor {
    location: Option<Location>,
    history: History,
    icon: Arc<egui::IconData>,
    logo: egui::TextureHandle,
    pages: Vec<PathBuf>,
    documents: BTreeMap<PathBuf, Document>,
    active: Option<PathBuf>,
    filter: String,
    pages_visible: bool,
    preview: Preview,
    plugins: plugins::Plugins,
    table_editor: table_editor::TableEditor,
    raw_tables: bool,
    split: f32,
    preview_on_left: bool,
    editor_out: bool,
    preview_out: bool,
    pending: Option<Transition>,
    allow_close: bool,
    notice: Option<Notice>,
}

impl Editor {
    fn new(initial: Option<PathBuf>, ctx: &Context, icon: Arc<egui::IconData>) -> Self {
        let logo = ctx.load_texture(
            "meccha-kami-logo",
            egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            ),
            egui::TextureOptions::LINEAR,
        );
        let mut app = Self {
            location: None,
            history: History::load(),
            icon,
            logo,
            pages: Vec::new(),
            documents: BTreeMap::new(),
            active: None,
            filter: String::new(),
            pages_visible: true,
            preview: Preview::default(),
            plugins: plugins::Plugins::new(),
            table_editor: table_editor::TableEditor::default(),
            raw_tables: false,
            split: 0.49,
            preview_on_left: false,
            editor_out: false,
            preview_out: false,
            pending: None,
            allow_close: false,
            notice: None,
        };
        let initial = initial.or_else(|| {
            if app.history.has_saved_history {
                return None;
            }
            let file = settings::path("startup-folder")?;
            let folder = std::fs::read_to_string(file).ok()?;
            let path = PathBuf::from(folder.trim());
            path.is_dir().then_some(path)
        });
        if let Some(path) = initial {
            match std::path::absolute(path) {
                Ok(path) if path.is_dir() => app.open_location(Location::Folder(path), None, ctx),
                Ok(path) => app.open_location(Location::File(path), None, ctx),
                Err(error) => app.error(format!("Could not resolve startup path. {error}")),
            }
        }
        app
    }

    fn open_location(&mut self, location: Location, anchor: Option<String>, ctx: &Context) {
        let path = location.path();
        let pages = match &location {
            Location::Folder(folder) => match find_pages(folder) {
                Ok(pages) => pages,
                Err(error) => {
                    self.error(format!(
                        "Could not open folder {}. {error}",
                        folder.display()
                    ));
                    return;
                }
            },
            Location::File(file) if is_markdown(file) => vec![file.clone()],
            Location::File(_) => {
                self.error(format!(
                    "Choose a Markdown file (.md or .markdown). {}",
                    path.display()
                ));
                return;
            }
        };
        let selected = self
            .history
            .last_page(&location)
            .filter(|page| pages.iter().any(|path| path == page))
            .map(Path::to_owned)
            .or_else(|| pages.first().cloned());
        let document = match selected {
            Some(path) => match Document::open(&path) {
                Ok(doc) => Some((path, doc)),
                Err(error) if matches!(location, Location::File(_)) => {
                    self.error(format!("Could not open {}. {error}", path.display()));
                    return;
                }
                Err(error) => {
                    self.clear_workspace(ctx);
                    self.pages = pages;
                    self.location = Some(location);
                    self.remember_workspace();
                    self.error(format!("Could not read {}. {error}", path.display()));
                    self.editor_out = false;
                    self.preview_out = false;
                    return;
                }
            },
            None => None,
        };

        self.clear_workspace(ctx);
        self.pages = pages;
        self.location = Some(location);
        if let Some((path, document)) = document {
            self.documents.insert(path.clone(), document);
            self.active = Some(path);
            self.preview.go_to(anchor);
        } else {
            self.editor_out = false;
            self.preview_out = false;
        }
        self.remember_workspace();
    }

    fn clear_workspace(&mut self, ctx: &Context) {
        ctx.data_mut(|data| {
            for path in self.documents.keys() {
                data.remove::<egui::text_edit::TextEditState>(Id::new(("document-editor", path)));
            }
        });
        self.location = None;
        self.pages.clear();
        self.documents.clear();
        self.active = None;
        self.filter.clear();
        self.preview = Preview::default();
        self.table_editor = table_editor::TableEditor::default();
        self.notice = None;
    }

    fn remember_workspace(&mut self) {
        if let Some(location) = self.location.clone() {
            if let Err(error) = self.history.remember(location, self.active.as_deref()) {
                self.error(format!("Could not save Quick Resume history. {error}"));
            }
        }
    }

    fn browse(&mut self, file: bool, ctx: &Context) {
        let title = if file {
            "Open Markdown file"
        } else {
            "Open Markdown folder"
        };
        let mut dialog = rfd::FileDialog::new().set_title(title);
        let last_location = self
            .location
            .as_ref()
            .or_else(|| self.history.entries.first().map(|entry| &entry.location));
        if let Some(directory) = last_location
            .map(Location::directory)
            .filter(|path| path.is_dir())
        {
            dialog = dialog.set_directory(directory);
        }
        let selected = if file {
            dialog
                .add_filter("Markdown", &["md", "markdown"])
                .pick_file()
                .map(Location::File)
        } else {
            dialog.pick_folder().map(Location::Folder)
        };
        if let Some(location) = selected {
            self.request_transition(Transition::Open(location, None), ctx);
        }
    }

    fn request_transition(&mut self, next: Transition, ctx: &Context) {
        if let Transition::Open(location, anchor) = &next {
            if self.location.as_ref() == Some(location) {
                if let Some(anchor) = anchor {
                    self.preview.go_to(Some(anchor.clone()));
                }
                return;
            }
        }
        if self.preview.has_pending_changes() {
            self.error(format!(
                "Apply or cancel the pending preview edit before you {}.",
                next.description()
            ));
            ctx.request_repaint_of(ViewportId::ROOT);
            return;
        }
        if self.dirty_paths().is_empty() {
            self.finish_transition(next, ctx);
        } else {
            self.pending = Some(next);
            ctx.request_repaint_of(ViewportId::ROOT);
            if ctx.viewport_id() != ViewportId::ROOT {
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
            }
        }
    }

    fn finish_transition(&mut self, next: Transition, ctx: &Context) {
        match next {
            Transition::Open(location, anchor) => self.open_location(location, anchor, ctx),
            Transition::Close => {
                self.clear_workspace(ctx);
                self.editor_out = false;
                self.preview_out = false;
            }
            Transition::Quit => {
                self.allow_close = true;
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
            }
        }
        for viewport in [
            ViewportId::ROOT,
            Pane::Editor.viewport(),
            Pane::Preview.viewport(),
        ] {
            ctx.request_repaint_of(viewport);
        }
    }

    fn in_folder(&self) -> bool {
        matches!(&self.location, Some(Location::Folder(_)))
    }

    fn select(&mut self, path: PathBuf, anchor: Option<String>) {
        if self.active.as_ref() != Some(&path) {
            if !self.documents.get(&path).is_some_and(Document::is_dirty) {
                match Document::open(&path) {
                    Ok(document) => {
                        self.documents.insert(path.clone(), document);
                    }
                    Err(error) => {
                        self.error(format!("Could not read {}. {error}", file_name(&path)));
                        return;
                    }
                }
            }
            self.active = Some(path);
            self.notice = None;
            self.remember_workspace();
        }
        self.preview.go_to(anchor);
    }

    fn save(&mut self, path: &Path) -> bool {
        let Some(document) = self.documents.get_mut(path) else {
            return true;
        };
        if !document.is_dirty() {
            return true;
        }
        match document.save(path) {
            Ok(()) => {
                self.notice = Some(Notice {
                    message: format!("Saved {}", file_name(path)),
                    error: false,
                });
                true
            }
            Err(error) => {
                self.error(format!("Could not save {}. {error}", file_name(path)));
                false
            }
        }
    }

    fn save_active(&mut self) {
        if let Some(path) = self.active.clone() {
            self.save(&path);
        }
    }

    fn dirty_paths(&self) -> Vec<PathBuf> {
        self.documents
            .iter()
            .filter(|(_, doc)| doc.is_dirty())
            .map(|(path, _)| path.clone())
            .collect()
    }

    fn active_dirty(&self) -> bool {
        self.active
            .as_ref()
            .and_then(|path| self.documents.get(path))
            .is_some_and(Document::is_dirty)
    }

    fn error(&mut self, message: String) {
        self.notice = Some(Notice {
            message,
            error: true,
        });
    }

    fn pop_out(&mut self, pane: Pane, value: bool) {
        match pane {
            Pane::Editor => self.editor_out = value,
            Pane::Preview => self.preview_out = value,
        }
    }

    fn toolbar(&mut self, ui: &mut Ui) -> egui::Rangef {
        ui.horizontal(|ui| {
            ui.image((self.logo.id(), egui::vec2(26.0, 26.0)));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(APP_NAME).size(16.0).strong());
                ui.label(
                    RichText::new(JAPANESE_NAME)
                        .font(egui::FontId::new(
                            11.0,
                            egui::FontFamily::Name(BRAND_FONT.into()),
                        ))
                        .weak(),
                );
            });
            ui.separator();
            self.file_menu(ui);
            let pages_label = if self.pages_visible {
                "Hide pages"
            } else {
                "Show pages"
            };
            if self.in_folder() && ui.button(pages_label).clicked() {
                self.pages_visible = !self.pages_visible;
            }
            let (label, next) = match ui.ctx().theme() {
                Theme::Dark => ("Light mode", Theme::Light),
                Theme::Light => ("Dark mode", Theme::Dark),
            };
            if ui.button(label).clicked() {
                let ctx = ui.ctx();
                ctx.set_theme(next);
                ctx.request_repaint();
                for pane in [Pane::Editor, Pane::Preview] {
                    ctx.request_repaint_of(pane.viewport());
                }
                if let Err(error) = theme::remember(next) {
                    self.error(format!("Could not remember the theme. {error}"));
                }
            }
            if ui
                .add_enabled(self.active_dirty(), Button::new("Save"))
                .on_hover_text("Ctrl+S")
                .clicked()
            {
                self.save_active();
            }
            if ui.button("Plugins").clicked() {
                self.plugins.open();
            }
            let available = ui.available_rect_before_wrap();
            // Keep enough toolbar space for the swap control even with a long filename.
            let title_width = (available.width() - 48.0).max(0.0);
            let end = ui
                .with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.set_max_width(title_width);
                    if let Some(path) = &self.active {
                        let label = format!(
                            "{}{}",
                            file_name(path),
                            if self.active_dirty() {
                                "  • Unsaved"
                            } else {
                                ""
                            }
                        );
                        return ui
                            .add(egui::Label::new(RichText::new(label).strong()).truncate())
                            .on_hover_text(path.display().to_string())
                            .rect
                            .left()
                            - ui.spacing().item_spacing.x;
                    }
                    available.right()
                })
                .inner;
            egui::Rangef::new(available.left(), end)
        })
        .inner
    }

    fn file_menu(&mut self, ui: &mut Ui) {
        ui.menu_button("File", |ui| {
            if ui.button("Open folder…").on_hover_text("Ctrl+O").clicked() {
                ui.close();
                self.browse(false, ui.ctx());
            }
            if ui
                .button("Open file…")
                .on_hover_text("Ctrl+Shift+O")
                .clicked()
            {
                ui.close();
                self.browse(true, ui.ctx());
            }
            if let Some(location) = &self.location {
                let label = match location {
                    Location::Folder(_) => "Close folder",
                    Location::File(_) => "Close file",
                };
                ui.separator();
                if ui
                    .button(label)
                    .on_hover_text("Ctrl+W · Return to Quick Resume")
                    .clicked()
                {
                    ui.close();
                    self.request_transition(Transition::Close, ui.ctx());
                }
            }
        });
    }

    fn quick_resume(&mut self, ui: &mut Ui) {
        let width = (ui.available_width() - 44.0).clamp(120.0, 560.0);
        ui.vertical_centered(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(width, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(width);
                    ui.add_space(34.0);
                    ui.horizontal(|ui| {
                        ui.image((self.logo.id(), egui::vec2(44.0, 44.0)));
                        ui.heading("Quick Resume");
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Open folder").clicked() {
                            self.browse(false, ui.ctx());
                        }
                        if ui.button("Open file").clicked() {
                            self.browse(true, ui.ctx());
                        }
                    });
                    ui.add_space(12.0);
                    ui.separator();
                    ui.label(RichText::new("Recently opened").strong());
                    if self.history.entries.is_empty() {
                        ui.label(
                            RichText::new("Opened folders and files will appear here.").weak(),
                        );
                    }
                    let mut selection = None;
                    ScrollArea::vertical()
                        .id_salt("recent-workspaces")
                        .show(ui, |ui| {
                            for entry in &self.history.entries {
                                let path = entry.location.path();
                                let subtitle = match &entry.last_page {
                                    Some(page) => {
                                        format!("Folder · Last page: {}", file_name(page))
                                    }
                                    None => entry.location.kind().to_owned(),
                                };
                                let label = format!(
                                    "{}
        {subtitle}",
                                    file_name(path)
                                );
                                let button = Button::new(label)
                                    .min_size(egui::vec2(ui.available_width(), 45.0))
                                    .wrap();
                                if ui
                                    .add(button)
                                    .on_hover_text(path.display().to_string())
                                    .clicked()
                                {
                                    selection = Some(entry.location.clone());
                                }
                            }
                        });
                    if let Some(location) = selection {
                        self.request_transition(Transition::Open(location, None), ui.ctx());
                    }
                },
            );
        });
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let Some(Location::Folder(folder)) = self.location.as_ref() else {
            return;
        };
        ui.label(RichText::new("Pages").size(18.0).strong());
        ui.add(egui::Label::new(RichText::new(file_name(folder)).small().weak()).truncate())
            .on_hover_text(folder.display().to_string());
        ui.add(
            TextEdit::singleline(&mut self.filter)
                .hint_text("Filter pages")
                .desired_width(f32::INFINITY),
        );
        ui.separator();
        let filter = self.filter.trim().to_lowercase();
        let mut selection = None;
        ScrollArea::vertical().id_salt("page-list").show(ui, |ui| {
            let mut visible = 0;
            for path in &self.pages {
                let relative = path.strip_prefix(folder).unwrap_or(path).to_string_lossy();
                let name = relative
                    .rsplit_once('.')
                    .map_or(relative.as_ref(), |(name, _)| name);
                let name = name.replace('-', " ");
                if !name.to_lowercase().contains(&filter)
                    && !relative.to_lowercase().contains(&filter)
                {
                    continue;
                }
                visible += 1;
                let dirty = self.documents.get(path).is_some_and(Document::is_dirty);
                let current = self.active.as_ref() == Some(path);
                let label = if dirty { format!("{name}  •") } else { name };
                let row = Button::selectable(current, label)
                    .min_size(egui::vec2(ui.available_width(), 29.0))
                    .truncate();
                if ui
                    .add(row)
                    .on_hover_text(if dirty {
                        format!("{relative} (unsaved)")
                    } else {
                        relative.into_owned()
                    })
                    .clicked()
                {
                    selection = Some(path.clone());
                }
            }
            if visible == 0 {
                let message = if self.pages.is_empty() {
                    "No Markdown pages"
                } else {
                    "No matching pages"
                };
                ui.label(RichText::new(message).color(ui.visuals().weak_text_color()));
            }
        });
        if let Some(path) = selection {
            self.select(path, None);
        }
    }

    fn status(&self, ui: &mut Ui) {
        let dirty = self.documents.values().filter(|doc| doc.is_dirty()).count();
        ui.horizontal(|ui| {
            let message = self.notice.as_ref().map_or_else(
                || format!("{} pages", self.pages.len()),
                |notice| notice.message.clone(),
            );
            let colour = if self.notice.as_ref().is_some_and(|notice| notice.error) {
                ui.visuals().warn_fg_color
            } else {
                ui.visuals().weak_text_color()
            };
            ui.add(
                egui::Label::new(RichText::new(message.clone()).small().color(colour)).truncate(),
            )
            .on_hover_text(message);
            if dirty > 0 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{dirty} unsaved"))
                            .small()
                            .color(ui.visuals().warn_fg_color),
                    );
                });
            }
        });
    }

    fn workspace(&mut self, ui: &mut Ui, toolbar_gap: egui::Rect) {
        if self.location.is_none() {
            self.quick_resume(ui);
            return;
        }
        if self.active.is_none() {
            ui.centered_and_justified(|ui| {
                ui.label(if self.pages.is_empty() {
                    "No Markdown files in this folder."
                } else {
                    "Select a Markdown page to start editing."
                });
            });
            return;
        }
        match (self.editor_out, self.preview_out) {
            (false, false) => {
                let rect = ui.available_rect_before_wrap();
                let start = rect.left();
                let usable_width = (rect.width() - 9.0).max(1.0);
                let divide = start + usable_width * self.split;
                let gutter = egui::Rect::from_min_max(
                    egui::pos2(divide, rect.top()),
                    egui::pos2(divide + 9.0, rect.bottom()),
                );
                self.swap_button(ui, toolbar_gap, gutter.center().x);
                let response = ui
                    .interact(gutter, Id::new("divider"), Sense::click_and_drag())
                    .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                    .on_hover_text("Drag to resize · Double-click to centre");
                if response.double_clicked_by(egui::PointerButton::Primary) {
                    self.split = 0.5;
                    ui.ctx().request_repaint();
                } else if response.dragged() {
                    self.split =
                        (self.split + response.drag_delta().x / usable_width).clamp(0.27, 0.73);
                    ui.ctx().request_repaint();
                }
                let stroke = Stroke::new(
                    1.0_f32,
                    if response.hovered() || response.dragged() {
                        ui.visuals().strong_text_color()
                    } else {
                        ui.visuals().window_stroke.color
                    },
                );
                ui.painter()
                    .vline(gutter.center().x, gutter.y_range(), stroke);
                let left =
                    egui::Rect::from_min_max(rect.min, egui::pos2(gutter.left(), rect.bottom()));
                let right =
                    egui::Rect::from_min_max(egui::pos2(gutter.right(), rect.top()), rect.max);
                let (left_pane, right_pane) = if self.preview_on_left {
                    (Pane::Preview, Pane::Editor)
                } else {
                    (Pane::Editor, Pane::Preview)
                };
                for (bounds, pane) in [(left, left_pane), (right, right_pane)] {
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .id_salt(pane.label())
                            .max_rect(bounds),
                        |ui| {
                            ui.set_clip_rect(bounds.intersect(ui.clip_rect()));
                            self.pane(ui, pane, false);
                        },
                    );
                }
            }
            (true, false) => self.pane(ui, Pane::Preview, false),
            (false, true) => self.pane(ui, Pane::Editor, false),
            (true, true) => {
                ui.vertical_centered(|ui| {
                    ui.add_space(45.0);
                    ui.heading("Both panes are in separate windows");
                    if ui.button("Dock Markdown").clicked() {
                        self.editor_out = false;
                    }
                    if ui.button("Dock live preview").clicked() {
                        self.preview_out = false;
                    }
                });
            }
        }
    }

    fn swap_button(&mut self, ui: &mut Ui, toolbar_gap: egui::Rect, divider_x: f32) {
        let size = egui::vec2(32.0, 28.0);
        let safe_centers = toolbar_gap.shrink2(egui::vec2(size.x / 2.0, 0.0));
        let x = divider_x.clamp(
            safe_centers.left(),
            safe_centers.right().max(safe_centers.left()),
        );
        let bounds = egui::Rect::from_center_size(egui::pos2(x, toolbar_gap.center().y), size);
        let mut toolbar = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("toolbar-swap")
                .max_rect(bounds),
        );
        toolbar.set_clip_rect(toolbar_gap);
        let swap = toolbar.put(
            bounds,
            Button::new(RichText::new("\u{21c4}").monospace().size(18.0)),
        );
        swap.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, toolbar.is_enabled(), "Swap panes")
        });
        if swap.on_hover_text("Swap editor and preview").clicked() {
            self.preview_on_left = !self.preview_on_left;
        }
    }

    fn pane(&mut self, ui: &mut Ui, pane: Pane, detached: bool) {
        Frame::new()
            .inner_margin(Margin::symmetric(12, 6))
            .fill(ui.visuals().window_fill)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(RichText::new(pane.label()).strong()).truncate());
                    if matches!(pane, Pane::Editor) {
                        if let Some(path) = &self.active {
                            let editor_id = Id::new(("document-editor", path));
                            let doc = self
                                .documents
                                .get_mut(path)
                                .expect("selected page is loaded");
                            if edit_history::controls(ui, editor_id, &mut doc.text) {
                                self.table_editor.reset_interaction();
                                ui.ctx().request_repaint_of(ViewportId::ROOT);
                                ui.ctx().request_repaint_of(Pane::Preview.viewport());
                            }
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button(if detached { "Dock" } else { "Pop out" })
                            .clicked()
                        {
                            self.pop_out(pane, !detached);
                            ui.ctx().request_repaint_of(ViewportId::ROOT);
                        }
                        if matches!(pane, Pane::Editor)
                            && self.active.is_some()
                            && ui
                                .selectable_label(self.raw_tables, "Raw Markdown")
                                .on_hover_text(
                                    "Switch between editable table grids and raw Markdown",
                                )
                                .clicked()
                        {
                            self.raw_tables = !self.raw_tables;
                            self.table_editor.reset_interaction();
                        }
                        if detached
                            && matches!(pane, Pane::Editor)
                            && ui
                                .add_enabled(self.active_dirty(), Button::new("Save"))
                                .on_hover_text("Ctrl+S")
                                .clicked()
                        {
                            self.save_active();
                        }
                    });
                });
            });
        if detached {
            if let Some(path) = &self.active {
                let dirty = if self.active_dirty() {
                    "  • Unsaved"
                } else {
                    ""
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{}{dirty}", file_name(path)))
                            .small()
                            .color(ui.visuals().weak_text_color()),
                    )
                    .truncate(),
                );
            }
            if matches!(pane, Pane::Editor) {
                if let Some(notice) = &self.notice {
                    let colour = if notice.error {
                        ui.visuals().warn_fg_color
                    } else {
                        ui.visuals().weak_text_color()
                    };
                    ui.label(RichText::new(&notice.message).small().color(colour));
                }
            }
        }

        let Some(path) = self.active.clone() else {
            return;
        };
        if matches!(pane, Pane::Editor) {
            let document = self
                .documents
                .get_mut(&path)
                .expect("selected page is loaded");
            Frame::new()
                .fill(ui.visuals().extreme_bg_color)
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt(("edit-scroll", &path))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if self.table_editor.show(
                                ui,
                                Id::new(("document-editor", &path)),
                                &mut document.text,
                                self.plugins.palette(),
                                self.raw_tables,
                            ) {
                                ui.ctx().request_repaint_of(ViewportId::ROOT);
                                ui.ctx().request_repaint_of(Pane::Preview.viewport());
                            }
                        });
                });
        } else {
            Frame::new()
                .inner_margin(Margin::symmetric(16, 8))
                .fill(ui.visuals().panel_fill)
                .show(ui, |ui| {
                    let document = &self.documents[&path];
                    match self.preview.show(
                        ui,
                        self.location
                            .as_ref()
                            .expect("active page belongs to a workspace")
                            .directory(),
                        &path,
                        &document.text,
                        self.plugins.preview_actions(),
                    ) {
                        Some(preview::Action::Open(link)) => {
                            self.follow_link(ui.ctx(), &path, link)
                        }
                        Some(preview::Action::Edit(patch)) => {
                            let document = self
                                .documents
                                .get_mut(&path)
                                .expect("selected page is loaded");
                            patch.apply(
                                ui.ctx(),
                                Id::new(("document-editor", &path)),
                                &mut document.text,
                            );
                            ui.ctx().request_repaint_of(ViewportId::ROOT);
                            ui.ctx().request_repaint_of(Pane::Editor.viewport());
                            ui.ctx().request_repaint_of(Pane::Preview.viewport());
                        }
                        None => {}
                    }
                });
        }
    }

    fn follow_link(&mut self, ctx: &Context, document: &Path, link: egui::OpenUrl) {
        if let Some(url) = relative_url(document, &link.url) {
            if let Ok(target) = url.to_file_path() {
                let markdown = if is_markdown(&target) {
                    target.clone()
                } else {
                    target.with_extension("md")
                };
                if let Some(page) = self
                    .pages
                    .iter()
                    .find(|page| **page == target || **page == markdown)
                    .cloned()
                {
                    self.select(page, url.fragment().map(str::to_owned));
                    ctx.request_repaint_of(ViewportId::ROOT);
                    ctx.request_repaint_of(Pane::Editor.viewport());
                    ctx.request_repaint_of(Pane::Preview.viewport());
                    return;
                }
                if matches!(self.location, Some(Location::File(_))) && markdown.is_file() {
                    self.request_transition(
                        Transition::Open(
                            Location::File(markdown),
                            url.fragment().map(str::to_owned),
                        ),
                        ctx,
                    );
                    return;
                }
            }
        }
        if url::Url::parse(&link.url)
            .is_ok_and(|url| matches!(url.scheme(), "https" | "http" | "mailto"))
        {
            ctx.open_url(link);
        } else {
            self.error(format!("Page link could not be opened: {}", link.url));
            ctx.request_repaint_of(ViewportId::ROOT);
        }
    }

    fn detached(&mut self, ctx: &Context, pane: Pane) {
        let name = self.active.as_deref().map_or(APP_NAME, file_name);
        ctx.show_viewport_immediate(
            pane.viewport(),
            ViewportBuilder::default()
                .with_title(format!("{name} — {}", pane.label()))
                .with_icon(self.icon.clone())
                .with_inner_size([700.0, 670.0])
                .with_min_inner_size([350.0, 300.0]),
            |ctx, _| {
                if ctx.input(|input| input.viewport().close_requested()) {
                    self.pop_out(pane, false);
                    ctx.request_repaint_of(ViewportId::ROOT);
                    return;
                }
                self.workspace_shortcuts(ctx);
                egui::CentralPanel::default()
                    .frame(Frame::new().fill(ctx.style().visuals.panel_fill))
                    .show(ctx, |ui| {
                        ui.add_enabled_ui(self.pending.is_none(), |ui| self.pane(ui, pane, true));
                    });
            },
        );
    }

    fn workspace_shortcuts(&mut self, ctx: &Context) {
        if self.pending.is_some() {
            return;
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::S)) {
            self.save_active();
            ctx.request_repaint_of(ViewportId::ROOT);
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::O)) {
            self.browse(true, ctx);
        } else if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::O)) {
            self.browse(false, ctx);
        }
        if self.location.is_some()
            && ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::W))
        {
            self.request_transition(Transition::Close, ctx);
        }
    }

    fn close_dialog(&mut self, ctx: &Context) {
        let Some(next) = self.pending.as_ref() else {
            return;
        };
        let description = next.description();
        let dirty = self.dirty_paths();
        let dialog = Modal::new(Id::new("unsaved-workspace")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Save your changes?");
            ui.label(format!(
                "{} page(s) have unsaved changes. Choose how to {description}.",
                dirty.len()
            ));
            if let Some(notice) = self.notice.as_ref().filter(|notice| notice.error) {
                ui.label(RichText::new(&notice.message).color(ui.visuals().warn_fg_color));
            }
            ui.horizontal(|ui| {
                if ui.button("Save all").clicked() && dirty.iter().all(|path| self.save(path)) {
                    return Some(true);
                }
                if ui.button("Discard changes").clicked() {
                    return Some(true);
                }
                if ui.button("Cancel").clicked() {
                    return Some(false);
                }
                None
            })
            .inner
        });
        if dialog.inner == Some(true) {
            if let Some(next) = self.pending.take() {
                self.finish_transition(next, ctx);
            }
        } else if dialog.inner == Some(false) || dialog.should_close() {
            self.pending = None;
        }
    }
}

impl eframe::App for Editor {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if ctx.input(|input| input.viewport().close_requested())
            && !self.allow_close
            && (self.preview.has_pending_changes() || !self.dirty_paths().is_empty())
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.request_transition(Transition::Quit, ctx);
        }
        self.workspace_shortcuts(ctx);

        let toolbar = egui::TopBottomPanel::top("toolbar")
            .frame(chrome_frame(ctx))
            .show(ctx, |ui| self.toolbar(ui));
        let toolbar_gap =
            egui::Rect::from_x_y_ranges(toolbar.inner, toolbar.response.rect.y_range());
        egui::TopBottomPanel::bottom("status")
            .frame(chrome_frame(ctx))
            .show(ctx, |ui| {
                self.status(ui);
            });
        if self.pages_visible && self.in_folder() {
            egui::SidePanel::left("pages")
                .default_width(226.0)
                .width_range(150.0..=350.0)
                .frame(chrome_frame(ctx))
                .show(ctx, |ui| self.sidebar(ui));
        }
        egui::CentralPanel::default()
            .frame(Frame::new().fill(ctx.style().visuals.panel_fill))
            .show(ctx, |ui| {
                self.workspace(ui, toolbar_gap);
            });

        if self.editor_out {
            self.detached(ctx, Pane::Editor);
        }
        if self.preview_out {
            self.detached(ctx, Pane::Preview);
        }
        if self.pending.is_none() {
            let result = self.plugins.show(ctx, self.active.is_some());
            let inserted = if let Some(text) = result.insertion
                && let Some(path) = self.active.as_ref()
                && let Some(document) = self.documents.get_mut(path)
            {
                let id = Id::new(("document-editor", path));
                preview_edit::Patch::insert(ctx, id, &document.text, text).apply(
                    ctx,
                    id,
                    &mut document.text,
                );
                true
            } else {
                false
            };
            if result.changed || inserted {
                ctx.request_repaint();
                ctx.request_repaint_of(Pane::Editor.viewport());
                ctx.request_repaint_of(Pane::Preview.viewport());
            }
        }
        self.close_dialog(ctx);
    }
}

fn chrome_frame(ctx: &Context) -> Frame {
    Frame::new()
        .inner_margin(Margin::symmetric(12, 8))
        .fill(ctx.style().visuals.window_fill)
}

fn file_name(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Markdown")
}
