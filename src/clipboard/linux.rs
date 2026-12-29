use super::*;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

const TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub(super) struct Backend {
    writer: PathBuf,
    reader: PathBuf,
    write_args: &'static [&'static str],
    read_args: &'static [&'static str],
}

#[cfg(target_os = "linux")]
pub(super) fn detect() -> Option<Backend> {
    let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    select(
        Path::new("/usr/bin"),
        set("WAYLAND_DISPLAY"),
        set("DISPLAY"),
    )
}

#[cfg(target_os = "linux")]
pub(super) fn backend() -> io::Result<Backend> {
    detect().ok_or_else(|| io::Error::other("clipboard: Linux tools unavailable"))
}

fn select(bin: &Path, wayland: bool, x11: bool) -> Option<Backend> {
    let executable = |path: &Path| {
        path.is_file()
            && std::ffi::CString::new(path.as_os_str().as_bytes()).is_ok_and(|name| {
                // SAFETY: name is a live NUL-terminated path for this call.
                unsafe {
                    libc::faccessat(libc::AT_FDCWD, name.as_ptr(), libc::X_OK, libc::AT_EACCESS)
                        == 0
                }
            })
    };
    let writer = bin.join("wl-copy");
    let reader = bin.join("wl-paste");
    if wayland && executable(&writer) && executable(&reader) {
        return Some(Backend {
            writer,
            reader,
            write_args: &["--type", "text/plain;charset=utf-8"],
            read_args: &["--no-newline", "--type", "text"],
        });
    }
    let xclip = bin.join("xclip");
    (x11 && executable(&xclip)).then(|| Backend {
        writer: xclip.clone(),
        reader: xclip,
        write_args: &["-selection", "clipboard", "-target", "UTF8_STRING", "-in"],
        read_args: &["-selection", "clipboard", "-target", "UTF8_STRING", "-out"],
    })
}

impl Backend {
    pub(super) fn paste(&self) -> io::Result<String> {
        run(&self.reader, self.read_args, None, TIMEOUT)
    }

    pub(super) fn copy(&self, mut input: File) -> io::Result<()> {
        let mut text = String::new();
        input.read_to_string(&mut text)?;
        validate(&text)?;
        input.rewind()?;
        run(&self.writer, self.write_args, Some(input), TIMEOUT)?;
        // Both writers can fork a selection owner. Check before allowing a cut.
        if self.paste()? != text {
            return Err(io::Error::other("clipboard: copy verification failed"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write, os::unix::fs::PermissionsExt};

    #[test]
    fn timeout_stops_pending_transfer() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("nana-transfer-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let result = run(
            "/bin/sh",
            &[
                "-c",
                r#"(touch "$1/started"; sleep 1; touch "$1/late") & wait"#,
                "transfer",
                dir.to_str().unwrap(),
            ],
            None,
            Duration::from_millis(500),
        );
        assert!(result.unwrap_err().to_string().contains("timed out"));
        assert!(dir.join("started").exists());
        std::thread::sleep(Duration::from_millis(800));
        assert!(!dir.join("late").exists());
        fs::remove_dir_all(dir)
    }

    #[test]
    fn linux_tools_and_roundtrip() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("nana-tools-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let install = |name: &str| -> io::Result<()> {
            let path = dir.join(name);
            fs::write(
                &path,
                r#"#!/bin/sh
case "${0##*/} $*" in
  "wl-copy --type text/plain;charset=utf-8"|"xclip -selection clipboard -target UTF8_STRING -in") cat > "${0%/*}/data" ;;
  "wl-paste --no-newline --type text"|"xclip -selection clipboard -target UTF8_STRING -out") cat "${0%/*}/data" ;;
  *) exit 1 ;;
esac
"#,
            )?;
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        };
        let text = "日本🙂\r\nabc\n";
        let input = || -> io::Result<File> {
            let mut file = scratch()?;
            file.write_all(text.as_bytes())?;
            file.rewind()?;
            Ok(file)
        };
        assert!(select(&dir, true, true).is_none());
        install("wl-copy")?;
        install("xclip")?;
        assert!(select(&dir, false, false).is_none());
        assert!(select(&dir, true, false).is_none());
        let x = select(&dir, true, true).unwrap();
        assert!(x.writer.ends_with("xclip"));
        x.copy(input()?)?;
        assert_eq!(x.paste()?, text);
        install("wl-paste")?;
        fs::set_permissions(dir.join("wl-copy"), fs::Permissions::from_mode(0o600))?;
        assert!(select(&dir, true, false).is_none());
        fs::set_permissions(dir.join("wl-copy"), fs::Permissions::from_mode(0o700))?;
        let wl = select(&dir, true, true).unwrap();
        assert!(wl.writer.ends_with("wl-copy"));
        wl.copy(input()?)?;
        assert_eq!(wl.paste()?, text);
        fs::write(&wl.reader, "#!/bin/sh\nprintf changed\n")?;
        assert!(wl.copy(input()?).is_err());
        fs::write(&wl.writer, "#!/bin/sh\nexit 1\n")?;
        assert!(wl.copy(input()?).is_err());
        fs::remove_dir_all(dir)
    }
}
