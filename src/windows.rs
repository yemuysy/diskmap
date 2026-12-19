//! Handle-based enumeration of local Windows volumes with extended file IDs.
use super::{invalid, Entry, Id, Next};
use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io,
    mem::{offset_of, size_of},
    os::windows::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
};
use windows_sys::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE};
use windows_sys::Win32::{Foundation::ERROR_NO_MORE_FILES, Storage::FileSystem::*};

pub(super) struct Dir {
    pub id: Id,
    path: PathBuf,
    file: File,
    volume: u64,
    buffer: Vec<u8>,
    next: Option<usize>,
    // Exclude delete sharing on each selected ancestor for this scan only.
    _parents: Vec<File>,
}

fn handle(path: &Path, enumerate: bool) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | if enumerate { FILE_LIST_DIRECTORY } else { 0 })
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let m = file.metadata()?;
    if !m.is_dir() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(invalid());
    }
    Ok(file)
}

impl Dir {
    fn open(path: PathBuf, parents: Vec<File>) -> io::Result<Self> {
        let file = handle(&path, true)?;
        let mut info = FILE_ID_INFO::default();
        // SAFETY: the handle is live and 'info' is writable for the exact ABI size.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileIdInfo,
                (&mut info as *mut FILE_ID_INFO).cast(),
                size_of::<FILE_ID_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let id = u128::from_le_bytes(info.FileId.Identifier);
        if id == 0 {
            return Err(invalid());
        }
        Ok(Self {
            id,
            path,
            file,
            volume: info.VolumeSerialNumber,
            buffer: vec![0; 64 * 1024],
            next: None,
            _parents: parents,
        })
    }
    pub fn root(path: &Path) -> io::Result<Self> {
        let mut parts = path.components();
        let Some(Component::Prefix(p)) = parts.next() else {
            return Err(invalid());
        };
        let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = p.kind() else {
            return Err(invalid());
        };
        let drive = [u16::from(letter), 58, 92, 0];
        // SAFETY: a NUL-terminated UTF-16 drive root, live for this call.
        let kind = unsafe { GetDriveTypeW(drive.as_ptr()) };
        if !matches!(kind, DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_RAMDISK) {
            return Err(invalid());
        }
        if parts.next() != Some(Component::RootDir) {
            return Err(invalid());
        }
        let mut full = PathBuf::from(p.as_os_str());
        full.push(r"\");
        let mut parents = Vec::new();
        for component in parts {
            let Component::Normal(name) = component else {
                return Err(invalid());
            };
            if parents.len() >= 256 {
                return Err(invalid());
            }
            parents.push(handle(&full, false)?);
            full.push(name);
        }
        Self::open(full, parents)
    }
    pub fn child(&self, entry: &Entry) -> io::Result<Self> {
        let next = Self::open(self.path.join(&entry.name), vec![])?;
        if next.id != entry.id || next.volume != self.volume {
            return Err(invalid());
        }
        Ok(next)
    }
    pub fn next(&mut self) -> io::Result<Option<Next>> {
        loop {
            let pos = if let Some(offset) = self.next.take() {
                offset
            } else {
                // SAFETY: buffer is a writable allocation of the supplied size.
                let ok = unsafe {
                    GetFileInformationByHandleEx(
                        self.file.as_raw_handle(),
                        FileIdExtdDirectoryInfo,
                        self.buffer.as_mut_ptr().cast(),
                        self.buffer.len() as u32,
                    )
                };
                if ok == 0 {
                    let e = io::Error::last_os_error();
                    if e.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
                        return Ok(None);
                    }
                    return Err(e);
                }
                0
            };
            let bytes = self.buffer.get(pos..).ok_or_else(invalid)?;
            if bytes.len() < size_of::<FILE_ID_EXTD_DIR_INFO>() {
                return Err(invalid());
            }
            // SAFETY: checked the fixed portion, unaligned reads are allowed.
            // This structure contains only integers and fixed integer arrays.
            let item = unsafe {
                bytes
                    .as_ptr()
                    .cast::<FILE_ID_EXTD_DIR_INFO>()
                    .read_unaligned()
            };
            let start = offset_of!(FILE_ID_EXTD_DIR_INFO, FileName);
            let count = item.FileNameLength as usize;
            if count == 0 || count > bytes.len() - start || !count.is_multiple_of(2) {
                return Err(invalid());
            }
            if item.NextEntryOffset != 0 {
                let step = item.NextEntryOffset as usize;
                if step < start + count || step >= bytes.len() {
                    return Err(invalid());
                }
                self.next = Some(pos + step);
            }
            let raw = &bytes[start..start + count];
            if raw == b".\0" || raw == b".\0.\0" {
                continue;
            }
            if item.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Ok(Some(Next::Skipped));
            }
            let name: Vec<u16> = raw
                .as_chunks::<2>()
                .0
                .iter()
                .map(|n| u16::from_le_bytes([n[0], n[1]]))
                .collect();
            if name.iter().any(|n| matches!(n, 0 | 47 | 58 | 92)) {
                return Ok(Some(Next::Unreadable));
            }
            let id = u128::from_le_bytes(item.FileId.Identifier);
            if id == 0 {
                return Ok(Some(Next::Unreadable));
            }
            let dir = item.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0;
            let (logical, allocated) = if dir {
                (0, 0)
            } else {
                let (Ok(a), Ok(b)) = (
                    u64::try_from(item.EndOfFile),
                    u64::try_from(item.AllocationSize),
                ) else {
                    return Ok(Some(Next::Unreadable));
                };
                (a, b)
            };
            return Ok(Some(Next::Item(Entry {
                name: OsString::from_wide(&name),
                id,
                dir,
                logical,
                allocated,
            })));
        }
    }
}
