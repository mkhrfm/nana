"""Public Crossterm API deadlines with an actual blocking terminal descriptor."""
from __future__ import annotations

import fcntl
import os
import pty
import select
import struct
import sys
import subprocess
import termios
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
VENDOR = ROOT / "vendor/crossterm"


class BlockingTerminalSourceChecks:
    features: str

    @classmethod
    def setUpClass(cls) -> None:
        subprocess.run([
            "cargo", "build", "--manifest-path", str(VENDOR / "Cargo.toml"),
            "--locked", "--example", "event-poll-read", "--features", cls.features,
        ], cwd=ROOT, check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)

    def setUp(self) -> None:
        self.master, self.slave = pty.openpty()
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
        self.initial_flags = fcntl.fcntl(self.slave, fcntl.F_GETFL)
        self.assertFalse(self.initial_flags & os.O_NONBLOCK)
        self.original_attributes = termios.tcgetattr(self.slave)
        self.process = subprocess.Popen(
            [str(VENDOR / "target/debug/examples/event-poll-read")],
            stdin=self.slave, stdout=self.slave, stderr=self.slave,
            env=os.environ | {"TERM": "xterm-256color"},
            close_fds=True, start_new_session=True,
        )
        self.output = bytearray()
        self.addCleanup(self.close_terminal)
        self.await_bytes(b"\x1b[?1000h", 2)
        # Darwin may set a kernel tty flag while entering raw mode. Capture
        # the full polling baseline after that existing terminal transition,
        # while proving O_NONBLOCK was never introduced at startup.
        self.original_flags = fcntl.fcntl(self.slave, fcntl.F_GETFL)
        self.assertEqual(self.original_flags & os.O_NONBLOCK, self.initial_flags & os.O_NONBLOCK)

    def close_terminal(self) -> None:
        if self.process.poll() is None:
            self.process.kill()
        self.process.wait(timeout=2)
        os.close(self.master)
        os.close(self.slave)

    def await_bytes(self, needle: bytes, timeout: float) -> None:
        deadline = time.monotonic() + timeout
        while needle not in self.output:
            remaining = deadline - time.monotonic()
            if remaining <= 0 or self.process.poll() is not None:
                self.fail(f"{self.features}: deadline waiting for {needle!r}; output {bytes(self.output[-1500:])!r}")
            if select.select([self.master], [], [], min(0.02, remaining))[0]:
                self.output.extend(os.read(self.master, 65536))

    def assert_idle_deadline(self) -> None:
        # The example polls with a 1-second deadline and emits '.' on timeout.
        # Do not send recovery bytes: the deadline must hold while input is idle.
        self.output.clear()
        started = time.monotonic()
        self.await_bytes(b".\r", 1.5)
        self.assertLess(time.monotonic() - started, 1.5)
        self.assertEqual(fcntl.fcntl(self.slave, fcntl.F_GETFL), self.original_flags)

    def finish(self) -> None:
        self.output.clear()
        os.write(self.master, b"\x1b")
        self.await_bytes(b"\x1b[?1000l", 1.5)
        self.process.wait(timeout=1.5)
        self.assertEqual(self.process.returncode, 0)
        restored = termios.tcgetattr(self.slave)
        original = self.original_attributes.copy()
        if sys.platform == "darwin":
            # Darwin termios.h marks PENDIN as "retype pending input (state)".
            # It can change when returning from raw mode; it is not a mode setting.
            restored[3] &= ~termios.PENDIN
            original[3] &= ~termios.PENDIN
        self.assertEqual(restored, original)
        self.assertEqual(fcntl.fcntl(self.slave, fcntl.F_GETFL) & os.O_NONBLOCK, self.initial_flags & os.O_NONBLOCK)

    def test_normal_key_followed_by_idle_poll_honors_deadline(self) -> None:
        os.write(self.master, b"!")
        self.await_bytes(b"Char('!')", 1.5)
        self.assert_idle_deadline()
        self.finish()

    def test_unterminated_paste_idle_poll_honors_deadline_and_resumes(self) -> None:
        os.write(self.master, b"\x1b[200~literal")
        self.assert_idle_deadline()
        self.output.clear()
        os.write(self.master, b"\x1b[201~!")
        self.await_bytes(b'Paste("literal")', 1.5)
        self.await_bytes(b"Char('!')", 1.5)
        self.assertEqual(self.output.count(b'Paste("literal")'), 1)
        self.assertEqual(self.output.count(b"Char('!')"), 1)
        self.assert_idle_deadline()
        self.finish()


class MioBlockingTerminalSource(BlockingTerminalSourceChecks, unittest.TestCase):
    features = "event-stream"


class TtyBlockingTerminalSource(BlockingTerminalSourceChecks, unittest.TestCase):
    features = "use-dev-tty,event-stream"
