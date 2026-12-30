//! Bounded JSONL cursor. Incomplete lines stay on disk, including split UTF-8.
//! A 96-byte anchor detects truncate-and-regrow on the original file identity.
use super::{projection, Kind};
use serde_json::Value;
use std::{
    fs::{File, Metadata, OpenOptions},
    io::{self, Read, Seek, SeekFrom},
    path::Path,
    time::SystemTime,
};

pub(super) const BUDGET: u64 = 512 * 1024;
const MAX_LINE: u64 = 2 * 1024 * 1024;
const ANCHOR: u64 = 96;

#[derive(Clone, Default)]
pub(super) struct Cursor {
    pub offset: u64,
    pub history_end: u64,
    pub initial: bool,
    line_start: u64,
    skip: bool,
    anchor: Vec<u8>,
    version: Option<Version>,
}
#[derive(Clone, PartialEq)]
pub(super) struct Version {
    identity: (u64, u64),
    len: u64,
    modified: Option<SystemTime>,
    changed: i128,
}
pub(super) fn version(meta: &Metadata) -> Version {
    #[cfg(unix)]
    let (identity, changed) = {
        use std::os::unix::fs::MetadataExt;
        (
            (meta.dev(), meta.ino()),
            meta.ctime() as i128 * 1_000_000_000 + meta.ctime_nsec() as i128,
        )
    };
    #[cfg(windows)]
    let (identity, changed) = {
        use std::os::windows::fs::MetadataExt;
        ((meta.creation_time(), 0), meta.last_write_time() as i128)
    };
    Version {
        identity,
        changed,
        len: meta.len(),
        modified: meta.modified().ok(),
    }
}

pub(super) fn read(file: &mut File, start: u64, end: u64) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; (end - start) as usize];
    file.seek(SeekFrom::Start(start))?;
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

pub(super) fn open_plain(path: &Path) -> io::Result<(File, Metadata)> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let actual = file.metadata()?;
    if !actual.is_file() || !super::plain(&actual) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok((file, actual))
}

pub(super) struct Batch {
    pub reset: bool,
    pub records: Vec<(u64, Value)>,
}

impl Cursor {
    pub fn new(offset: u64, skip: bool, history_end: u64) -> Self {
        Self {
            offset,
            line_start: offset,
            skip,
            history_end,
            initial: true,
            ..Default::default()
        }
    }
    pub fn unchanged(&self, meta: &Metadata) -> bool {
        self.offset == meta.len() && self.version.as_ref() == Some(&version(meta))
    }
    pub fn scan(
        &mut self,
        path: &Path,
        kind: Kind,
        budget: u64,
        meta: &Metadata,
    ) -> io::Result<Option<Batch>> {
        if self.unchanged(meta) {
            return Ok(None);
        }
        let (mut file, actual) = open_plain(path)?;
        let stamp = version(&actual);
        let mut next = self.clone();
        let reset = next.offset > stamp.len
            || next
                .version
                .as_ref()
                .is_some_and(|v| v.identity != stamp.identity)
            || (!next.anchor.is_empty()
                && read(&mut file, next.offset.saturating_sub(ANCHOR), next.offset)?
                    != next.anchor);
        if reset {
            next = Self::default();
        }
        let start = next.offset;
        let end = stamp.len.min(start.saturating_add(budget));
        let bytes = read(&mut file, start, end)?;
        let mut records = Vec::new();
        for (i, byte) in bytes.iter().enumerate() {
            if *byte != b'\n' {
                continue;
            }
            let stop = start + i as u64;
            if !next.skip && stop - next.line_start <= MAX_LINE {
                let prefix;
                let line = if next.line_start < start {
                    prefix = read(&mut file, next.line_start, stop)?;
                    prefix.as_slice()
                } else {
                    &bytes[(next.line_start - start) as usize..i]
                };
                if let Some(record) = projection::project(kind, line, stop < next.history_end) {
                    records.push((stop + 1, record));
                }
            }
            next.skip = false;
            next.line_start = stop + 1;
        }
        next.offset = end;
        next.initial = false;
        if next.anchor.is_empty() && start > 0 && (bytes.len() as u64) < ANCHOR {
            next.anchor = read(&mut file, end.saturating_sub(ANCHOR), end)?;
        } else {
            let keep = (ANCHOR as usize).saturating_sub(bytes.len());
            next.anchor.drain(..next.anchor.len().saturating_sub(keep));
            next.anchor
                .extend_from_slice(&bytes[bytes.len().saturating_sub(ANCHOR as usize)..]);
        }
        next.version = Some(stamp);
        *self = next;
        Ok(Some(Batch { reset, records }))
    }
}
