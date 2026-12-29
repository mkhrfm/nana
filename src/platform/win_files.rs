//! Win32 handle creation for local files. Never open a caller-selected device or stream.
use std::{
    fs::{File, OpenOptions},
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle},
    },
    path::{Component, Path, PathBuf, Prefix},
    ptr::null_mut,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use windows_sys::Win32::{
    Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE, LocalFree},
    Security::{
        Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
        SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::*,
    System::Console::{CTRL_BREAK_EVENT, SetConsoleCtrlHandler},
    System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE},
};

pub(crate) fn termination_flag() -> io::Result<Arc<AtomicBool>> {
    static FLAG: OnceLock<Arc<AtomicBool>> = OnceLock::new();
    unsafe extern "system" fn handler(event: u32) -> i32 {
        if event == CTRL_BREAK_EVENT
            && let Some(flag) = FLAG.get()
        {
            flag.store(true, Ordering::Relaxed);
            return 1;
        }
        0
    }
    let flag = FLAG.get_or_init(|| Arc::new(AtomicBool::new(false)));
    // The callback accesses only a process-lifetime atomic flag.
    if unsafe { SetConsoleCtrlHandler(Some(handler), 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(flag.clone())
}

fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "Only regular files on local NTFS are supported",
    )
}

pub(crate) fn local_path(path: &Path) -> io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Err(unsupported());
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return Err(unsupported());
    };
    let root = [u16::from(letter), b':' as u16, b'\\' as u16, 0];
    // Check the drive before opening or creating anything, including a mapped share.
    if !matches!(
        unsafe { GetDriveTypeW(root.as_ptr()) },
        DRIVE_FIXED | DRIVE_REMOVABLE
    ) {
        return Err(unsupported());
    }
    for part in parts {
        if let Component::Normal(name) = part {
            let name = name.to_string_lossy();
            let stem = name
                .split('.')
                .next()
                .unwrap()
                .trim_end()
                .to_ascii_uppercase();
            let reserved = matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            ) || ["COM", "LPT"].iter().any(|p| {
                stem.strip_prefix(p)
                    .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
            });
            if reserved || name.contains([':', '\0']) || name.ends_with(['.', ' ']) {
                return Err(unsupported());
            }
        }
    }
    let parent = path.parent().ok_or_else(unsupported)?;
    let mut directory = PathBuf::new();
    for part in parent.components() {
        directory.push(part.as_os_str());
        if matches!(part, Component::Normal(_)) {
            let m = std::fs::symlink_metadata(&directory)?;
            if !m.is_dir() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err(unsupported());
            }
        }
    }
    let handle = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(parent)?;
    if handle.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(unsupported());
    }
    check_local(&handle)?;
    Ok(path)
}

fn check_local(file: &File) -> io::Result<()> {
    let h = file.as_raw_handle();
    let mut fs = [0u16; 32];
    let mut volume = [0u16; 64];
    // A volume GUID is unavailable on a network share, even for a mapped drive.
    // Both calls borrow a live handle; the buffer size is in UTF-16 code units.
    unsafe {
        if GetFileType(h) != FILE_TYPE_DISK
            || GetFinalPathNameByHandleW(
                h,
                volume.as_mut_ptr(),
                volume.len() as u32,
                VOLUME_NAME_GUID,
            ) == 0
            || GetVolumeInformationByHandleW(
                h,
                null_mut(),
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                fs.as_mut_ptr(),
                fs.len() as u32,
            ) == 0
            || !fs[..5].iter().copied().eq("NTFS\0".encode_utf16())
        {
            return Err(unsupported());
        }
    }
    Ok(())
}

pub(crate) fn open_source(path: &Path) -> io::Result<File> {
    open_disk_file(path, false)
}

pub(crate) fn open_disk_file(path: &Path, write: bool) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(if write {
            GENERIC_READ | GENERIC_WRITE | DELETE
        } else {
            GENERIC_READ
        })
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(local_path(path)?)?;
    check_local(&file)?;
    let m = file.metadata()?;
    if !m.is_file() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(unsupported());
    }
    Ok(file)
}

pub(crate) fn discard(file: &File) -> io::Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // Removal is tied to this file object, never a second lookup of its name.
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&raw const info).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Use {
    Scratch,
    Stage,
    Emergency,
}

fn create(path: &Path, usage: Use) -> io::Result<File> {
    let path: Vec<u16> = local_path(path)?
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    // Protected DACL: grant full control only to OWNER RIGHTS. No inherited ACEs.
    let mut descriptor = null_mut();
    // The converted descriptor is owned until LocalFree below. CreateFileW copies it.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            windows_sys::w!("D:P(A;;FA;;;OW)"),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let (share, flags, extra) = match usage {
        Use::Scratch => (0, FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE, 0),
        Use::Emergency => (0, FILE_ATTRIBUTE_NORMAL, 0),
        Use::Stage => (
            FILE_SHARE_READ | FILE_SHARE_DELETE,
            FILE_ATTRIBUTE_NORMAL,
            WRITE_DAC,
        ),
    };
    // CREATE_NEW is exclusive even if a name was claimed after generating it.
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE | DELETE | extra,
            share,
            &attributes,
            CREATE_NEW,
            flags,
            null_mut(),
        )
    };
    let error = io::Error::last_os_error();
    unsafe {
        LocalFree(descriptor);
    }
    if handle == INVALID_HANDLE_VALUE {
        return Err(error);
    }
    // This is the sole owner of the new handle.
    let file = unsafe { File::from_raw_handle(handle) };
    if let Err(e) = check_local(&file) {
        discard(&file)?;
        return Err(e);
    }
    Ok(file)
}

