//! Windows 11 local NTFS saves. Verify the replacement before publishing it.
use crate::platform;
use std::{
    fs::File,
    io::{self, Write},
    mem::offset_of,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::Path,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, GENERIC_READ, INVALID_HANDLE_VALUE},
    Security::{
        Authorization::{SE_FILE_OBJECT, SetSecurityInfo},
        *,
    },
    Storage::FileSystem::*,
};

#[derive(Debug)]
struct PreserveError(io::Error);

impl std::fmt::Display for PreserveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cannot preserve destination metadata: {}", self.0)
    }
}
impl std::error::Error for PreserveError {}

pub(crate) fn offers_save_as(error: &io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|inner| inner.is::<PreserveError>())
}

fn refuse(e: io::Error) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, PreserveError(e))
}

pub(super) fn changed() -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        "File changed outside Nana; save cancelled",
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FileVersion {
    volume: u32,
    index: (u32, u32),
    size: (u32, u32),
    modified: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Observed {
    pub(super) version: FileVersion,
    change_time: i64,
    attributes: u32,
}

impl Observed {
    fn read(file: &File) -> io::Result<Self> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let mut basic = FILE_BASIC_INFO::default();
        // Each API receives a live handle and an output buffer of its documented type.
        unsafe {
            if GetFileInformationByHandle(file.as_raw_handle(), &mut info) == 0
                || GetFileInformationByHandleEx(
                    file.as_raw_handle(),
                    FileBasicInfo,
                    (&raw mut basic).cast(),
                    size_of::<FILE_BASIC_INFO>() as u32,
                ) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(Self {
            version: FileVersion {
                volume: info.dwVolumeSerialNumber,
                index: (info.nFileIndexHigh, info.nFileIndexLow),
                size: (info.nFileSizeHigh, info.nFileSizeLow),
                modified: basic.LastWriteTime,
            },
            change_time: basic.ChangeTime,
            attributes: basic.FileAttributes,
        })
    }

    pub(super) fn at(path: &Path) -> io::Result<Option<Self>> {
        match platform::open_source(path) {
            Ok(file) => Self::read(&file).map(Some).map_err(refuse),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(refuse(e)),
        }
    }
}

impl FileVersion {
    pub(super) fn from_file(file: &File) -> io::Result<Self> {
        Ok(Observed::read(file)?.version)
    }
}

// Use an aligned buffer for the self-relative security descriptor. An exact
// comparison also rejects normalized descriptors we cannot establish as equivalent.
#[derive(PartialEq, Eq)]
struct Access(Vec<u32>);

impl Access {
    fn read(file: &File) -> io::Result<Self> {
        let fields = OWNER_SECURITY_INFORMATION
            | GROUP_SECURITY_INFORMATION
            | DACL_SECURITY_INFORMATION
            | LABEL_SECURITY_INFORMATION;
        let mut len = 0;
        let handle = file.as_raw_handle();
        // Query length first. Never trust a second call that requires a larger buffer.
        unsafe {
            if GetKernelObjectSecurity(handle, fields, null_mut(), 0, &mut len) != 0
                || io::Error::last_os_error().raw_os_error()
                    != Some(ERROR_INSUFFICIENT_BUFFER as i32)
                || len == 0
                || len > 1024 * 1024
            {
                return Err(io::Error::other("cannot size security descriptor"));
            }
            let mut bytes = vec![0u32; (len as usize).div_ceil(4)];
            let mut actual = 0;
            if GetKernelObjectSecurity(handle, fields, bytes.as_mut_ptr().cast(), len, &mut actual)
                == 0
            {
                return Err(io::Error::last_os_error());
            }
            if actual != len {
                return Err(io::Error::other("security descriptor changed"));
            }
            Ok(Self(bytes))
        }
    }

    fn apply(&self, file: &File) -> io::Result<()> {
        if Self::read(file)? == *self {
            return Ok(());
        }
        let mut control = 0;
        let mut revision = 0;
        // The APIs only read the descriptor returned by GetKernelObjectSecurity.
        let sd = self.0.as_ptr().cast_mut().cast();
        unsafe {
            if GetSecurityDescriptorControl(sd, &mut control, &mut revision) == 0 {
                return Err(io::Error::last_os_error());
            }
            let flags = if control & SE_DACL_PROTECTED != 0 {
                PROTECTED_DACL_SECURITY_INFORMATION
            } else {
                UNPROTECTED_DACL_SECURITY_INFORMATION
            };
            let mut present = 0;
            let mut defaulted = 0;
            let mut acl = null_mut();
            if GetSecurityDescriptorDacl(sd, &mut present, &mut acl, &mut defaulted) == 0
                || present == 0
                || acl.is_null()
            {
                return Err(io::Error::other("cannot verify destination DACL"));
            }
            let status = SetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | flags,
                null_mut(),
                null_mut(),
                acl,
                null_mut(),
            );
            if status != 0 {
                return Err(io::Error::from_raw_os_error(status as i32));
            }
        }
        if Self::read(file)? != *self {
            return Err(io::Error::other(
                "owner, group or access permissions differ",
            ));
        }
        Ok(())
    }
}

