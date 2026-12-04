use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read},
    path::{Component, Path, PathBuf},
    process::Command,
};

use eframe::egui::{Context, Id, Modal, RichText, ScrollArea};
use serde::Deserialize;

use crate::{highlight::Palette, preview_edit::PreviewActions, settings};

const API_VERSION: u32 = 1;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    id: String,
    name: String,
    author: String,
    version: String,
    api_version: u32,
    #[serde(default)]
    description: String,
    syntax: Option<Palette>,
    preview_edit: Option<PreviewActions>,
    #[serde(default)]
    commands: Vec<CommandSpec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommandSpec {
    id: String,
    title: String,
    insert_markdown: String,
}

struct Plugin {
    manifest: Manifest,
    enabled: bool,
    commands: Vec<(String, String)>,
}

pub struct Plugins {
    folder: Option<PathBuf>,
    states: Option<PathBuf>,
    plugins: Vec<Plugin>,
    problems: Vec<String>,
    open: bool,
    error: Option<String>,
}

#[derive(Default)]
pub struct Outcome {
    pub changed: bool,
    pub insertion: Option<String>,
}

impl Plugins {
    pub fn new() -> Self {
        let mut catalog = Self {
            folder: settings::path("plugins"),
            states: settings::path("plugin-state"),
            plugins: Vec::new(),
            problems: Vec::new(),
            open: false,
            error: None,
        };
        catalog.reload();
        catalog
    }

    pub fn open(&mut self) {
        self.open = true;
    }

    pub fn palette(&self) -> Option<&Palette> {
        self.enabled()
            .find_map(|plugin| plugin.manifest.syntax.as_ref())
    }

    pub fn preview_actions(&self) -> Option<&PreviewActions> {
        self.enabled()
            .find_map(|plugin| plugin.manifest.preview_edit.as_ref())
    }

    fn enabled(&self) -> impl Iterator<Item = &Plugin> {
        self.plugins.iter().filter(|plugin| plugin.enabled)
    }

    fn reload(&mut self) {
        self.error = None;
        let Some(folder) = &self.folder else {
            self.error = Some("Local settings folder unavailable.".into());
            return;
        };
        match discover(folder, self.states.as_deref()) {
            Ok((plugins, problems)) => {
                self.plugins = plugins;
                self.problems = problems;
            }
            Err(error) => {
                self.plugins.clear();
                self.problems.clear();
                self.error = Some(format!("Could not read the plugins folder. {error}"));
            }
        }
    }

    pub fn show(&mut self, ctx: &Context, has_document: bool) -> Outcome {
        let mut result = Outcome::default();
        if !self.open {
            return result;
        }
        let dialog = Modal::new(Id::new("plugins-catalog")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 45.0).clamp(240.0, 480.0));
            ui.heading("Plugins");
            ui.horizontal(|ui| {
                if ui.button("Open plugins folder").clicked() {
                    self.error = open_folder(self.folder.as_deref())
                        .err()
                        .map(|error| format!("Could not open the plugins folder. {error}"));
                }
                if ui.button("Reload plugins").clicked() {
                    self.reload();
                    result.changed = true;
                }
                if ui.button("Close").clicked() {
                    self.open = false;
                }
            });
            if let Some(error) = &self.error {
                ui.label(RichText::new(error).color(ui.visuals().warn_fg_color));
            }
            ui.hyperlink_to(
                "Get plugins",
                "https://github.com/EthanSmallwood/meccha-kami/tree/main/plugins",
            );
            ui.separator();
            ScrollArea::vertical()
                .max_height((ctx.content_rect().height() * 0.6).max(100.0))
                .show(ui, |ui| {
                    if self.plugins.is_empty() && self.problems.is_empty() {
                        ui.label("No plugins installed. Copy a plugin folder here and reload.");
                    }
                    for plugin in &mut self.plugins {
                        ui.push_id(&plugin.manifest.id, |ui| {
                            ui.strong(&plugin.manifest.name);
                            ui.weak(format!(
                                "{} · {}",
                                plugin.manifest.version, plugin.manifest.author
                            ));
                            if !plugin.manifest.description.is_empty() {
                                ui.label(&plugin.manifest.description);
                            }
                            let label = if plugin.enabled { "Disable" } else { "Enable" };
                            if ui.button(label).clicked() {
                                match set_enabled(
                                    self.states.as_deref(),
                                    &plugin.manifest.id,
                                    !plugin.enabled,
                                ) {
                                    Ok(()) => {
                                        plugin.enabled = !plugin.enabled;
                                        self.error = None;
                                        result.changed = true;
                                    }
                                    Err(error) => {
                                        self.error = Some(format!(
                                            "Could not update {}. {error}",
                                            plugin.manifest.name
                                        ))
                                    }
                                }
                            }
                            if plugin.enabled {
                                for (title, text) in &plugin.commands {
                                    if ui
                                        .add_enabled(has_document, eframe::egui::Button::new(title))
                                        .clicked()
                                    {
                                        result.insertion = Some(text.clone());
                                        self.open = false;
                                    }
                                }
                            }
                            ui.separator();
                        });
                    }
                    for problem in &self.problems {
                        ui.label(RichText::new(problem).color(ui.visuals().warn_fg_color));
                    }
                });
        });
        if dialog.should_close() {
            self.open = false;
        }
        result
    }
}

