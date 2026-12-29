#![cfg(windows)]

use std::{
    fs,
    io::{self, Read, Write},
    mem::size_of,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    System::{Console::*, Threading::*},
};

struct Console(HPCON);
impl Drop for Console {
    fn drop(&mut self) {
        unsafe { ClosePseudoConsole(self.0) }
    }
}

struct Attributes(LPPROC_THREAD_ATTRIBUTE_LIST);
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.0) }
    }
}

struct Child(OwnedHandle);
impl Drop for Child {
    fn drop(&mut self) {
        unsafe {
            let handle = self.0.as_raw_handle();
            if WaitForSingleObject(handle, 0) != WAIT_OBJECT_0 {
                TerminateProcess(handle, 1);
                WaitForSingleObject(handle, 3000);
            }
        }
    }
}

fn check(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn editor_executable() -> io::Result<PathBuf> {
    let sibling = std::env::current_exe()?.with_file_name("nana.exe");
    Ok(if sibling.is_file() {
        sibling
    } else {
        PathBuf::from(env!("CARGO_BIN_EXE_nana"))
    })
}

#[test]
fn ssh_clipboard_refusal() -> io::Result<()> {
    let output = std::process::Command::new(editor_executable()?)
        .env("SSH_CONNECTION", "test")
        .arg("--nana-clipboard-read")
        .output()?;
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("clipboard: supported only"));
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Config {
    Explicit,
    AppData,
}

fn spawn(
    console: &Console,
    dir: &Path,
    file: Option<&Path>,
    read_only: bool,
    config: Config,
) -> io::Result<Child> {
    let exe = editor_executable()?;
    let app: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
    let mut args = String::from("nana.exe");
    if config == Config::Explicit {
        args.push_str(" --config internal.toml");
    }
    if read_only {
        args.push_str(" --read-only");
    }
    if let Some(path) = file {
        args.push_str(&format!(" \"{}\"", path.display()));
    }
    let mut command: Vec<_> = args.encode_utf16().chain([0]).collect();
    let cwd: Vec<_> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut environment = Vec::new();
    let mut vars: Vec<_> = std::env::vars_os()
        .filter(|(name, _)| !name.eq_ignore_ascii_case("NANA_KEY_LOG"))
        .collect();
    if config == Config::AppData {
        vars.retain(|(name, _)| {
            !["APPDATA", "HOME", "XDG_CONFIG_HOME"]
                .iter()
                .any(|key| name.eq_ignore_ascii_case(key))
        });
        vars.push(("APPDATA".into(), dir.join("appdata").into_os_string()));
        vars.sort_by_key(|(name, _)| name.to_ascii_uppercase());
    }
    for (name, value) in vars {
        environment.extend(name.encode_wide());
        environment.push(b'=' as u16);
        environment.extend(value.encode_wide());
        environment.push(0);
    }
    environment.push(0);
    // The backing allocation must remain aligned and live through DeleteProcThreadAttributeList.
    unsafe {
        let mut bytes = 0;
        InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut bytes);
        if bytes == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        let list = storage.as_mut_ptr().cast();
        check(InitializeProcThreadAttributeList(list, 1, 0, &mut bytes))?;
        let attrs = Attributes(list);
        check(UpdateProcThreadAttribute(
            attrs.0,
            0,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
            console.0 as *const _,
            size_of::<HPCON>(),
            null_mut(),
            null(),
        ))?;
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.lpAttributeList = attrs.0;
        let mut info = PROCESS_INFORMATION::default();
        check(CreateProcessW(
            app.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_NEW_PROCESS_GROUP,
            environment.as_ptr().cast(),
            cwd.as_ptr(),
            &startup.StartupInfo,
            &mut info,
        ))?;
        drop(OwnedHandle::from_raw_handle(info.hThread));
        Ok(Child(OwnedHandle::from_raw_handle(info.hProcess)))
    }
}

fn wait_for(label: &str, mut ready: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(12);
    while !ready() {
        assert!(Instant::now() < until, "timeout waiting for {label}");
        thread::sleep(Duration::from_millis(20));
    }
}

// AttachConsole changes process-wide state. Only this detached helper attaches.
#[test]
#[ignore = "invoked by the Ctrl+Break tests in a detached process"]
fn send_break() -> io::Result<()> {
    let Ok(target) = std::env::var("NANA_TEST_BREAK_PID") else {
        return Ok(());
    };
    let pid = target.parse::<u32>().expect("child PID");
    assert!(pid != 0 && pid != u32::MAX);
    unsafe {
        check(AttachConsole(pid))?;
        check(GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid))
    }
}