fn check_streams(file: &File) -> io::Result<()> {
    let mut buffer = [0u64; 64];
    // One unnamed stream fits. A truncated list, unsupported query or additional
    // stream cannot establish that replacement would preserve all stream data.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileStreamInfo,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    // FILE_STREAM_INFO starts with two DWORDs, then two LARGE_INTEGERs.
    let bytes =
        unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), size_of_val(&buffer)) };
    if !super::only_unnamed_stream(bytes) {
        return Err(io::Error::other("cannot preserve alternate data streams"));
    }
    Ok(())
}

pub(super) struct Target {
    _file: File,
    observed: Observed,
    access: Access,
}

impl Target {
    pub(super) fn open(path: &Path, expected: Observed) -> io::Result<Self> {
        let file = platform::open_disk_file(path, true).map_err(refuse)?;
        let observed = Observed::read(&file).map_err(refuse)?;
        if observed != expected {
            return Err(changed());
        }
        if observed.attributes & !(FILE_ATTRIBUTE_ARCHIVE | FILE_ATTRIBUTE_NORMAL) != 0 {
            return Err(refuse(io::Error::other("unsupported file attributes")));
        }
        check_streams(&file).map_err(refuse)?;
        let access = Access::read(&file).map_err(refuse)?;
        Ok(Self {
            _file: file,
            observed,
            access,
        })
    }
}

pub(super) struct Staging {
    file: Option<File>,
}

impl Staging {
    pub(super) fn new(directory: &Path, path: &Path, _existing: bool) -> io::Result<(File, Self)> {
        let (file, _) = platform::named_stage(directory, path)?;
        // An independent handle with DELETE but no data-write access lets us
        // close the last writer before observing NTFS's final last-write time.
        let publish = reopen(
            &file,
            FILE_READ_ATTRIBUTES | READ_CONTROL | DELETE,
            SHARE_ALL,
        )
        .inspect_err(|_| {
            let _ = platform::discard(&file);
        })?;
        Ok((
            file,
            Self {
                file: Some(publish),
            },
        ))
    }

    pub(super) fn publish(
        &mut self,
        target: Option<&Target>,
        path: &Path,
    ) -> io::Result<FileVersion> {
        let anchor = self.file.as_ref().unwrap();
        // The data writer is closed. Deny other readers and writers *before*
        // granting destination access. Keep the guard until after rename.
        let guard = reopen(anchor, GENERIC_READ | DELETE | WRITE_DAC, FILE_SHARE_DELETE)?;
        // On failure Drop must mark the file for deletion while the guard
        // is still denying access, even if the destination DACL was applied.
        drop(self.file.replace(guard));
        let file = self.file.as_ref().unwrap();
        if let Some(target) = target {
            target.access.apply(file).map_err(refuse)?;
        }
        let version = FileVersion::from_file(file).map_err(refuse)?;
        let name: Vec<u16> = platform::local_path(path)?
            .as_os_str()
            .encode_wide()
            .collect();
        let len = name.len() * 2;
        let size = size_of::<FILE_RENAME_INFO>() + len;
        let mut buf = vec![0u64; size.div_ceil(8)];
        let ptr = buf.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        // The variable-length FileName starts before the structure's tail padding.
        // Buffer is zeroed, 8-byte aligned and large enough for all UTF-16 units.
        unsafe {
            const REPLACE_WITH_POSIX_SEMANTICS: u32 = 1 | 2;
            (*ptr).Anonymous.Flags = if target.is_some() {
                REPLACE_WITH_POSIX_SEMANTICS
            } else {
                0
            };
            (*ptr).FileNameLength = len as u32;
            std::ptr::copy_nonoverlapping(
                name.as_ptr(),
                buf.as_mut_ptr()
                    .cast::<u8>()
                    .add(offset_of!(FILE_RENAME_INFO, FileName))
                    .cast::<u16>(),
                name.len(),
            );
        }
        check_streams(file).map_err(refuse)?;
        #[cfg(test)]
        if let Some(before_check) = ntfs_tests::BEFORE_CHECK.take() {
            before_check(path)?;
        }
        if let Some(target) = target {
            let current = Target::open(path, target.observed)?;
            if current.access != target.access
                || Access::read(file).map_err(refuse)? != target.access
            {
                return Err(refuse(io::Error::other("destination permissions changed")));
            }
        }
        // No pathname lookup for the source, and no replace flag on a new name.
        if unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileRenameInfoEx,
                ptr.cast(),
                size as u32,
            )
        } == 0
        {
            let e = io::Error::last_os_error();
            return Err(if target.is_some() { refuse(e) } else { e });
        }
        self.file = None;
        Ok(version)
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Some(file) = &self.file {
            let _ = platform::discard(file);
        }
    }
}

const SHARE_ALL: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;