pub(crate) fn create_private(path: &Path) -> io::Result<File> {
    create(path, Use::Emergency)
}

fn temporary(
    directory: &Path,
    exclude: Option<&std::ffi::OsStr>,
    usage: Use,
) -> io::Result<(File, PathBuf)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    for _ in 0..1024 {
        let path = directory.join(format!(
            ".nana-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        if exclude.is_some_and(|name| name.eq_ignore_ascii_case(path.file_name().unwrap())) {
            continue;
        }
        match create(&path, usage) {
            Ok(file) => return Ok((file, path)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("Cannot allocate a unique temporary file"))
}

pub(crate) fn scratch() -> io::Result<File> {
    temporary(&std::env::temp_dir(), None, Use::Scratch).map(|(file, _)| file)
}

pub(crate) fn named_stage(directory: &Path, destination: &Path) -> io::Result<(File, PathBuf)> {
    temporary(directory, destination.file_name(), Use::Stage)
}

#[cfg(test)]
pub(crate) struct NtfsTestDir(PathBuf);

#[cfg(test)]
impl NtfsTestDir {
    pub(crate) fn new(case: &str) -> io::Result<Self> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("nana-ntfs-{case}-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(test)]
impl Drop for NtfsTestDir {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0)
            && !std::thread::panicking()
        {
            panic!("cannot clean up {:?}: {error}", self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scratch_blocks_reopening_until_last_clone_closes_and_then_disappears() -> io::Result<()> {
        let (file, path) = temporary(&std::env::temp_dir(), None, Use::Scratch)?;
        let clone = file.try_clone()?;
        drop(file);
        assert!(File::open(&path).is_err());
        assert!(clone.metadata().is_ok());
        drop(clone);
        assert!(!path.try_exists()?);
        Ok(())
    }

    #[test]
    fn scratch_is_deleted_after_forced_exit() -> io::Result<()> {
        use std::{
            fs,
            io::{Read, Write},
            process::{Command, Stdio},
            thread,
            time::{Duration, Instant},
        };
        const CHILD: &str = "NANA_TEST_SCRATCH_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let (file, _) = temporary(Path::new("."), None, Use::Scratch)?;
            let mut clone = file.try_clone()?;
            drop(file);
            clone.write_all(b"private")?;
            File::create_new("ready")?;
            // If the parent exits early, EOF also releases the last handle.
            io::stdin().read_exact(&mut [0])?;
            return Ok(());
        }
        struct ChildGuard(std::process::Child);
        impl Drop for ChildGuard {
            fn drop(&mut self) {
                drop(self.0.stdin.take());
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let root = NtfsTestDir::new("exit")?;
        let dir = root.path();
        let mut guard = ChildGuard(
            Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "platform::win_files::tests::scratch_is_deleted_after_forced_exit",
                ])
                .current_dir(dir)
                .env(CHILD, "1")
                .stdin(Stdio::piped())
                .spawn()?,
        );
        let child = &mut guard.0;
        let ready = dir.join("ready");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready.try_exists()? {
            assert!(child.try_wait()?.is_none(), "scratch child exited early");
            assert!(Instant::now() < deadline, "scratch child timeout");
            thread::sleep(Duration::from_millis(10));
        }
        let entries: Vec<_> = fs::read_dir(dir)?
            .map(|entry| entry.map(|e| e.path()))
            .collect::<io::Result<_>>()?;
        assert_eq!(entries.len(), 2);
        let scratch = entries.into_iter().find(|p| *p != ready).unwrap();
        assert!(matches!(
            File::open(&scratch).unwrap_err().raw_os_error(),
            Some(32 | 5)
        ));
        child.kill()?;
        assert!(!child.wait()?.success());
        let deadline = Instant::now() + Duration::from_secs(5);
        while scratch.try_exists()? {
            assert!(Instant::now() < deadline, "scratch survived termination");
            thread::sleep(Duration::from_millis(10));
        }
        fs::remove_file(ready)?;
        assert_eq!(fs::read_dir(dir)?.count(), 0);
        Ok(())
    }

    #[test]
    fn special_paths_cannot_be_used_as_regular_files() {
        for path in [
            r"\\server\share\file",
            r"\\.\pipe\x",
            r"C:\NUL.txt",
            r"C:\doc:secret",
            r"C:\COM1",
        ] {
            assert!(local_path(Path::new(path)).is_err(), "{path}");
        }
    }
    #[test]
    fn parent_junction_is_rejected_before_open_and_creation() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!("nana-junction-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let real = root.join("real");
        std::fs::create_dir(&real)?;
        std::fs::write(real.join("original"), b"keep")?;
        let status = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J", "alias", "real"])
            .current_dir(&root)
            .status()?;
        assert!(status.success());
        let alias = root.join("alias");
        assert!(open_source(&alias.join("original")).is_err());
        assert!(create_private(&alias.join("new")).is_err());
        assert!(!real.join("new").exists());
        assert_eq!(std::fs::read(real.join("original"))?, b"keep");
        std::fs::remove_dir(alias)?;
        std::fs::remove_file(real.join("original"))?;
        std::fs::remove_dir(real)?;
        std::fs::remove_dir(root)
    }
}
