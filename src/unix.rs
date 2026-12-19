use super::{invalid, Entry, Id, Next};
use rustix::fs::{self, AtFlags, FileType, Mode, OFlags, Stat};
use std::{
    ffi::OsString,
    io,
    os::unix::ffi::OsStringExt,
    path::{Component, Path},
};

pub(super) struct Dir {
    stream: fs::Dir,
    pub id: Id,
    device: u64,
}
fn key(s: &Stat) -> Id {
    ((s.st_dev as Id) << 64) | s.st_ino as Id
}
const OPEN: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

impl Dir {
    fn open(fd: rustix::fd::OwnedFd) -> io::Result<Self> {
        let m = fs::fstat(&fd)?;
        Ok(Self {
            id: key(&m),
            device: m.st_dev as _,
            stream: fs::Dir::new(fd)?,
        })
    }
    pub fn root(path: &Path) -> io::Result<Self> {
        let mut fd = fs::open("/", OPEN, Mode::empty())?;
        for component in path.components() {
            match component {
                Component::RootDir => (),
                Component::Normal(n) => fd = fs::openat(&fd, n, OPEN, Mode::empty())?,
                _ => return Err(invalid()),
            }
        }
        Self::open(fd)
    }
    pub fn child(&self, entry: &Entry) -> io::Result<Self> {
        let fd = fs::openat(
            self.stream.fd()?,
            entry.name.as_os_str(),
            OPEN,
            Mode::empty(),
        )?;
        let dir = Self::open(fd)?;
        if dir.id != entry.id {
            return Err(invalid());
        }
        Ok(dir)
    }
    pub fn next(&mut self) -> io::Result<Option<Next>> {
        while let Some(item) = self.stream.read() {
            let item = item?;
            let name = item.file_name();
            if matches!(name.to_bytes(), b"." | b"..") {
                continue;
            }
            let Ok(m) = fs::statat(self.stream.fd()?, name, AtFlags::SYMLINK_NOFOLLOW) else {
                return Ok(Some(Next::Unreadable));
            };
            let dir = match FileType::from_raw_mode(m.st_mode) {
                FileType::Directory => true,
                FileType::RegularFile => false,
                _ => return Ok(Some(Next::Skipped)),
            };
            if u128::from(m.st_dev) != u128::from(self.device) {
                return Ok(Some(Next::Skipped));
            }
            let (logical, allocated) = if dir {
                (0, 0)
            } else {
                let Ok(logical) = u64::try_from(m.st_size) else {
                    return Ok(Some(Next::Unreadable));
                };
                let Ok(blocks) = u64::try_from(m.st_blocks) else {
                    return Ok(Some(Next::Unreadable));
                };
                (logical, blocks.checked_mul(512).ok_or_else(invalid)?)
            };
            return Ok(Some(Next::Item(Entry {
                name: OsString::from_vec(name.to_bytes().to_vec()),
                id: key(&m),
                dir,
                logical,
                allocated,
            })));
        }
        Ok(None)
    }
}
