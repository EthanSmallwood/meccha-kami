use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub fn path(name: &str) -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|folder| PathBuf::from(folder).join("Margin").join(name))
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
