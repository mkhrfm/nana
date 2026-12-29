"""Single bracketed-paste receive bounds, recovery, and signal responsiveness."""
from __future__ import annotations

import fcntl
import hashlib
import os
import pty
import select
import signal
import struct
import subprocess
import tempfile
import termios
import time
import unittest
from pathlib import Path

from tests.acceptance.test_selection_clipboard import plain_terminal_text

ROOT = Path(__file__).resolve().parents[2]
LIMIT = 8 * 1024**2
CHUNK = b"x" * (64 * 1024)
START, END = b"\x1b[200~", b"\x1b[201~"


class Receiver:
    def __init__(self, path: Path, untitled: bool = False):
        self.path = path
        self.master, self.slave = pty.openpty()
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
        self.original_termios = termios.tcgetattr(self.slave)
        config = path.parent / "config.toml"
        config.write_text('[keybindings.editor]\ncopy = ["ctrl+c"]\ncut = ["ctrl+x"]\npaste = ["ctrl+v"]\n')
        self.proc = subprocess.Popen(
            [str(ROOT / "target/debug/nana"), "--config", str(config)] + ([] if untitled else [str(path)]),
            cwd=path.parent,
            stdin=self.slave, stdout=self.slave, stderr=self.slave,
            env=os.environ | {"TERM": "xterm-256color", "LC_ALL": "C.UTF-8", "XDG_CONFIG_HOME": str(path.parent / ".config")},
            close_fds=True, start_new_session=True,
        )
        os.set_blocking(self.master, False)
        self.screen = bytearray()
        self.peak_rss = 0
        self.next_sample = 0.0
        try:
            self.wait(lambda: b"\x1b[?2004h" in self.screen and (b"[untitled]" if untitled else b"alpha") in plain_terminal_text(self.screen), 5)
            self.baseline_rss = self.rss()
            self.peak_rss = self.baseline_rss
        except BaseException:
            self.close()
            raise

    def rss(self) -> int:
        return int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(self.proc.pid)], text=True).strip())

    def drain(self) -> None:
        while select.select([self.master], [], [], 0)[0]:
            try:
                data = os.read(self.master, 65536)
            except (BlockingIOError, OSError):
                return
            if not data:
                return
            self.screen.extend(data)
            # Output capture is bounded independently from the streamed payload.
            if len(self.screen) > 256 * 1024:
                del self.screen[:-128 * 1024]

    def sample(self) -> None:
        now = time.monotonic()
        if now >= self.next_sample and self.proc.poll() is None:
            self.peak_rss = max(self.peak_rss, self.rss())
            self.next_sample = now + 0.05

    def write(self, data: bytes, deadline: float | None = None) -> None:
        deadline = deadline or time.monotonic() + 60
        remaining = memoryview(data)
        while remaining:
            if time.monotonic() >= deadline or self.proc.poll() is not None:
                raise AssertionError("PTY transfer deadline/process exit")
            ready, writable, _ = select.select([self.master], [self.master], [], 0.02)
            if ready:
                self.drain()
            if writable:
                try:
                    sent = os.write(self.master, remaining)
                    remaining = remaining[sent:]
                except BlockingIOError:
                    pass
            self.sample()

    def stream(self, size: int, chunk: bytes = CHUNK) -> None:
        deadline = time.monotonic() + 60
        for offset in range(0, size, len(chunk)):
            self.write(chunk[:min(len(chunk), size-offset)], deadline)
        self.drain()
        self.sample()

    def wait(self, predicate, timeout: float) -> None:
        deadline = time.monotonic() + timeout
        while not predicate():
            if time.monotonic() >= deadline or self.proc.poll() is not None:
                raise AssertionError("PTY observation deadline/process exit: " + repr(bytes(self.screen[-1000:])))
            select.select([self.master], [], [], 0.01)
            self.drain()
            self.sample()

    def close(self) -> None:
        if self.proc.poll() is None:
            self.proc.kill()
            self.proc.wait(timeout=2)
        os.close(self.master)
        os.close(self.slave)


