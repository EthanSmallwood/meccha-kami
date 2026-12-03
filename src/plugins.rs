use std::{
    fs, io,
    path::{Path, PathBuf},
};

use eframe::egui::{Context, Id, Modal, RichText};

use crate::settings;

pub struct Plugins {
    path: Option<PathBuf>,
    subscribed: bool,
    open: bool,
    error: Option<String>,
}

impl Plugins {
    pub fn new() -> Self {
        let path = settings::path("markdown-colours");
        let subscribed = path.as_deref().is_some_and(is_subscribed);
        Self {
            path,
            subscribed,
            open: false,
            error: None,
        }
    }

    pub fn open(&mut self) {
        self.open = true;
    }

    pub fn markdown_colours(&self) -> bool {
        self.subscribed
    }

    pub fn show(&mut self, ctx: &Context) -> bool {
        if !self.open {
            return false;
        }
        let mut changed = false;
        let dialog = Modal::new(Id::new("plugins-catalog")).show(ctx, |ui| {
            ui.set_width(385.0);
            ui.heading("Plugins");
            ui.separator();
            ui.label(RichText::new("Markdown Colours").strong());
            ui.label("Highlights headings, links, code and Markdown formatting as you type.");
            ui.horizontal(|ui| {
                let (action, status) = if self.subscribed {
                    ("Unsubscribe", "Subscribed")
                } else {
                    ("Subscribe", "Available")
                };
                if ui.button(action).clicked() {
                    match self.subscribe(!self.subscribed) {
                        Ok(()) => {
                            changed = true;
                            self.error = None;
                        }
                        Err(error) => {
                            self.error = Some(format!("Could not save the subscription. {error}"))
                        }
                    }
                }
                ui.label(RichText::new(status).weak());
            });
            if let Some(error) = &self.error {
                ui.label(RichText::new(error).color(ui.visuals().warn_fg_color));
            }
            ui.separator();
            if ui.button("Close").clicked() {
                self.open = false;
            }
        });
        if dialog.should_close() {
            self.open = false;
        }
        changed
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
    fn subscription_is_opt_in_and_can_be_revoked() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("Margin").join("markdown-colours");
        let mut plugins = Plugins {
            path: Some(file.clone()),
            subscribed: false,
            open: false,
            error: None,
        };
        assert!(!is_subscribed(&file));
        plugins.subscribe(true)?;
        assert!(plugins.markdown_colours());
        assert!(is_subscribed(&file));
        plugins.subscribe(false)?;
        assert!(!plugins.markdown_colours());
        assert!(!is_subscribed(&file));
        Ok(())
    }
}