fn reopen(file: &File, access: u32, share: u32) -> io::Result<File> {
    // ReOpenFile returns an independently owned handle to the same object.
    let handle = unsafe { ReOpenFile(file.as_raw_handle(), access, share, 0) };
    if handle == INVALID_HANDLE_VALUE {
        return Err(refuse(io::Error::last_os_error()));
    }
    Ok(unsafe { File::from_raw_handle(handle) })
}

pub(crate) fn write_new_file(directory: &Path, path: &Path, contents: &[u8]) -> io::Result<()> {
    let (mut file, mut staging) = Staging::new(directory, path, false)?;
    file.write_all(contents)?;
    file.sync_all()?;
    drop(file);
    staging.publish(None, path).map(|_| ())
}

#[cfg(test)]
#[path = "ntfs_tests.rs"]
pub(super) mod ntfs_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;
    use std::{fs, thread, time::Duration};

    #[test]
    fn inherited_permissions_and_file_version_survive_two_saves() -> io::Result<()> {
        let directory = std::env::temp_dir().join(format!("nana-ntfs-{}", std::process::id()));
        fs::create_dir(&directory)?;
        let path = directory.join("日本 語.txt");
        fs::write(&path, b"\xef\xbb\xbforiginal\r\n")?;
        let before = Access::read(&File::open(&path)?)?;
        let mut doc = Document::open(&path)?;
        for _ in 0..2 {
            doc.replace(0..0, b"edit ")?;
            thread::sleep(Duration::from_millis(20));
            doc.save()?;
            assert_eq!(doc.external_change()?, None);
            assert!(Access::read(&File::open(&path)?)? == before);
        }
        assert_eq!(fs::read(&path)?, b"\xef\xbb\xbfedit edit original\r\n");
        drop(doc);
        fs::remove_file(&path)?;
        fs::remove_dir(directory)
    }

    #[test]
    fn confirmed_overwrite_rechecks_streams_and_preserves_edits() -> io::Result<()> {
        let (file, path) = platform::named_stage(&std::env::temp_dir(), Path::new("test"))?;
        drop(file);
        let mut doc = Document::open(&path)?;
        doc.replace(0..0, b"unsaved")?;
        fs::write(&path, "external")?;
        let mut stream = path.as_os_str().to_owned();
        stream.push(":metadata");
        fs::write(&stream, b"keep")?;
        let conflict = doc.external_change()?.unwrap();
        let error = doc.save_confirmed(conflict).unwrap_err();
        assert!(offers_save_as(&error));
        assert_eq!(doc.text(0..doc.len())?, "unsaved");
        assert_eq!(fs::read(&path)?, b"external");
        assert_eq!(fs::read(&stream)?, b"keep");
        drop(doc);
        fs::remove_file(path)
    }
    #[test]
    fn replacement_rechecks_identity_and_new_names_are_exclusive() -> io::Result<()> {
        let dir = std::env::temp_dir();
        let (mut file, path) = platform::named_stage(&dir, Path::new("test"))?;
        file.write_all(b"first")?;
        drop(file);
        let expected = Observed::at(&path)?.unwrap();
        let target = Target::open(&path, expected)?;
        let (writer, mut stage) = Staging::new(&dir, &path, true)?;
        drop(writer);
        let stamp = fs::metadata(&path)?.modified()?;
        let moved = path.with_extension("moved");
        fs::rename(&path, &moved)?;
        let mut other = platform::create_private(&path)?;
        other.write_all(b"other")?;
        other.set_modified(stamp)?;
        drop(other);
        assert!(stage.publish(Some(&target), &path).is_err());
        assert!(write_new_file(&dir, &path, b"collision").is_err());
        assert_eq!(fs::read(&path)?, b"other");
        assert_eq!(fs::read(&moved)?, b"first");
        drop(target);
        fs::remove_file(path)?;
        fs::remove_file(moved)
    }

    #[test]
    fn locked_destination_keeps_edits_for_retry_and_emergency_names_do_not_collide()
    -> io::Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let (mut file, path) = platform::named_stage(&std::env::temp_dir(), Path::new("test"))?;
        file.write_all(b"base")?;
        drop(file);
        let mut doc = Document::open(&path)?;
        doc.replace(0..0, b"edit")?;
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(&path)?;
        assert!(offers_save_as(&doc.save().unwrap_err()));
        assert_eq!(fs::read(&path)?, b"base");
        assert_eq!(doc.text(0..doc.len())?, "editbase");
        let first = doc.save_emergency(&path)?;
        doc.replace(0..0, b"!")?;
        let second = doc.save_emergency(&path)?;
        assert_ne!(first, second);
        assert_eq!(fs::read(&first)?, b"editbase");
        assert_eq!(fs::read(&second)?, b"!editbase");
        drop(lock);
        doc.save()?;
        assert_eq!(fs::read(&path)?, b"!editbase");
        drop(doc);
        for item in [first, second, path] {
            fs::remove_file(item)?;
        }
        Ok(())
    }
}
