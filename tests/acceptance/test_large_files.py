from __future__ import annotations

import fcntl
import hashlib
import os
import pty
import select
import struct
import subprocess
import tempfile
import termios
import time
import unittest
from pathlib import Path

from tests.acceptance import test_edit_save as edit_save
from tests.acceptance import test_status_bar as status

ROOT = Path(__file__).resolve().parents[2]


class LargeFileAcceptance(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        subprocess.run(["cargo", "build", "--locked", "--quiet"], cwd=ROOT, check=True)

    @staticmethod
    def launch(path: Path) -> tuple[subprocess.Popen[bytes], int]:
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
        process = subprocess.Popen(
            [str(ROOT / "target/debug/nana"), str(path)], stdin=slave, stdout=slave,
            stderr=slave, env=os.environ | {
                "TERM": "xterm-256color",
                "LC_ALL": "C.UTF-8",
                "XDG_CONFIG_HOME": str(path.parent / ".xdg-config"),
            },
            close_fds=True, start_new_session=True,
        )
        os.close(slave)
        return process, master

    @staticmethod
    def rss_kib(pid: int) -> int:
        return int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(pid)], text=True).strip())

    def test_first_frame_and_first_edit_are_bounded_for_gibibyte_files(self) -> None:
        self.check_bounded(False)

    def test_wrapped_frame_and_first_edit_are_bounded_for_gibibyte_files(self) -> None:
        self.check_bounded(True)

    def check_bounded(self, wrapped: bool) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-large-") as directory:
            for suffix in ("txt", "rs"):
                measurements = []
                for size in (8 * 1024**2, 512 * 1024**2, 8 * 1024**3):
                    path = Path(directory) / f"large.{suffix}"
                    with path.open("wb") as file:
                        file.write(b"READY_" + b"x" * (128 * 1024))
                        file.truncate(size)  # sparse, single long line: no full-line allocation
                    started = time.monotonic()
                    process, terminal = self.launch(path)
                    try:
                        screen, shown = edit_save.EditSaveAcceptance.read_until(process, terminal, b"UTF-8", 5)
                        if wrapped:
                            os.write(terminal, b"\x12wrap true\r")
                            wrapped_screen = status.TerminalScreen(30, 100)
                            wrapped_screen.feed(screen)
                            wrapped_shown = status.StatusBarAcceptance.read_until(
                                process, terminal, wrapped_screen,
                                lambda: "Wrap" in wrapped_screen.line(29), 5,
                            )
                            self.assertTrue(wrapped_shown, "Wrapped screen did not appear: " + wrapped_screen.line(29))
                        elapsed = time.monotonic() - started
                        self.assertTrue(shown, screen[-2000:].decode(errors="replace"))
                        self.assertIn(b"READY_", screen)
                        memory = self.rss_kib(process.pid)
                        os.write(terminal, b"!")
                        _, edited = edit_save.EditSaveAcceptance.read_until(process, terminal, b"[+]", 5)
                        self.assertTrue(edited, "First edit did not finish within the same bounded window")
                        memory = max(memory, self.rss_kib(process.pid))
                        measurements.append((size, elapsed, memory))
                        self.assertLess(memory, 192 * 1024, "RSS exceeded 192 MiB")
                        os.write(terminal, b"\x11")
                        prompt_screen, prompt = edit_save.EditSaveAcceptance.read_until(
                            process, terminal, b"[n] no", 5
                        )
                        self.assertTrue(
                            prompt,
                            "Ctrl+Q did not show the dirty-document prompt: "
                            + prompt_screen[-1000:].decode(errors="replace"),
                        )
                        os.write(terminal, b"n")
                        edit_save.wait_for_exit(process, terminal, 5)
                        self.assertEqual(process.returncode, 0)
                        self.assertEqual(path.stat().st_size, size)
                    finally:
                        edit_save.EditSaveAcceptance.close(process, terminal)
                self.assertLess(max(item[2] for item in measurements) - min(item[2] for item in measurements), 32 * 1024)
                self.assertLess(max(item[1] for item in measurements), max(2.0, measurements[0][1] + 1.0))
                print(f"\nlarge-file {suffix} wrap={wrapped} (bytes, first-frame seconds, RSS KiB): {measurements}")

    def test_save_preserves_unseen_tail_and_reopen_after_multiple_saves(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-large-save-") as directory:
            path = Path(directory) / "source.txt"
            block = b"unseen Japanese: \xe6\x97\xa5\xe6\x9c\xac\xe8\xaa\x9e\r\n" * 4096
            expected = hashlib.sha256()
            expected.update(b"!READY\r\n")
            with path.open("wb") as file:
                file.write(b"READY\r\n")
                for _ in range(128):
                    file.write(block)
                    expected.update(block)
                file.write(b"UNSEEN_TAIL\r\n")
                expected.update(b"UNSEEN_TAIL\r\n")
            process, terminal = self.launch(path)
            try:
                _, shown = edit_save.EditSaveAcceptance.read_until(process, terminal, b"UTF-8", 5)
                self.assertTrue(shown)
                os.write(terminal, b"!\x13\x11")
                edit_save.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                with path.open("rb") as file:
                    actual = hashlib.file_digest(file, "sha256").digest()
                self.assertEqual(actual, expected.digest())
                with path.open("rb") as file:
                    file.seek(-13, os.SEEK_END)
                    self.assertEqual(file.read(), b"UNSEEN_TAIL\r\n")
            finally:
                edit_save.EditSaveAcceptance.close(process, terminal)
            process, terminal = self.launch(path)
            try:
                _, shown = edit_save.EditSaveAcceptance.read_until(process, terminal, b"!READY", 5)
                self.assertTrue(shown)
                os.write(terminal, b"\x13\x11")
                edit_save.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                with path.open("rb") as file:
                    self.assertEqual(hashlib.file_digest(file, "sha256").digest(), expected.digest())
            finally:
                edit_save.EditSaveAcceptance.close(process, terminal)
