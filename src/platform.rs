//! OS operations shared by the editor, document storage and completion.
#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub(crate) use unix::*;

#[cfg(any(windows, test))]
mod windows;
#[cfg(windows)]
pub(crate) use windows::{PositionedIo, unbuffered_stdin};
#[cfg(windows)]
mod win_files;
#[cfg(windows)]
pub(crate) use win_files::*;

#[cfg(test)]
mod tests {
    use std::{
        io::{self, Read, Seek, Write},
        process::{Command, Stdio},
        time::{Duration, Instant},
    };

    #[test]
    fn redirected_input_preserves_remaining_bytes() -> io::Result<()> {
        const CHILD: &str = "NANA_TEST_REDIRECTED_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let mut prefix = [0; 3];
            super::unbuffered_stdin()?.read_exact(&mut prefix)?;
            assert_eq!(&prefix, b"abc");
            let mut rest = Vec::new();
            io::stdin().read_to_end(&mut rest)?;
            assert_eq!(rest, b"def");
            println!("input preserved");
            return Ok(());
        }

        let mut file = super::scratch()?;
        file.write_all(b"abcdef")?;
        file.rewind()?;
        for input in [Stdio::from(file), Stdio::piped()] {
            let mut child = Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "platform::tests::redirected_input_preserves_remaining_bytes",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .stdin(input)
                .stdout(Stdio::piped())
                .spawn()?;
            if let Some(mut pipe) = child.stdin.take() {
                pipe.write_all(b"abcdef")?;
            }
            let deadline = Instant::now() + Duration::from_secs(10);
            while child.try_wait()?.is_none() {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    child.wait()?;
                    panic!("redirected input child timed out");
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let output = child.wait_with_output()?;
            let report = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && report.contains("input preserved"),
                "{report}"
            );
        }
        Ok(())
    }
}