fn open_folder(folder: Option<&Path>) -> io::Result<()> {
    let folder = folder.ok_or_else(|| io::Error::other("Local settings folder unavailable"))?;
    fs::create_dir_all(folder)?;
    let opener = if cfg!(target_os = "windows") {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Command::new(opener).arg(folder).spawn()?;
    Ok(())
}

fn discover(folder: &Path, states: Option<&Path>) -> io::Result<(Vec<Plugin>, Vec<String>)> {
    let root = match folder.canonicalize() {
        Ok(root) => root,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok((Vec::new(), Vec::new()));
        }
        Err(error) => return Err(error),
    };
    let mut candidates = BTreeMap::<String, Vec<(String, Plugin)>>::new();
    let mut problems = Vec::new();
    for entry in root.read_dir()? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let label = entry.file_name().to_string_lossy().into_owned();
        let directory = entry.path().canonicalize();
        let plugin = directory.and_then(|directory| {
            if directory.parent() != Some(root.as_path()) {
                return Err(io::Error::other(
                    "Plugin folder resolves outside the plugins directory",
                ));
            }
            load(&directory, states)
        });
        match plugin {
            Ok(plugin) => candidates
                .entry(plugin.manifest.id.clone())
                .or_default()
                .push((label, plugin)),
            Err(error) => problems.push(format!("{label}: {error}")),
        }
    }
    let mut plugins = Vec::new();
    for (id, mut entries) in candidates {
        if entries.len() == 1 {
            plugins.push(entries.pop().unwrap().1);
        } else {
            for (label, _) in entries {
                problems.push(format!("{label}: duplicate plugin ID {id}"));
            }
        }
    }
    problems.sort();
    Ok((plugins, problems))
}

fn load(folder: &Path, states: Option<&Path>) -> io::Result<Plugin> {
    let manifest: Manifest =
        toml::from_str(&read_asset(folder, "plugin.toml", 64 * 1024)?).map_err(io::Error::other)?;
    if manifest.api_version != API_VERSION {
        return Err(io::Error::other(format!(
            "Unsupported plugin API {}",
            manifest.api_version
        )));
    }
    if !valid_id(&manifest.id)
        || [&manifest.name, &manifest.author, &manifest.version]
            .iter()
            .any(|value| value.trim().is_empty())
    {
        return Err(io::Error::other(
            "Provide a valid ID, name, author and version",
        ));
    }
    if manifest.syntax.is_none() && manifest.preview_edit.is_none() && manifest.commands.is_empty()
    {
        return Err(io::Error::other("Plugin has no contributions"));
    }
    if manifest
        .preview_edit
        .as_ref()
        .is_some_and(|actions| !actions.is_valid())
    {
        return Err(io::Error::other(
            "Preview editing needs a target label and an activation method",
        ));
    }
    let mut ids = BTreeSet::new();
    let mut commands = Vec::new();
    for command in &manifest.commands {
        if !valid_id(&command.id) || !ids.insert(&command.id) || command.title.trim().is_empty() {
            return Err(io::Error::other("Command needs a unique ID and title"));
        }
        commands.push((
            command.title.clone(),
            read_asset(folder, &command.insert_markdown, 256 * 1024)?,
        ));
    }
    let enabled = states.is_some_and(|states| is_enabled(states, &manifest.id));
    Ok(Plugin {
        manifest,
        enabled,
        commands,
    })
}

fn valid_id(id: &str) -> bool {
    (1..=96).contains(&id.len())
        && id.split('.').all(|segment| {
            !segment.is_empty()
                && segment.bytes().all(|character| {
                    character.is_ascii_lowercase()
                        || character.is_ascii_digit()
                        || character == b'-'
                })
        })
}