class TerminalPasteReceiveAcceptance(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        subprocess.run(["cargo", "build", "--locked", "--quiet"], cwd=ROOT, check=True)

    def test_streamed_exact_limit_paste_saves_intact(self):
        with tempfile.TemporaryDirectory(prefix="nana-paste-limit-") as directory:
            path = Path(directory) / "source.txt"
            path.write_bytes(b"alpha\n")
            receiver = Receiver(path)
            try:
                receiver.write(START)
                receiver.stream(LIMIT)
                receiver.write(END + b"!\x13")
                # Allow the debug build to process and save the full 8 MiB
                # on shared runners before checking the saved bytes.
                receiver.wait(lambda: path.stat().st_size == LIMIT + 7, 10)
                expected = hashlib.sha256()
                for _ in range(LIMIT // len(CHUNK)):
                    expected.update(CHUNK)
                expected.update(b"!alpha\n")
                with path.open("rb") as saved:
                    self.assertEqual(hashlib.file_digest(saved, "sha256").digest(), expected.digest())
            finally:
                receiver.close()

    def test_64_and_512_mib_rejection_has_bounded_rss_and_resumes_keys(self):
        peaks = []
        for size in (64 * 1024**2, 512 * 1024**2):
            with self.subTest(size=size), tempfile.TemporaryDirectory(prefix="nana-paste-rss-") as directory:
                path = Path(directory) / "source.txt"
                path.write_bytes(b"alpha\n")
                receiver = Receiver(path)
                try:
                    receiver.write(b"\x1b[1;2C\x1b[1;2C\x03" + START)
                    receiver.stream(size)
                    self.assertEqual(path.read_bytes(), b"alpha\n")
                    # A save/quit payload must remain literal while discarding.
                    receiver.write(b"\x13\x11\x07" + END + b"\x1b[F\x16!\x13")
                    receiver.wait(lambda: path.read_bytes() == b"alphaal!\n", 2)
                    self.assertLess(receiver.peak_rss, 192 * 1024, "receiver RSS exceeded 192 MiB")
                    self.assertLess(receiver.peak_rss - receiver.baseline_rss, 32 * 1024, "paste increased RSS by 32 MiB")
                    peaks.append(receiver.peak_rss)
                    print(f"\npaste {size} bytes: baseline/peak RSS KiB {receiver.baseline_rss}/{receiver.peak_rss}")
                finally:
                    receiver.close()
        self.assertEqual(len(peaks), 2)
        self.assertLess(abs(peaks[1]-peaks[0]), 32 * 1024)

    def test_lossy_expanded_oversize_is_rejected_and_next_key_works(self):
        with tempfile.TemporaryDirectory(prefix="nana-paste-lossy-") as directory:
            path = Path(directory) / "source.txt"
            path.write_bytes(b"alpha\n")
            receiver = Receiver(path)
            try:
                receiver.write(START)
                receiver.stream(LIMIT // 3 + 1, b"\xff" * (64 * 1024))
                receiver.write(END + b"!\x13")
                receiver.wait(lambda: path.read_bytes() == b"!alpha\n", 2)
            finally:
                receiver.close()

    def test_rejection_leaves_command_search_and_save_as_inputs_unchanged(self):
        for keys in (b"\x12insert-text safe", b"\x07alpha"):
            with self.subTest(keys=keys), tempfile.TemporaryDirectory(prefix="nana-paste-prompt-") as directory:
                path = Path(directory) / "source.txt"
                path.write_bytes(b"alpha\n")
                receiver = Receiver(path)
                try:
                    receiver.write(keys)
                    receiver.drain()
                    receiver.write(START)
                    receiver.stream(LIMIT + 1)
                    receiver.write(END + b"\x1b[27u!\x13")
                    receiver.wait(lambda: path.read_bytes() == b"!alpha\n", 2)
                    self.assertFalse((path.parent / "kept-name").exists())
                finally:
                    receiver.close()

    def test_rejection_preserves_save_as_name_and_later_submit_works(self):
        with tempfile.TemporaryDirectory(prefix="nana-paste-save-as-") as directory:
            path = Path(directory) / "source.txt"
            receiver = Receiver(path, untitled=True)
            try:
                receiver.write(b"alpha\r\x13kept-name")
                receiver.wait(lambda: b"kept-name" in plain_terminal_text(receiver.screen), 5)
                receiver.write(START)
                receiver.stream(LIMIT + 1)
                receiver.write(END + b"\r")
                saved = path.parent / "kept-name"
                receiver.wait(lambda: saved.exists() and saved.read_bytes() == b"alpha\n", 2)
                self.assertFalse(path.exists())
            finally:
                receiver.close()

    def test_actual_signals_exit_and_restore_terminal_during_continuous_paste(self):
        for sig in (signal.SIGTERM, signal.SIGHUP):
            with self.subTest(signal=sig), tempfile.TemporaryDirectory(prefix="nana-paste-signal-") as directory:
                path = Path(directory) / "source.txt"
                path.write_bytes(b"alpha\n")
                receiver = Receiver(path)
                try:
                    receiver.write(b"!" + START)
                    receiver.stream(LIMIT + 1)
                    # Continue sending until the process exits; do not send an end marker.
                    started = time.monotonic()
                    receiver.proc.send_signal(sig)
                    while receiver.proc.poll() is None and time.monotonic() - started < 2:
                        ready, writable, _ = select.select([receiver.master], [receiver.master], [], 0.01)
                        if ready:
                            receiver.drain()
                        if writable:
                            try:
                                os.write(receiver.master, CHUNK)
                            except (BlockingIOError, OSError):
                                pass
                    self.assertIsNotNone(receiver.proc.poll(), "signal exit exceeded 2 seconds")
                    self.assertEqual(receiver.proc.returncode, 0)
                    receiver.drain()
                    self.assertEqual(termios.tcgetattr(receiver.slave), receiver.original_termios)
                    self.assertIn(b"\x1b[?2004l", receiver.screen)
                    self.assertEqual(path.read_bytes(), b"alpha\n")
                    self.assertEqual(path.with_suffix(".txt.save").read_bytes(), b"!alpha\n")
                    print(f"\npaste {sig.name}: signal-to-exit {time.monotonic()-started:.3f}s")
                finally:
                    receiver.close()