fn request_break(child: &Child) -> io::Result<()> {
    use std::process::Command;
    let pid = unsafe { GetProcessId(child.0.as_raw_handle()) };
    assert_ne!(pid, 0);
    let mut helper = Command::new(std::env::current_exe()?)
        .args(["--ignored", "--exact", "send_break"])
        .creation_flags(DETACHED_PROCESS)
        .env("NANA_TEST_BREAK_PID", pid.to_string())
        .spawn()?;
    if unsafe { WaitForSingleObject(helper.as_raw_handle(), 5000) } != WAIT_OBJECT_0 {
        helper.kill()?;
        // Windows releases the process handle on drop even if termination is delayed.
        unsafe { WaitForSingleObject(helper.as_raw_handle(), 1000) };
        return Err(io::Error::new(io::ErrorKind::TimedOut, "Ctrl+Break helper"));
    }
    assert!(helper.wait()?.success(), "Ctrl+Break delivery failed");
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Exit {
    Quit,
    Collision,
    Clean,
    ReadOnly,
    Untitled,
    TooLong,
}

fn run(case: &str, initial: &str, steps: &[(&str, &str)]) -> io::Result<()> {
    session(case, initial, steps, Exit::Quit, Config::Explicit)
}

const APPDATA_FILES: [(&str, &str); 2] = [
    (
        "config.toml",
        "[keybindings.editor]\r\nline-end = ['ctrl+f']\r\n",
    ),
    ("AGENTS.md", "個別の指示\r\n"),
];

fn prepare_appdata(dir: &Path) -> io::Result<()> {
    let exe = editor_executable()?;
    let run_cli = |flag: &str| -> io::Result<String> {
        let output = std::process::Command::new(&exe)
            .current_dir(dir)
            .env_remove("HOME")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("NANA_KEY_LOG")
            .env("APPDATA", dir.join("appdata"))
            .arg(flag)
            .output()?;
        assert!(output.status.success(), "{flag}: {output:?}");
        Ok(String::from_utf8(output.stdout).unwrap())
    };
    let folder = dir.join("appdata").join("nana");
    let config = folder.join("config.toml");
    let instructions = folder.join("AGENTS.md");
    let report = |verb: &str| {
        format!(
            "{verb} {}\n{verb} {}\n",
            config.display(),
            instructions.display()
        )
    };
    assert_eq!(run_cli("--init-config")?, report("Created"));
    for (name, contents) in APPDATA_FILES {
        let path = folder.join(name);
        assert!(path.is_file());
        fs::write(path, contents)?;
    }
    assert_eq!(run_cli("--init-config")?, report("Kept"));
    for (name, contents) in APPDATA_FILES {
        let path = folder.join(name);
        assert_eq!(fs::read(path)?, contents.as_bytes());
    }
    assert_eq!(
        run_cli("--check-config")?,
        format!(
            "Configuration: {}\nSource: auto-discovery\nStatus: valid\n",
            config.display()
        )
    );
    Ok(())
}

fn session(
    case: &str,
    initial: &str,
    steps: &[(&str, &str)],
    exit: Exit,
    config: Config,
) -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!(
        "nana-conpty-{case}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir)?;
    let name = if exit == Exit::TooLong {
        "a".repeat(252)
    } else {
        "日本語 test.txt".into()
    };
    let path = dir.join(&name);
    let named = exit != Exit::Untitled;
    if named {
        fs::write(&path, initial)?;
    }
    let mut expected = Vec::new();
    if config == Config::AppData {
        prepare_appdata(&dir)?;
    } else {
        let config = dir.join("internal.toml");
        let bindings = r#"[keybindings.editor]
copy = ["ctrl+c"]
cut = ["ctrl+x"]
paste = ["ctrl+v"]
"#;
        fs::write(&config, bindings)?;
        expected.push((config, bindings.to_owned()));
    }
    if exit == Exit::Collision {
        for (suffix, data) in [(".save", "first"), (".save.1", "second")] {
            let backup = dir.join(format!("{name}{suffix}"));
            fs::write(&backup, data)?;
            expected.push((backup, data.to_owned()));
        }
    }
    let (input, mut keys) = io::pipe()?;
    let (mut output, writer) = io::pipe()?;
    let mut handle = 0;
    let result = unsafe {
        CreatePseudoConsole(
            COORD { X: 96, Y: 25 },
            input.as_raw_handle(),
            writer.as_raw_handle(),
            0,
            &mut handle,
        )
    };
    assert_eq!(result, 0, "CreatePseudoConsole");
    let console = Console(handle);
    drop((input, writer));
    let screen = Arc::new(Mutex::new(Vec::new()));
    let capture = screen.clone();
    let reader = thread::spawn(move || {
        let mut buf = [0; 8192];
        while let Ok(n) = output.read(&mut buf) {
            if n == 0 {
                break;
            }
            let mut bytes = capture.lock().unwrap();
            if bytes.len() < 1024 * 1024 {
                bytes.extend_from_slice(&buf[..n]);
            }
        }
    });
    let child = spawn(
        &console,
        &dir,
        named.then_some(&path),
        exit == Exit::ReadOnly,
        config,
    )?;
    wait_for("initial rendering", || {
        let ready = if named { b"arker" } else { b"UTF-8" };
        screen.lock().unwrap().windows(5).any(|w| w == ready)
    });
    if exit == Exit::Quit {
        let size = COORD { X: 70, Y: 32 };
        assert_eq!(unsafe { ResizePseudoConsole(console.0, size) }, 0);
        if steps.is_empty() {
            wait_for("newly visible row after resize", || {
                screen.lock().unwrap().windows(8).any(|w| w == b"revealed")
            });
        }
        for (sequence, expected) in steps {
            keys.write_all(sequence.as_bytes())?;
            keys.write_all(b"\x13")?;
            wait_for(expected, || {
                fs::read(&path).is_ok_and(|s| s == expected.as_bytes())
            });
        }
        keys.write_all(b"\x11")?;
    } else {
        if exit != Exit::Clean {
            keys.write_all(b"Z")?;
            wait_for("edited screen", || {
                screen.lock().unwrap().windows(2).any(|w| w == b"+]")
            });
        }
        request_break(&child)?;
    }
    unsafe {
        let process = child.0.as_raw_handle();
        assert_eq!(WaitForSingleObject(process, 10000), WAIT_OBJECT_0, "{case}");
        let mut status = 0;
        check(GetExitCodeProcess(process, &mut status))?;
        assert_eq!(status, u32::from(exit == Exit::TooLong), "{case}");
    }
    drop((child, keys, console));
    reader.join().unwrap();
    if exit != Exit::Quit {
        let output = screen.lock().unwrap();
        let leave = b"\x1b[?1049l";
        assert!(
            output.windows(leave.len()).any(|w| w == leave),
            "alternate screen still active: {case}"
        );
    }
    if exit == Exit::TooLong {
        assert!(screen.lock().unwrap().windows(5).any(|w| w == b"nana:"));
    }
    if exit == Exit::Collision {
        expected.push((
            dir.join(format!("{name}.save.2")),
            "\u{feff}Zmarker\r\n".into(),
        ));
    }
    if exit == Exit::Untitled {
        expected.push((dir.join("nana.save"), "Z".into()));
    }
    if named {
        let original = steps.last().map_or(initial, |(_, saved)| *saved);
        expected.push((path, original.to_owned()));
    }
    if config == Config::AppData {
        let folder = dir.join("appdata").join("nana");
        for (name, contents) in APPDATA_FILES {
            let path = folder.join(name);
            assert_eq!(fs::read(&path)?, contents.as_bytes());
            fs::remove_file(path)?;
        }
        fs::remove_dir(folder)?;
        fs::remove_dir(dir.join("appdata"))?;
    }
    assert_eq!(fs::read_dir(&dir)?.count(), expected.len(), "{case}");
    for (file, data) in expected {
        assert_eq!(fs::read(&file)?, data.as_bytes(), "{case}");
        fs::remove_file(file)?;
    }
    fs::remove_dir(dir)
}

#[test]
fn appdata_config() -> io::Result<()> {
    session(
        "config",
        "marker\r\n",
        &[("\x06Z", "markerZ\r\n")],
        Exit::Quit,
        Config::AppData,
    )
}

#[test]
fn editing() -> io::Result<()> {
    run(
        "edit",
        "marker\n😀\n",
        &[
            ("\x1b[1;2C\x03\x1b[F\x16", "markerm\n😀\n"),
            ("\x1a", "marker\n😀\n"),
            ("\x19", "markerm\n😀\n"),
            ("\x1b[1;2D\x1b[1;2D\x18", "marke\n😀\n"),
            ("\x1b[H\x16日本", "rm日本marke\n😀\n"),
        ],
    )
}

#[test]
fn search_replace() -> io::Result<()> {
    run(
        "search",
        "\u{feff}marker\r\ncat\r\n",
        &[
            ("\x07cat\rX", "\u{feff}marker\r\nXcat\r\n"),
            ("\x12replace cat dog\r", "\u{feff}marker\r\nXdog\r\n"),
        ],
    )
}

#[test]
fn resize() -> io::Result<()> {
    let text = format!("marker{}revealed", "\n".repeat(27));
    run("resize", &text, &[])
}

macro_rules! emergency_case {
    ($test:ident, $exit:ident) => {
        #[test]
        fn $test() -> io::Result<()> {
            session(
                stringify!($test),
                "\u{feff}marker\r\n",
                &[],
                Exit::$exit,
                Config::Explicit,
            )
        }
    };
}
emergency_case!(break_collision, Collision);
emergency_case!(break_clean, Clean);
emergency_case!(break_read_only, ReadOnly);
emergency_case!(break_untitled, Untitled);
emergency_case!(break_failure, TooLong);
