use crate::platform::{NEXT_FILE, PRIVATE_FILE_MODE, named_scratch};
use std::{
    fs::{self, File, Metadata, OpenOptions, Permissions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::{ffi::CString, os::unix::ffi::OsStrExt};

#[cfg(target_os = "linux")]
#[path = "save/linux.rs"]
mod acl;
#[cfg(target_os = "macos")]
#[path = "save/macos.rs"]
mod acl;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FileVersion {
    device: u64,
    inode: u64,
    len: u64,
    mtime: (i64, i64),
}

impl FileVersion {
    pub(super) fn of(m: &Metadata) -> Self {
        Self {
            device: m.dev(),
            inode: m.ino(),
            len: m.len(),
            mtime: (m.mtime(), m.mtime_nsec()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Observed {
    pub(super) version: FileVersion,
    ctime: (i64, i64),
}

impl Observed {
    fn of(m: &Metadata) -> Self {
        Self {
            version: FileVersion::of(m),
            ctime: (m.ctime(), m.ctime_nsec()),
        }
    }

    pub(super) fn at(path: &Path) -> io::Result<Option<Self>> {
        match fs::symlink_metadata(path) {
            Ok(m) if m.is_file() => Ok(Some(Self::of(&m))),
            Ok(_) => Err(io::Error::other("Save destination is not a regular file")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}

pub(super) fn changed() -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        "File changed outside Nana; save cancelled",
    )
}

#[derive(Debug)]
struct AccessError(io::Error);

impl std::fmt::Display for AccessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cannot preserve destination permissions: {}", self.0)
    }
}
impl std::error::Error for AccessError {}

pub(crate) fn offers_save_as(error: &io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|inner| inner.is::<AccessError>())
}

pub(super) fn access_error(e: io::Error) -> io::Error {
    io::Error::new(e.kind(), AccessError(e))
}

#[derive(PartialEq, Eq)]
struct Access {
    mode: u32,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    owner: (u32, u32),
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    acl: Option<Vec<u8>>,
}

impl Access {
    fn read(file: &File, m: &Metadata) -> io::Result<Self> {
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let _ = file;
        #[cfg(target_os = "linux")]
        acl::check_ids(m.uid(), m.gid())?;
        Ok(Self {
            mode: m.mode() & 0o7777,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            owner: (m.uid(), m.gid()),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            acl: acl::read(file)?,
        })
    }

    fn apply(&self, file: &File) -> io::Result<()> {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            let m = file.metadata()?;
            if (m.uid(), m.gid()) != self.owner {
                std::os::unix::fs::fchown(
                    file,
                    (m.uid() != self.owner.0).then_some(self.owner.0),
                    (m.gid() != self.owner.1).then_some(self.owner.1),
                )?;
            }
        }
        file.set_permissions(Permissions::from_mode(self.mode))?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        acl::apply(file, self.acl.as_deref())?;
        if Self::read(file, &file.metadata()?)? != *self {
            return Err(io::Error::other(
                "Cannot preserve destination access permissions",
            ));
        }
        Ok(())
    }
}

pub(super) struct Target {
    // Retaining this descriptor prevents reuse of the inode during staging.
    _file: File,
    observed: Observed,
    access: Access,
}

impl Target {
    pub(super) fn open(path: &Path, expected: Observed) -> io::Result<Self> {
        let file = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
            .map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    changed()
                } else {
                    io::Error::new(e.kind(), format!("Cannot save: {e}"))
                }
            })?;
        let m = file.metadata()?;
        let observed = Observed::of(&m);
        if !m.is_file() || observed != expected {
            return Err(changed());
        }
        if m.mode() & 0o6000 != 0 {
            return Err(access_error(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "set-user-ID or set-group-ID file",
            )));
        }
        let access = Access::read(&file, &m).map_err(access_error)?;
        Ok(Self {
            _file: file,
            observed,
            access,
        })
    }

    pub(super) fn prepare(&self, file: &File) -> io::Result<()> {
        self.access.apply(file).map_err(access_error)
    }

    pub(super) fn publish(&self, temporary: &Path, path: &Path) -> io::Result<()> {
        let current = Self::open(path, self.observed)?;
        if self.access != current.access {
            return Err(changed());
        }
        fs::rename(temporary, path)
    }
}

