use std::{
    fs, io,
    path::{Path, PathBuf},
};

use eframe::egui::{Context, Id, Modal, RichText, Ui};

use crate::settings;

pub struct Plugins {
    colours: Subscription,
    preview_edit: Subscription,
    open: bool,
    error: Option<String>,
}

impl Plugins {
    pub fn new() -> Self {
        Self {
            colours: Subscription::new("markdown-colours"),
            preview_edit: Subscription::new("edit-preview"),
            open: false,
            error: None,
        }
    }

    pub fn open(&mut self) {
        self.open = true;
    }

    pub fn markdown_colours(&self) -> bool {
        self.colours.subscribed
    }

    pub fn preview_editing(&self) -> bool {
        self.preview_edit.subscribed
    }

    pub fn show(&mut self, ctx: &Context) -> bool {
        if !self.open {
            return false;
        }
        let dialog = Modal::new(Id::new("plugins-catalog")).show(ctx, |ui| {
            ui.set_width(385.0);
            ui.heading("Plugins");
            ui.separator();
            let colours_changed = self.colours.show(
                ui,
                "Markdown Colours",
                "Highlights headings, links, code and Markdown formatting as you type.",
                &mut self.error,
            );
            ui.separator();
            let preview_changed = self.preview_edit.show(
                ui,
                "Edit Preview",
                "Double-click a block or table cell in the preview to edit it.",
                &mut self.error,
            );
            if let Some(error) = &self.error {
                ui.label(RichText::new(error).color(ui.visuals().warn_fg_color));
            }
            ui.separator();
            if ui.button("Close").clicked() {
                self.open = false;
            }
            colours_changed || preview_changed
        });
        if dialog.should_close() {
            self.open = false;
        }
        dialog.inner
    }
}

struct Subscription {
    path: Option<PathBuf>,
    subscribed: bool,
}

impl Subscription {
    fn new(key: &str) -> Self {
        let path = settings::path(key);
        let subscribed = path.as_deref().is_some_and(is_subscribed);
        Self { path, subscribed }
    }

    fn show(
        &mut self,
        ui: &mut Ui,
        title: &str,
        description: &str,
        error: &mut Option<String>,
    ) -> bool {
        ui.push_id(title, |ui| {
            ui.label(RichText::new(title).strong());
            ui.label(description);
            ui.horizontal(|ui| {
                let (label, status) = if self.subscribed {
                    ("Unsubscribe", "Subscribed")
                } else {
                    ("Subscribe", "Available")
                };
                let response = ui.button(label);
                response.widget_info(|| {
                    eframe::egui::WidgetInfo::labeled(
                        eframe::egui::WidgetType::Button,
                        ui.is_enabled(),
                        format!("{label} to {title}"),
                    )
                });
                ui.label(RichText::new(status).weak());
                if !response.clicked() {
                    return false;
                }
                match self.subscribe(!self.subscribed) {
                    Ok(()) => {
                        *error = None;
                        true
                    }
                    Err(reason) => {
                        *error = Some(format!("Could not save the {title} subscription. {reason}"));
                        false
                    }
                }
            })
            .inner
        })
        .inner
    }

    fn subscribe(&mut self, subscribe: bool) -> io::Result<()> {
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| io::Error::other("Local settings folder unavailable"))?;
        settings::write(
            path,
            if subscribe {
                "subscribed"
            } else {
                "unsubscribed"
            },
        )?;
        self.subscribed = subscribe;
        Ok(())
    }
}

fn is_subscribed(path: &Path) -> bool {
    fs::read_to_string(path).is_ok_and(|value| value.trim() == "subscribed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_subscriptions_are_independent_and_can_be_revoked() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let colour_file = folder.path().join("markdown-colours");
        let edit_file = folder.path().join("edit-preview");
        let mut colours = Subscription {
            path: Some(colour_file.clone()),
            subscribed: false,
        };
        let mut edit = Subscription {
            path: Some(edit_file.clone()),
            subscribed: false,
        };

        assert!(!is_subscribed(&colour_file));
        assert!(!is_subscribed(&edit_file));
        edit.subscribe(true)?;
        assert!(is_subscribed(&edit_file));
        assert!(!is_subscribed(&colour_file));
        colours.subscribe(true)?;
        edit.subscribe(false)?;
        assert!(is_subscribed(&colour_file));
        assert!(!is_subscribed(&edit_file));
        Ok(())
    }
}
