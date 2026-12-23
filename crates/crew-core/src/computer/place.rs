//! One file in a folder that is held open. The folder is reached one part at a time without
//! following a link, and the file is read, made and swapped relative to it, so that nothing put in
//! the way afterwards can send a write elsewhere.

/// The most of a file that is read to tell whether it changed.
pub(super) const LARGEST: u64 = 1_000_000;
const MOVED: &str = "The folder was changed or is a link, so nothing was written.";

#[cfg(unix)]
mod open {
    use std::ffi::OsString;
    use std::fs::{File, Permissions};
    use std::io::{ErrorKind, Read, Write};
    use std::os::fd::OwnedFd;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::{Component, Path, PathBuf};

    use rustix::fs::{AtFlags, Mode, OFlags};
    use rustix::io::Errno;

    use super::{LARGEST, MOVED};
    use crate::{Error, Result, require, uid};

    const NOT_PLAIN: &str = "This is a link or not a plain file, so Mercury does not write to it.";

    pub struct Place {
        dir: OwnedFd,
        folder: PathBuf,
        name: OsString,
    }

    /// Every part of `folder` as a folder of its own. A link anywhere on the way fails.
    fn walk(folder: &Path) -> std::io::Result<OwnedFd> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut at = rustix::fs::open("/", flags, Mode::empty())?;
        for part in folder.components() {
            match part {
                Component::RootDir => {}
                Component::Normal(name) => at = rustix::fs::openat(&at, name, flags, Mode::empty())?,
                _ => return Err(ErrorKind::InvalidInput.into()),
            }
        }
        Ok(at)
    }

    fn which(dir: &OwnedFd) -> Result<(String, u64)> {
        let of = dir.try_clone().and_then(|dir| File::from(dir).metadata());
        let of = of.map_err(|_| Error::new(422, "The folder can’t be read."))?;
        Ok((format!("{}:{}", of.dev(), of.ino()), of.nlink()))
    }

    fn unwritten<E>(_: E) -> Error {
        Error::new(500, "The file could not be written.")
    }

    impl Place {
        pub fn of(target: &Path) -> Result<Self> {
            let moved = || Error::new(409, MOVED);
            let (folder, name) = target.parent().zip(target.file_name()).ok_or_else(moved)?;
            let dir = walk(folder).map_err(|_| moved())?;
            Ok(Self { dir, folder: folder.into(), name: name.into() })
        }

        /// Which folder this is, whatever its name.
        pub fn folder(&self) -> Result<String> {
            Ok(which(&self.dir)?.0)
        }

        /// The words and the permissions of the file, when there is one.
        fn read(&self) -> Result<Option<(Vec<u8>, u32)>> {
            // Never waits on a pipe, and never follows a link.
            let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
            let file = match rustix::fs::openat(&self.dir, &self.name, flags, Mode::empty()) {
                Ok(file) => File::from(file),
                Err(Errno::NOENT) => return Ok(None),
                Err(Errno::LOOP) => return Err(Error::new(403, NOT_PLAIN)),
                Err(_) => return Err(Error::new(422, "The file can’t be read.")),
            };
            let of = file.metadata().map_err(|_| Error::new(422, "The file can’t be read."))?;
            require(of.is_file() && of.nlink() == 1, 403, NOT_PLAIN)?;
            let mut read = Vec::new();
            let all = file.take(LARGEST + 1).read_to_end(&mut read);
            require(all.is_ok() && read.len() as u64 <= LARGEST, 422, "The file can’t be read, or is too large.")?;
            Ok(Some((read, of.permissions().mode() & 0o777)))
        }

        pub fn held(&self) -> Result<Option<Vec<u8>>> {
            Ok(self.read()?.map(|(words, _)| words))
        }

        fn make(&self, name: &std::ffi::OsStr, bytes: &[u8], mode: u32) -> std::io::Result<()> {
            let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            let mut file = File::from(rustix::fs::openat(&self.dir, name, flags, Mode::from_raw_mode(0o600))?);
            file.write_all(bytes)?;
            file.set_permissions(Permissions::from_mode(mode))?;
            file.sync_all()
        }

        fn drop_name(&self, name: &std::ffi::OsStr) {
            let _ = rustix::fs::unlinkat(&self.dir, name, AtFlags::empty());
        }

        /// Writes beside the file and swaps the two by name, so that it is never half written and
        /// no other name of the old file receives the new words. Refused when the file no longer
        /// holds `before`, or the folder is no longer where it was.
        pub fn put(&self, bytes: &[u8], before: Option<&[u8]>) -> Result<()> {
            let now = self.read()?;
            require(now.as_ref().map(|(words, _)| words.as_slice()) == before, 409, super::super::CHANGED)?;
            let draft = OsString::from(format!(".mercury-{}", uid()));
            let mode = now.map_or(0o644, |(_, mode)| mode);
            let done = self.make(&draft, bytes, mode).map_err(unwritten).and_then(|()| {
                require(self.held()?.as_deref() == before, 409, super::super::CHANGED)?;
                let there = walk(&self.folder).map_err(|_| Error::new(409, MOVED))?;
                require(which(&there)?.0 == self.folder()?, 409, MOVED)?;
                if before.is_some() {
                    return rustix::fs::renameat(&self.dir, &draft, &self.dir, &self.name).map_err(unwritten);
                }
                // A new file never replaces one that appeared meanwhile.
                match rustix::fs::linkat(&self.dir, &draft, &self.dir, &self.name, AtFlags::empty()) {
                    Ok(()) => Ok(()),
                    Err(Errno::EXIST) => Err(Error::new(409, super::super::CHANGED)),
                    // Some disks have no second names.
                    Err(_) => self.make(&self.name, bytes, mode).map_err(unwritten),
                }
            });
            self.drop_name(&draft);
            done
        }

        pub fn remove(&self) -> Result<()> {
            rustix::fs::unlinkat(&self.dir, &self.name, AtFlags::empty())
                .map_err(|_| Error::new(500, "The file could not be removed."))
        }
    }
}

/// Changing files needs what only a Mac and Linux give.
#[cfg(not(unix))]
mod open {
    use std::path::Path;

    use crate::{Error, Result};

    pub struct Place;

    fn no<T>() -> Result<T> {
        Err(Error::new(422, "Changing files is not available on this computer."))
    }

    impl Place {
        pub fn of(_: &Path) -> Result<Self> {
            no()
        }
        pub fn folder(&self) -> Result<String> {
            no()
        }
        pub fn held(&self) -> Result<Option<Vec<u8>>> {
            no()
        }
        pub fn put(&self, _: &[u8], _: Option<&[u8]>) -> Result<()> {
            no()
        }
        pub fn remove(&self) -> Result<()> {
            no()
        }
    }
}

pub(super) use open::Place;
