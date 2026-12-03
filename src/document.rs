use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub struct Document {
    pub text: String,
    saved: String,
    disk_bytes: Vec<u8>,
    crlf: bool,
    bom: bool,
}

impl Document {
    pub fn open(path: &Path) -> io::Result<Self> {
        let disk_bytes = fs::read(path)?;
        let bom = disk_bytes.starts_with(b"\xef\xbb\xbf");
        let source = std::str::from_utf8(&disk_bytes[if bom { 3 } else { 0 }..])
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let crlf = source.contains("\r\n") && !source.replace("\r\n", "").contains('\n');
        let text = if crlf {
            source.replace("\r\n", "\n")
        } else {
            source.to_owned()
        };
        Ok(Self {
            saved: text.clone(),
            text,
            disk_bytes,
            crlf,
            bom,
        })
    }

    pub fn is_dirty(&self) -> bool {
        self.text != self.saved
    }

    pub fn save(&mut self, path: &Path) -> io::Result<()> {
        if !self.is_dirty() {
            return Ok(());
        }
        let mut bytes = Vec::new();
        if self.bom {
            bytes.extend_from_slice(b"\xef\xbb\xbf");
        }
        if self.crlf {
            bytes.extend_from_slice(
                self.text
                    .replace("\r\n", "\n")
                    .replace('\n', "\r\n")
                    .as_bytes(),
            );
        } else {
            bytes.extend_from_slice(self.text.as_bytes());
        }

        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing parent folder"))?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        if fs::read(path)? != self.disk_bytes {
            return Err(io::Error::other(
                "File changed on disk. Copy your draft before reopening the file.",
            ));
        }
        temp.persist(path)?;
        self.disk_bytes = bytes;
        self.saved.clone_from(&self.text);
        Ok(())
    }
}

pub fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown")
        })
}

pub fn find_pages(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut pages = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if !entry.file_name().to_string_lossy().starts_with('.') {
                pages.extend(find_pages(&entry.path())?);
            }
        } else if kind.is_file() && is_markdown(&entry.path()) {
            pages.push(entry.path());
        }
    }
    pages.sort_by_cached_key(|path| {
        let root_home = path.parent() == Some(folder)
            && path
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("Home.md"));
        (!root_home, path.to_string_lossy().to_lowercase())
    });
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_preserves_bom_and_crlf_and_rejects_external_changes() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("draft.md");
        fs::write(&path, b"\xef\xbb\xbf# Start\r\n")?;
        let mut doc = Document::open(&path)?;

        assert_eq!(doc.text, "# Start\n");
        doc.text.push_str("\nSecond line\n");
        doc.save(&path)?;
        assert_eq!(
            fs::read(&path)?,
            b"\xef\xbb\xbf# Start\r\n\r\nSecond line\r\n"
        );
        assert!(!doc.is_dirty());

        fs::write(&path, "Another writer\n")?;
        doc.text.push_str("Draft");
        assert!(doc.save(&path).is_err());
        assert_eq!(fs::read_to_string(&path)?, "Another writer\n");
        assert!(doc.is_dirty());
        Ok(())
    }
}