pub(crate) fn write_new_file(directory: &Path, path: &Path, contents: &[u8]) -> io::Result<()> {
    let (mut file, mut staging) = Staging::in_parent(directory, path, 0o666)?;
    file.write_all(contents)?;
    file.sync_all()?;
    staging.publish(None, path)
}

pub(super) struct Staging {
    pub(super) path: PathBuf,
    directory: Option<PathBuf>,
    owns_temporary_name: bool,
}

impl Staging {
    pub(super) fn new(
        parent: &Path,
        destination: &Path,
        existing: bool,
    ) -> io::Result<(File, Self)> {
        if !(existing && cfg!(any(target_os = "macos", target_os = "linux"))) {
            return Self::in_parent(parent, destination, PRIVATE_FILE_MODE);
        }
        let directory = loop {
            let path = parent.join(format!(
                ".nana-stage-{}-{}",
                std::process::id(),
                NEXT_FILE.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => break path,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        };
        let result = (|| {
            // mkdir applies the user's umask, including owner bits. Restore
            // owner access while the directory is still empty.
            let inherited_mode = fs::symlink_metadata(&directory)?.mode();
            if inherited_mode & 0o777 != 0o700 {
                fs::set_permissions(
                    &directory,
                    Permissions::from_mode((inherited_mode & 0o2000) | 0o700),
                )?;
            }
            let dir = File::open(&directory)?;
            let m = dir.metadata()?;
            // SAFETY: geteuid takes no arguments and has no error return.
            if m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o777 != 0o700 {
                return Err(io::Error::other("Cannot prepare a private save directory"));
            }
            #[cfg(target_os = "macos")]
            {
                acl::apply(&dir, None).map_err(access_error)?;
                if acl::read(&dir).map_err(access_error)?.is_some() {
                    return Err(access_error(io::Error::other(
                        "Cannot remove inherited save directory ACL",
                    )));
                }
            }
            named_scratch(&directory, None, PRIVATE_FILE_MODE)
        })();
        match result {
            Ok((file, path)) => Ok((
                file,
                Self {
                    path,
                    directory: Some(directory),
                    owns_temporary_name: true,
                },
            )),
            Err(e) => {
                let _ = fs::remove_dir(directory);
                Err(e)
            }
        }
    }
    fn in_parent(parent: &Path, destination: &Path, mode: u32) -> io::Result<(File, Self)> {
        let (file, path) = named_scratch(parent, destination.file_name(), mode)?;
        Ok((
            file,
            Self {
                path,
                directory: None,
                owns_temporary_name: true,
            },
        ))
    }

    pub(super) fn publish(
        &mut self,
        target: Option<&Target>,
        destination: &Path,
    ) -> io::Result<()> {
        if let Some(target) = target {
            target.publish(&self.path, destination)?;
            self.owns_temporary_name = false;
            Ok(())
        } else {
            self.publish_new_with(destination, rename_exclusive)
        }
    }

    fn publish_new_with(
        &mut self,
        destination: &Path,
        rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
    ) -> io::Result<()> {
        match rename(&self.path, destination) {
            Ok(()) => {
                // A new file may claim the released name immediately after rename.
                self.owns_temporary_name = false;
                Ok(())
            }
            Err(e)
                if e.kind() == io::ErrorKind::Unsupported
                    || matches!(
                        e.raw_os_error(),
                        Some(libc::ENOSYS | libc::EOPNOTSUPP | libc::EINVAL)
                    ) =>
            {
                fs::hard_link(&self.path, destination)
            }
            Err(e) => Err(e),
        }
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if self.owns_temporary_name {
            let _ = fs::remove_file(&self.path);
        }
        if let Some(dir) = &self.directory {
            let _ = fs::remove_dir(dir);
        }
    }
}

fn rename_exclusive(temporary: &Path, path: &Path) -> io::Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let from = CString::new(temporary.as_os_str().as_bytes())?;
        let to = CString::new(path.as_os_str().as_bytes())?;
        // SAFETY: both NUL-terminated paths stay alive for the syscall.
        #[cfg(target_os = "macos")]
        let result = unsafe {
            libc::renameatx_np(
                libc::AT_FDCWD,
                from.as_ptr(),
                libc::AT_FDCWD,
                to.as_ptr(),
                libc::RENAME_EXCL,
            )
        };
        #[cfg(target_os = "linux")]
        let result = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                libc::AT_FDCWD,
                from.as_ptr(),
                libc::AT_FDCWD,
                to.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        if result == 0 {
            return Ok(());
        }
        Err(io::Error::last_os_error())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (temporary, path);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn published_name_and_cleanup_follow_the_publication_operation() {
        for unsupported in [false, true] {
            let root = std::env::temp_dir();
            let (reservation, destination) = named_scratch(&root, None, PRIVATE_FILE_MODE).unwrap();
            fs::remove_file(&destination).unwrap();
            drop(reservation);
            let (mut file, mut stage) = Staging::new(&root, &destination, false).unwrap();
            file.write_all(b"edited").unwrap();
            let temporary = stage.path.clone();
            if unsupported {
                stage
                    .publish_new_with(&destination, |_, _| Err(io::ErrorKind::Unsupported.into()))
                    .unwrap();
            } else {
                stage
                    .publish_new_with(&destination, |from, to| fs::rename(from, to))
                    .unwrap();
                fs::write(&temporary, b"new owner of the released name").unwrap();
            }
            drop(stage);
            assert_eq!(fs::read(&destination).unwrap(), b"edited");
            if unsupported {
                assert!(!temporary.exists());
            } else {
                assert_eq!(
                    fs::read(&temporary).unwrap(),
                    b"new owner of the released name"
                );
                fs::remove_file(temporary).unwrap();
            }
            fs::remove_file(destination).unwrap();
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn replacement_stage_is_private_before_any_document_bytes_are_written() {
        let root = std::env::temp_dir();
        let (_, parent_stage) = Staging::new(&root, &root.join("destination"), true).unwrap();
        let parent = parent_stage.directory.as_ref().unwrap();
        #[cfg(target_os = "macos")]
        assert!(
            std::process::Command::new("chmod")
                .args([
                    "+a",
                    "user:nobody allow read,search,file_inherit,directory_inherit"
                ])
                .arg(parent)
                .status()
                .unwrap()
                .success()
        );
        #[cfg(target_os = "linux")]
        {
            // Directory default ACL grants the named principal full access.
            use std::os::fd::AsRawFd;
            let mut bytes = 2u32.to_le_bytes().to_vec();
            for (tag, id) in [
                (1u16, u32::MAX),
                (2, 12345),
                (4, u32::MAX),
                (16, u32::MAX),
                (32, u32::MAX),
            ] {
                bytes.extend_from_slice(&tag.to_le_bytes());
                bytes.extend_from_slice(&7u16.to_le_bytes());
                bytes.extend_from_slice(&id.to_le_bytes());
            }
            let dir = File::open(parent).unwrap();
            // SAFETY: the fd, name and byte buffer are valid for this call.
            assert_eq!(
                unsafe {
                    libc::fsetxattr(
                        dir.as_raw_fd(),
                        c"system.posix_acl_default".as_ptr(),
                        bytes.as_ptr().cast(),
                        bytes.len(),
                        0,
                    )
                },
                0
            );
        }
        let (file, stage) = Staging::new(parent, &parent.join("target"), true).unwrap();
        let dir = File::open(stage.directory.as_ref().unwrap()).unwrap();
        let m = dir.metadata().unwrap();
        // SAFETY: geteuid has no preconditions.
        assert_eq!(m.uid(), unsafe { libc::geteuid() });
        assert_eq!(m.mode() & 0o777, 0o700);
        #[cfg(target_os = "macos")]
        assert!(acl::read(&dir).unwrap().is_none());
        assert_eq!(file.metadata().unwrap().len(), 0);
    }
}
