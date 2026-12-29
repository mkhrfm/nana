from __future__ import annotations

import fcntl
import os
import pty
import re
import select
import struct
import subprocess
import tempfile
import termios
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def plain_terminal_text(data: bytes) -> bytes:
    return re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]", b"", data)


def wait_for_exit(proc: subprocess.Popen[bytes], fd: int, timeout: float) -> None:
    # Drain terminal output while waiting, so PTY backpressure cannot block exit.
    deadline = time.monotonic() + timeout
    while proc.poll() is None:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise subprocess.TimeoutExpired(proc.args, timeout)
        ready, _, _ = select.select([fd], [], [], min(0.1, remaining))
        if ready:
            try:
                os.read(fd, 4096)
            except OSError:
                proc.wait(timeout=max(0.001, deadline - time.monotonic()))


class SelectionClipboardAcceptance(unittest.TestCase):
    def test_select_copy_cut_and_paste_with_keyboard(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("alpha\nbeta\n", encoding="utf-8")
            process, terminal = self.launch(
                path,
                '[keybindings.editor]\ncopy = ["ctrl+c"]\ncut = ["ctrl+x"]\npaste = ["ctrl+v"]\n',
            )
            try:
                screen, shown = self.read_until(process, terminal, b"alpha", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.decode(errors="replace"))
                # Copy "al" to the start of the second line, then cut "ph"
                # from the first line and paste it at the end of the second.
                os.write(terminal, b"\x1b[1;2C\x1b[1;2C\x03\x1b[B\x1b[H\x16\x1b[A\x1b[1;2C\x1b[1;2C\x18\x1b[B\x1b[F\x16\x13\x11")
                wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "ala\nalbetaph\n")
            finally:
                self.close(process, terminal)

    @staticmethod
    def launch(path: Path, config: str | None = None) -> tuple[subprocess.Popen[bytes], int]:
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
        env = os.environ | {
            "TERM": "xterm-256color",
            "LC_ALL": "C.UTF-8",
            "XDG_CONFIG_HOME": str(path.parent / ".xdg-config"),
        }
        args = ["cargo", "run", "--quiet", "--locked", "--"]
        if config is not None:
            config_path = path.parent / "config.toml"
            config_path.write_text(config, encoding="utf-8")
            args.extend(["--config", str(config_path)])
        args.append(str(path))
        proc = subprocess.Popen(
            args,
            cwd=ROOT, env=env, stdin=slave, stdout=slave, stderr=slave,
            close_fds=True, start_new_session=True,
        )
        os.close(slave)
        return proc, master

    @staticmethod
    def read_until(proc: subprocess.Popen[bytes], fd: int, needle: bytes, timeout: float) -> tuple[bytes, bool]:
        data = bytearray()
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline and proc.poll() is None:
            ready, _, _ = select.select([fd], [], [], 0.1)
            if ready:
                try:
                    data.extend(os.read(fd, 4096))
                except OSError:
                    break
                if needle in plain_terminal_text(data):
                    break
        while select.select([fd], [], [], 0.02)[0]:
            try:
                data.extend(os.read(fd, 4096))
            except OSError:
                break
        plain = plain_terminal_text(data)
        return plain, needle in plain

    @staticmethod
    def close(proc: subprocess.Popen[bytes], fd: int) -> None:
        if proc.poll() is None:
            try:
                os.write(fd, b"\x11")
                wait_for_exit(proc, fd, 2)
            except (OSError, subprocess.TimeoutExpired):
                proc.kill()
                wait_for_exit(proc, fd, 2)
        os.close(fd)


if __name__ == "__main__":
    unittest.main()
