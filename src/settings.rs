use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const SETTINGS_FOLDER: &str = "meccha kami";
const LEGACY_FILES: &[&str] = &[
    "theme",
    "markdown-colours",
    "edit-preview",
    "recent-workspaces",
    "startup-folder",
];
const MIGRATION_MARKER: &str = ".margin-imported";

fn local_app_data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

pub fn path(name: &str) -> Option<PathBuf> {
    local_app_data().map(|folder| folder.join(SETTINGS_FOLDER).join(name))
}

pub fn import_legacy() -> io::Result<()> {
    match local_app_data() {
        Some(folder) => import_legacy_from(&folder),
        None => Ok(()),
    }
}

fn import_legacy_from(folder: &Path) -> io::Result<()> {
    let legacy = folder.join("Margin");
    let settings = folder.join(SETTINGS_FOLDER);
    let marker = settings.join(MIGRATION_MARKER);
    if !legacy.is_dir() || marker.try_exists()? {
        return Ok(());
    }

    for name in LEGACY_FILES {
        let destination = settings.join(name);
        if destination.try_exists()? {
            continue;
        }
        let mut source = match fs::File::open(legacy.join(name)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        fs::create_dir_all(&settings)?;
        let mut staged = tempfile::NamedTempFile::new_in(&settings)?;
        io::copy(&mut source, &mut staged)?;
        // Another instance may have already imported or saved this setting.
        if let Err(error) = staged.persist_noclobber(&destination)
            && error.error.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(error.error);
        }
    }

    if settings.is_dir() {
        write(&marker, "imported")?;
    }
    Ok(())
}

pub fn write(path: &Path, value: &str) -> io::Result<()> {
    let folder = path
        .parent()
        .ok_or_else(|| io::Error::other("Invalid settings path"))?;
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    writeln!(file, "{value}")?;
    file.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_install_does_not_create_a_margin_folder() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        import_legacy_from(root.path())?;
        write(&root.path().join(SETTINGS_FOLDER).join("theme"), "light")?;
        assert!(!root.path().join("Margin").exists());
        Ok(())
    }

    #[test]
    fn imports_existing_settings_once_without_overwriting_new_ones() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let legacy = root.path().join("Margin");
        let settings = root.path().join(SETTINGS_FOLDER);
        for name in LEGACY_FILES {
            write(&legacy.join(name), name)?;
        }
        write(&settings.join("theme"), "light")?;

        import_legacy_from(root.path())?;
        for name in LEGACY_FILES {
            assert_eq!(fs::read_to_string(legacy.join(name))?.trim(), *name);
            let expected = if *name == "theme" { "light" } else { *name };
            assert_eq!(fs::read_to_string(settings.join(name))?.trim(), expected);
        }

        fs::remove_file(settings.join("recent-workspaces"))?;
        import_legacy_from(root.path())?;
        assert!(!settings.join("recent-workspaces").exists());
        Ok(())
    }
}
