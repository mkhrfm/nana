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


class UnicodeEditSaveAcceptance(unittest.TestCase):
    def test_japanese_and_emoji_input_selection_edit_save_and_reopen(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("seed\n", encoding="utf-8")
            process, terminal = self.launch(path)
            try:
                screen, shown = self.read_until(process, terminal, b"seed", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.decode(errors="replace"))

                # Insert Japanese and an emoji, select the four graphemes, and replace them.
                keys = "日本語🙂".encode("utf-8") + b"\x1b[1;2D" * 4 + "かな🚀".encode("utf-8") + b"\x13\x11"
                os.write(terminal, keys)
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "かな🚀seed\n")
            finally:
                self.close(process, terminal)

            process, terminal = self.launch(path)
            try:
                screen, shown = self.read_until(process, terminal, b"seed", 20)
                self.assertTrue(shown, "saved Unicode content was not rendered: " + screen.decode(errors="replace"))
                plain_screen = re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]", b"", screen)
                self.assertIn("かな🚀seed".encode("utf-8"), plain_screen)
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    @staticmethod
    def launch(path: Path) -> tuple[subprocess.Popen[bytes], int]:
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
        env = os.environ | {
            "TERM": "xterm-256color",
            "LC_ALL": "C.UTF-8",
            "XDG_CONFIG_HOME": str(path.parent / ".xdg-config"),
        }
        proc = subprocess.Popen(
            ["cargo", "run", "--quiet", "--locked", "--", str(path)],
            cwd=ROOT,
            env=env,
            stdin=slave,
            stdout=slave,
            stderr=slave,
            close_fds=True,
            start_new_session=True,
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
                if needle in re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]", b"", data):
                    break
        while select.select([fd], [], [], 0.02)[0]:
            try:
                data.extend(os.read(fd, 4096))
            except OSError:
                break
        plain = re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]", b"", data)
        return plain, needle in plain

    @staticmethod
    def wait_for_exit(proc: subprocess.Popen[bytes], fd: int, timeout: float) -> None:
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

    @classmethod
    def close(cls, proc: subprocess.Popen[bytes], fd: int) -> None:
        if proc.poll() is None:
            try:
                os.write(fd, b"\x11")
                cls.wait_for_exit(proc, fd, 2)
            except (OSError, subprocess.TimeoutExpired):
                proc.kill()
                cls.wait_for_exit(proc, fd, 2)
        os.close(fd)


if __name__ == "__main__":
    unittest.main()
