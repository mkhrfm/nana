use std::{
    fs::{self, File, OpenOptions},
    io,
    os::{fd::AsFd, unix::fs::OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

// Positioned reads and writes must leave the shared sequential cursor unchanged.
pub(crate) use std::os::unix::fs::FileExt as PositionedIo;

pub(crate) fn termination_flag() -> io::Result<Arc<AtomicBool>> {
    let termination_requested = Arc::new(AtomicBool::new(false));
    signal_hook::flag::register(
        signal_hook::consts::SIGTERM,
        Arc::clone(&termination_requested),
    )?;
    signal_hook::flag::register(
        signal_hook::consts::SIGHUP,
        Arc::clone(&termination_requested),
    )?;
    Ok(termination_requested)
}

pub(crate) fn unbuffered_stdin() -> io::Result<File> {
    // Avoid reading ahead when probing one byte beyond the input limit.
    Ok(File::from(io::stdin().as_fd().try_clone_to_owned()?))
}

pub(crate) fn open_source(path: &Path) -> io::Result<File> {
    // Opening a FIFO must not wait for a writer before the caller checks its type.
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
}

pub(crate) fn create_private(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(PRIVATE_FILE_MODE)
        .open(path)
}

pub(crate) static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
pub(crate) const PRIVATE_FILE_MODE: u32 = 0o600;

pub(crate) fn scratch() -> io::Result<File> {
    let (file, path) = named_scratch(&std::env::temp_dir(), None, PRIVATE_FILE_MODE)?;
    fs::remove_file(path)?;
    Ok(file)
}

pub(crate) fn named_scratch(
    directory: &Path,
    exclude_name: Option<&std::ffi::OsStr>,
    mode: u32,
) -> io::Result<(File, PathBuf)> {
    loop {
        let name = format!(
            ".nana-{}-{}",
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed)
        );
        if exclude_name
            .is_some_and(|excluded| excluded.eq_ignore_ascii_case(std::ffi::OsStr::new(&name)))
        {
            continue;
        }
        let path = directory.join(name);
        match OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&path)
        {
            Ok(file) => return Ok((file, path)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
}
