use std::{
    fs, io,
    path::{Path, PathBuf},
};

use url::Url;

use crate::settings;

const MAX_RECENT: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Location {
    Folder(PathBuf),
    File(PathBuf),
}

impl Location {
    pub fn path(&self) -> &Path {
        match self {
            Self::Folder(path) | Self::File(path) => path,
        }
    }

    pub fn directory(&self) -> &Path {
        match self {
            Self::Folder(path) => path,
            Self::File(path) => path.parent().unwrap_or(path),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Folder(_) => "Folder",
            Self::File(_) => "File",
        }
    }
}

pub struct Recent {
    pub location: Location,
    pub last_page: Option<PathBuf>,
}

pub struct History {
    path: Option<PathBuf>,
    pub entries: Vec<Recent>,
    pub has_saved_history: bool,
}

impl History {
    pub fn load() -> Self {
        Self::read(settings::path("recent-workspaces"))
    }

    fn read(path: Option<PathBuf>) -> Self {
        let stored = path
            .as_deref()
            .and_then(|path| fs::read_to_string(path).ok());
        let entries = stored.as_deref().map_or_else(Vec::new, |data| {
            data.lines().filter_map(decode).take(MAX_RECENT).collect()
        });
        Self {
            path,
            entries,
            has_saved_history: stored.is_some(),
        }
    }

    pub fn last_page(&self, location: &Location) -> Option<&Path> {
        self.entries
            .iter()
            .find(|entry| entry.location == *location)?
            .last_page
            .as_deref()
    }

    pub fn remember(&mut self, location: Location, page: Option<&Path>) -> io::Result<()> {
        let last_page = match location {
            Location::Folder(_) => page.map(Path::to_owned),
            Location::File(_) => None,
        };
        self.entries.retain(|entry| entry.location != location);
        self.entries.insert(
            0,
            Recent {
                location,
                last_page,
            },
        );
        self.entries.truncate(MAX_RECENT);
        let Some(path) = &self.path else {
            return Ok(());
        };
        let contents = self
            .entries
            .iter()
            .filter_map(encode)
            .collect::<Vec<_>>()
            .join("\n");
        settings::write(path, &contents)?;
        self.has_saved_history = true;
        Ok(())
    }
}

// File URLs encode whitespace and punctuation, so each entry fits on one line
// and paths round-trip without using a fragile delimiter inside the path.
fn encode(entry: &Recent) -> Option<String> {
    let kind = match entry.location {
        Location::Folder(_) => "folder",
        Location::File(_) => "file",
    };
    let target = Url::from_file_path(entry.location.path()).ok()?;
    let page = entry
        .last_page
        .as_deref()
        .and_then(|page| Url::from_file_path(page).ok());
    Some(format!(
        "{kind}\t{target}\t{}",
        page.as_ref().map_or("", Url::as_str)
    ))
}

fn decode(line: &str) -> Option<Recent> {
    let [kind, target, page]: [&str; 3] = line.split('\t').collect::<Vec<_>>().try_into().ok()?;
    let target = Url::parse(target).ok()?.to_file_path().ok()?;
    let location = match kind {
        "folder" => Location::Folder(target),
        "file" => Location::File(target),
        _ => return None,
    };
    let last_page = Url::parse(page)
        .ok()
        .and_then(|url| url.to_file_path().ok());
    Some(Recent {
        location,
        last_page,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_and_file_history_survives_restart_and_keeps_the_last_page() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let storage = dir.path().join("workspaces");
        let folder_path = dir.path().join("Technical notes #1");
        let file_path = folder_path.join("Page & °C.md");
        let folder = Location::Folder(folder_path);
        let file = Location::File(file_path.clone());

        let mut history = History::read(Some(storage.clone()));
        assert!(!history.has_saved_history);
        history.remember(folder.clone(), Some(&file_path))?;
        history.remember(file.clone(), None)?;
        history.remember(folder.clone(), Some(&file_path))?;

        let loaded = History::read(Some(storage));
        assert!(loaded.has_saved_history);
        assert_eq!(loaded.entries.len(), 2);
        assert_eq!(loaded.entries[0].location, folder);
        assert_eq!(loaded.entries[1].location, file);
        assert_eq!(loaded.last_page(&folder), Some(file_path.as_path()));
        assert_eq!(loaded.last_page(&file), None);
        Ok(())
    }
}
