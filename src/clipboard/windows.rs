//! Each transfer runs in a short-lived process so delayed rendering has a deadline.
use super::{MAX_BYTES, supported, validate};
use std::{
    io::{self, IsTerminal, Read, Write},
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{GlobalFree, HGLOBAL, HWND},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
        Ole::CF_UNICODETEXT,
        StationsAndDesktops::{
            GetProcessWindowStation, GetUserObjectInformationW, UOI_FLAGS, USEROBJECTFLAGS,
        },
    },
    UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE, WSF_VISIBLE},
};

const FORMAT: u32 = CF_UNICODETEXT as u32;

pub(super) fn interactive() -> bool {
    let mut flags = USEROBJECTFLAGS::default();
    let ok = unsafe {
        GetUserObjectInformationW(
            GetProcessWindowStation(),
            UOI_FLAGS,
            (&raw mut flags).cast(),
            size_of::<USEROBJECTFLAGS>() as u32,
            null_mut(),
        )
    };
    ok != 0 && flags.dwFlags & WSF_VISIBLE as u32 != 0
}

pub(crate) fn worker() -> io::Result<bool> {
    let mut args = std::env::args_os().skip(1);
    let Some(op) = args.next() else {
        return Ok(false);
    };
    if args.next().is_some() || (op != "--nana-clipboard-write" && op != "--nana-clipboard-read") {
        return Ok(false);
    }
    supported()?;
    if io::stdin().is_terminal() || io::stdout().is_terminal() {
        return Err(io::Error::other("clipboard: expected redirected handles"));
    }
    if op == "--nana-clipboard-write" {
        let mut text = String::new();
        io::stdin()
            .take(MAX_BYTES as u64 + 1)
            .read_to_string(&mut text)?;
        write_text(&text)?;
    } else {
        let mut output = io::stdout().lock();
        output.write_all(read_text()?.as_bytes())?;
        output.flush()?;
    }
    Ok(true)
}

struct Clipboard(HWND);
impl Clipboard {
    fn open() -> io::Result<Self> {
        // EmptyClipboard needs a real owner for the subsequent SetClipboardData.
        let window = unsafe {
            CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if window.is_null() {
            return Err(io::Error::last_os_error());
        }
        if unsafe { OpenClipboard(window) } == 0 {
            let error = io::Error::last_os_error();
            unsafe { DestroyWindow(window) };
            return Err(error);
        }
        Ok(Self(window))
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
            DestroyWindow(self.0);
        }
    }
}

struct Allocation(HGLOBAL);
impl Drop for Allocation {
    fn drop(&mut self) {
        unsafe { GlobalFree(self.0) };
    }
}

fn write_text(text: &str) -> io::Result<()> {
    validate(text)?;
    if text.contains('\0') {
        return Err(io::Error::other("clipboard: embedded NUL"));
    }
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // The movable allocation is ours until Windows accepts it.
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, size_of_val(wide.as_slice()));
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let allocation = Allocation(handle);
        let dst = GlobalLock(handle).cast::<u16>();
        if dst.is_null() {
            return Err(io::Error::last_os_error());
        }
        dst.copy_from_nonoverlapping(wide.as_ptr(), wide.len());
        GlobalUnlock(handle);
        let _clipboard = Clipboard::open()?;
        if EmptyClipboard() == 0 || SetClipboardData(FORMAT, handle).is_null() {
            return Err(io::Error::last_os_error());
        }
        std::mem::forget(allocation);
    }
    Ok(())
}

fn read_text() -> io::Result<String> {
    let _clipboard = Clipboard::open()?;
    // Keep the borrowed data locked only while inspecting the bounded prefix.
    unsafe {
        let data = GetClipboardData(FORMAT);
        if data.is_null() {
            return Err(io::Error::other("clipboard: no text"));
        }
        let count = (GlobalSize(data) / size_of::<u16>()).min(MAX_BYTES + 1);
        let src = GlobalLock(data).cast::<u16>();
        if src.is_null() {
            return Err(io::Error::last_os_error());
        }
        // Allocation padding beyond the terminator need not contain initialized text.
        let units = (0..count).map(|index| src.add(index).read());
        let result = decode(units);
        GlobalUnlock(data);
        result
    }
}

fn decode(units: impl Iterator<Item = u16>) -> io::Result<String> {
    let mut text = String::new();
    let mut terminated = false;
    let content = units.take_while(|&unit| {
        terminated = unit == 0;
        !terminated
    });
    for ch in char::decode_utf16(content) {
        text.push(ch.map_err(|_| io::Error::other("clipboard: invalid UTF-16"))?);
        validate(&text)?;
    }
    if !terminated {
        return Err(io::Error::other(
            "clipboard: oversized or unterminated text",
        ));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_timeout() {
        let result = super::super::run(
            std::env::current_exe().unwrap(),
            &[
                "--exact",
                "clipboard::windows::tests::sleeping_child",
                "--ignored",
            ],
            None,
            std::time::Duration::from_millis(150),
        );
        assert!(result.unwrap_err().to_string().contains("timed out"));
    }

    #[test]
    #[ignore = "timeout test child"]
    fn sleeping_child() {
        std::thread::sleep(std::time::Duration::from_secs(5));
    }

    #[test]
    fn format_limits() {
        let decode = |units: &[u16]| super::decode(units.iter().copied());
        assert_eq!(decode(&[0, 1]).unwrap(), "");
        assert!(decode(&[65]).is_err());
        assert!(decode(&[0xd800, 0]).is_err());
        let mut wide = vec![0x00e9; MAX_BYTES / 2];
        wide.push(0);
        assert_eq!(decode(&wide).unwrap().len(), MAX_BYTES);
        wide.insert(0, 65);
        assert!(decode(&wide).is_err());
    }

    #[test]
    #[ignore = "requires a dedicated process with window station creation rights"]
    fn isolated_roundtrip() {
        use windows_sys::Win32::{
            Foundation::GENERIC_ALL, System::StationsAndDesktops::*,
            UI::WindowsAndMessaging::CWF_CREATE_ONLY,
        };
        // The station belongs to the entire process. Require a dedicated invocation.
        assert!(
            std::env::args()
                .collect::<Vec<_>>()
                .windows(2)
                .any(|args| args == ["--exact", "clipboard::windows::tests::isolated_roundtrip"])
        );
        let name: Vec<_> = format!("nana-test-{}\0", std::process::id())
            .encode_utf16()
            .collect();
        unsafe {
            let station = CreateWindowStationW(name.as_ptr(), CWF_CREATE_ONLY, GENERIC_ALL, null());
            assert!(
                !station.is_null(),
                "station: {}",
                io::Error::last_os_error()
            );
            assert_ne!(SetProcessWindowStation(station), 0);
            assert_eq!(GetProcessWindowStation(), station);
            let desktop = CreateDesktopW(
                windows_sys::w!("test"),
                null(),
                null(),
                0,
                GENERIC_ALL,
                null(),
            );
            assert!(
                !desktop.is_null(),
                "desktop: {}",
                io::Error::last_os_error()
            );
            assert_ne!(SetThreadDesktop(desktop), 0);
        }
        assert!(!interactive());
        assert!(!super::super::available());
        let text = "日本語😀\r\nline\n";
        write_text(text).unwrap();
        assert_eq!(read_text().unwrap(), text);
        assert!(write_text("a\0b").is_err());
        assert!(write_text(&"a".repeat(MAX_BYTES + 1)).is_err());
        let lock = Clipboard::open().unwrap();
        assert!(write_text("blocked").is_err());
        drop(lock);
        assert_eq!(read_text().unwrap(), text);
    }
}