fn read_asset(folder: &Path, relative: &str, max_bytes: u64) -> io::Result<String> {
    let path = Path::new(relative);
    if relative.is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(io::Error::other("Expected a path inside the plugin folder"));
    }
    let path = folder.join(path).canonicalize()?;
    if !path.starts_with(folder) || !path.is_file() {
        return Err(io::Error::other(
            "Plugin asset resolves outside its folder or is not a file",
        ));
    }
    let mut value = String::new();
    File::open(path)?
        .take(max_bytes + 1)
        .read_to_string(&mut value)?;
    if value.len() as u64 > max_bytes {
        return Err(io::Error::other("Plugin asset is too large"));
    }
    Ok(value)
}

fn state_path(folder: &Path, id: &str) -> PathBuf {
    folder.join(format!("plugin-{id}.txt"))
}

fn is_enabled(folder: &Path, id: &str) -> bool {
    match fs::read_to_string(state_path(folder, id)) {
        Ok(value) => value.trim() == "enabled",
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let legacy_name = match id {
                "meccha-kami.markdown-colours" => "markdown-colours",
                "meccha-kami.edit-preview" => "edit-preview",
                _ => return false,
            };
            folder.parent().is_some_and(|settings| {
                fs::read_to_string(settings.join(legacy_name))
                    .is_ok_and(|value| value.trim() == "subscribed")
            })
        }
        Err(_) => false,
    }
}

fn set_enabled(folder: Option<&Path>, id: &str, enabled: bool) -> io::Result<()> {
    let folder = folder.ok_or_else(|| io::Error::other("Local settings folder unavailable"))?;
    settings::write(
        &state_path(folder, id),
        if enabled { "enabled" } else { "disabled" },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(id: &str, contribution: &str) -> String {
        format!(
            "id = \"{id}\"\nname = \"Test plugin\"\nauthor = \"Example\"\nversion = \"1.0.0\"\napi_version = 1\n{contribution}"
        )
    }

    #[test]
    fn discovers_disabled_plugins_and_retains_preferences() -> io::Result<()> {
        let settings = tempfile::tempdir()?;
        let states = settings.path().join("plugin-state");
        let folder = settings.path().join("plugins");
        let colour = folder.join("colours");
        let preview = folder.join("preview");
        settings::write(&settings.path().join("markdown-colours"), "subscribed")?;
        settings::write(
            &colour.join("plugin.toml"),
            &manifest(
                "meccha-kami.markdown-colours",
                r#"
[syntax]
link = "link"
marker = "muted"
heading = { rgb = { light = [98, 49, 128], dark = [214, 182, 245] } }
"#,
            ),
        )?;
        settings::write(
            &preview.join("plugin.toml"),
            &manifest(
                "example.preview",
                r#"
[preview_edit]
table_cell = "Edit a cell"
enter = true
"#,
            ),
        )?;
        let (plugins, problems) = discover(&folder, Some(&states))?;
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(plugins.len(), 2);
        assert!(!plugins[0].enabled);
        assert!(plugins[0].manifest.preview_edit.is_some());
        assert!(plugins[1].enabled);
        assert!(plugins[1].manifest.syntax.is_some());
        set_enabled(Some(&states), "meccha-kami.markdown-colours", false)?;
        let (plugins, _) = discover(&folder, Some(&states))?;
        assert!(!plugins[1].enabled);
        Ok(())
    }

    #[test]
    fn validates_assets_and_reports_all_duplicate_ids() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        for (directory, id, asset) in [
            ("one", "example.duplicate", "snippet.md"),
            ("two", "example.duplicate", "snippet.md"),
            ("valid", "example.snippet", "snippet.md"),
            ("outside", "example.outside", "../secret.md"),
        ] {
            let package = folder.path().join(directory);
            let command = format!(
                "[[commands]]\nid = \"insert\"\ntitle = \"Insert\"\ninsert_markdown = \"{asset}\""
            );
            settings::write(&package.join("plugin.toml"), &manifest(id, &command))?;
            fs::write(package.join("snippet.md"), "# Checklist\n")?;
        }
        fs::write(folder.path().join("secret.md"), "outside the package")?;
        let (plugins, problems) = discover(folder.path(), None)?;
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].commands[0].1, "# Checklist\n");
        assert_eq!(problems.len(), 3);
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("inside the plugin folder"))
        );
        assert_eq!(
            problems
                .iter()
                .filter(|problem| problem.contains("duplicate plugin ID"))
                .count(),
            2
        );
        Ok(())
    }
}
