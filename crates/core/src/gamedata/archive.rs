//! The game's `simp` archive (`data/levels.package`): a header, the files back to back and a `toc!`
//! table at the end. Only the table is held in
//! memory; a file is read from disk when asked for.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::bytes::Reader;

#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("cannot open {path}: {source}")]
    Open { path: PathBuf, source: std::io::Error },
    #[error("read error in {path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    #[error("{path} is not a simp archive ({what})")]
    Format { path: PathBuf, what: String },
    #[error("{path} has no file {name}")]
    NoFile { path: PathBuf, name: String },
}

#[derive(Debug, Clone, Copy)]
pub struct ArchiveEntry {
    pub offset: u64,
    pub size: u64,
}

pub struct Archive {
    path: PathBuf,
    file: std::sync::Mutex<File>,
    pub files: BTreeMap<String, ArchiveEntry>,
}

const HEADER_SIZE: usize = 0x18;

impl Archive {
    pub fn open(path: &Path) -> Result<Archive, ArchiveError> {
        let mut file = File::open(path).map_err(|source| ArchiveError::Open { path: path.to_path_buf(), source })?;
        let io = |source| ArchiveError::Io { path: path.to_path_buf(), source };
        let format = |what: &str| ArchiveError::Format { path: path.to_path_buf(), what: what.to_string() };
        let mut header = [0u8; HEADER_SIZE];
        file.read_exact(&mut header).map_err(io)?;
        if &header[0..4] != b"simp" {
            return Err(format("bad magic"));
        }
        let toc_offset = u64::from_le_bytes(header[0x10..0x18].try_into().unwrap());
        let length = file.metadata().map_err(io)?.len();
        if toc_offset >= length {
            return Err(format("table offset past the end"));
        }
        file.seek(SeekFrom::Start(toc_offset)).map_err(io)?;
        let mut table = Vec::new();
        file.read_to_end(&mut table).map_err(io)?;
        let mut reader = Reader::new(&table);
        let read = |e: crate::bytes::ReadError| ArchiveError::Format { path: path.to_path_buf(), what: e.to_string() };
        if reader.str(4).map_err(read)? != "toc!" {
            return Err(format("bad table magic"));
        }
        reader.skip(4).map_err(read)?;
        let count = reader.n64().map_err(read)?;
        reader.skip(0x40 - 16).map_err(read)?;
        let mut files = BTreeMap::new();
        for _ in 0..count {
            let name_length = reader.u32().map_err(read)? as usize;
            let name = reader.str(name_length).map_err(read)?;
            reader.skip(1).map_err(read)?;
            let size = reader.n64().map_err(read)? as u64;
            let offset = reader.n64().map_err(read)? as u64;
            files.insert(name, ArchiveEntry { offset, size });
        }
        Ok(Archive { path: path.to_path_buf(), file: std::sync::Mutex::new(file), files })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn has(&self, name: &str) -> bool {
        self.files.contains_key(name)
    }

    /// The bytes of one file of the archive.
    pub fn read(&self, name: &str) -> Result<Vec<u8>, ArchiveError> {
        let entry =
            *self.files.get(name).ok_or_else(|| ArchiveError::NoFile { path: self.path.clone(), name: name.to_string() })?;
        let io = |source| ArchiveError::Io { path: self.path.clone(), source };
        let mut file = self.file.lock().unwrap();
        file.seek(SeekFrom::Start(entry.offset)).map_err(io)?;
        let mut bytes = vec![0u8; entry.size as usize];
        file.read_exact(&mut bytes).map_err(io)?;
        Ok(bytes)
    }
}
