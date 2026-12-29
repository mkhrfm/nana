//! Bounded clipboard transport, independent of editor state.
use crate::document::scratch;
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub const MAX_BYTES: usize = 8 * 1024 * 1024;

#[cfg(any(target_os = "linux", all(test, unix)))]
mod linux;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::worker;

pub mod osc52;

pub fn ssh() -> bool {
    ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"]
        .iter()
        .any(|name| std::env::var_os(name).is_some())
}

pub fn available() -> bool {
    if ssh() {
        return false;
    }
    #[cfg(windows)]
    return windows::interactive();
    #[cfg(target_os = "linux")]
    return linux::detect().is_some();
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        cfg!(target_os = "macos")
            && ["/usr/bin/pbcopy", "/usr/bin/pbpaste"]
                .iter()
                .all(|path| std::path::Path::new(path).is_file())
    }
}

pub fn validate(text: &str) -> io::Result<()> {
    if text.len() > MAX_BYTES {
        return Err(io::Error::other("clipboard: 8 MiB limit exceeded"));
    }
    Ok(())
}

fn run(
    program: impl AsRef<std::ffi::OsStr>,
    args: &[&str],
    input: Option<File>,
    timeout: Duration,
) -> io::Result<String> {
    let mut output = scratch()?;
    let mut command = Command::new(program);
    #[cfg(not(target_os = "linux"))]
    command.env("LC_ALL", "en_US.UTF-8");
    #[cfg(target_os = "linux")]
    command.env("PATH", "/usr/bin:/bin");
    #[cfg(any(target_os = "linux", all(test, unix)))]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .args(args)
        .stdin(input.map(Stdio::from).unwrap_or_else(Stdio::null))
        .stdout(Stdio::from(output.try_clone()?))
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + timeout;
    let mut reaped = false;
    let result = (|| {
        loop {
            if output.metadata()?.len() > MAX_BYTES as u64 {
                return Err(io::Error::other("clipboard: 8 MiB limit exceeded"));
            }
            if let Some(status) = child.try_wait()? {
                reaped = true;
                if !status.success() {
                    return Err(io::Error::other("clipboard: command failed"));
                }
                break;
            }
            if Instant::now() >= deadline {
                return Err(io::Error::other("clipboard: command timed out"));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        output.seek(SeekFrom::Start(0))?;
        let mut bytes = Vec::new();
        output
            .take((MAX_BYTES + 1) as u64)
            .read_to_end(&mut bytes)?;
        let text =
            String::from_utf8(bytes).map_err(|_| io::Error::other("clipboard: invalid UTF-8"))?;
        validate(&text)?;
        Ok(text)
    })();
    if !reaped {
        #[cfg(any(target_os = "linux", all(test, unix)))]
        {
            // wl-paste can fork a helper that still holds our output file.
            // The unreaped group leader pins its PID until wait below.
            let group = child.id() as libc::pid_t;
            // SAFETY: process_group(0) assigned this child its own group.
            unsafe { libc::kill(-group, libc::SIGKILL) };
        }
        let _ = child.kill();
    }
    let _ = child.wait();
    result
}

fn supported() -> io::Result<()> {
    if !available() {
        return Err(io::Error::other(
            "clipboard: supported only in a local session with clipboard access",
        ));
    }
    Ok(())
}

pub fn copy(mut input: File) -> io::Result<()> {
    supported()?;
    if input.metadata()?.len() > MAX_BYTES as u64 {
        return Err(io::Error::other("clipboard: 8 MiB limit exceeded"));
    }
    input.seek(SeekFrom::Start(0))?;
    #[cfg(windows)]
    return run(
        std::env::current_exe()?,
        &["--nana-clipboard-write"],
        Some(input),
        Duration::from_secs(2),
    )
    .map(|_| ());
    #[cfg(target_os = "linux")]
    return linux::backend()?.copy(input);
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        let mut text = String::new();
        input.read_to_string(&mut text)?;
        if text.starts_with("{\\rtf") || text.starts_with("%!PS-Adobe") {
            return Err(io::Error::other(
                "clipboard: RTF/EPS headers are not supported",
            ));
        }
        input.seek(SeekFrom::Start(0))?;
        run("/usr/bin/pbcopy", &[], Some(input), Duration::from_secs(2)).map(|_| ())
    }
}

pub fn paste() -> io::Result<String> {
    supported()?;
    #[cfg(windows)]
    return run(
        std::env::current_exe()?,
        &["--nana-clipboard-read"],
        None,
        Duration::from_secs(2),
    );
    #[cfg(target_os = "linux")]
    return linux::backend()?.paste();
    #[cfg(all(unix, not(target_os = "linux")))]
    run(
        "/usr/bin/pbpaste",
        &["-Prefer", "txt"],
        None,
        Duration::from_secs(2),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn transport_checks_errors_and_reaps_timeout() {
        assert!(run("/bin/sh", &["-c", "exit 1"], None, Duration::from_secs(1)).is_err());
        assert!(
            run(
                "/nonexistent/nana-clipboard",
                &[],
                None,
                Duration::from_secs(1)
            )
            .is_err()
        );
        assert!(
            run(
                "/bin/sh",
                &["-c", "printf '\\377'"],
                None,
                Duration::from_secs(1)
            )
            .is_err()
        );
        let start = Instant::now();
        assert!(run("/bin/sleep", &["10"], None, Duration::from_millis(30)).is_err());
        assert!(start.elapsed() < Duration::from_secs(1));
        assert_eq!(
            run(
                "/bin/sh",
                &["-c", "printf 'hello\\n'"],
                None,
                Duration::from_secs(1)
            )
            .unwrap(),
            "hello\n"
        );
    }
    #[test]
    fn size_boundary() {
        assert!(validate(&"a".repeat(MAX_BYTES)).is_ok());
        assert!(validate(&"a".repeat(MAX_BYTES + 1)).is_err());
        #[cfg(unix)]
        assert!(
            run(
                "/bin/sh",
                &["-c", "head -c 8388609 /dev/zero"],
                None,
                Duration::from_secs(2)
            )
            .is_err()
        );
    }
}
