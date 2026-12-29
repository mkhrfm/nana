from __future__ import annotations

import codecs
import fcntl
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

ROOT = Path(__file__).resolve().parents[2]


class TerminalScreen:
    def __init__(self, rows: int, columns: int) -> None:
        self.cells = [[" "] * columns for _ in range(rows)]
        self.row = 0
        self.column = 0
        self.state = "text"
        self.csi = ""
        self.decoder = codecs.getincrementaldecoder("utf-8")()

    def feed(self, data: bytes) -> None:
        for character in self.decoder.decode(data):
            if self.state == "escape":
                if character == "[":
                    self.state = "csi"
                    self.csi = ""
                elif character == "]":
                    self.state = "osc"
                else:
                    self.state = "text"
                continue
            if self.state == "csi":
                if "@" <= character <= "~":
                    self.apply_csi(character)
                    self.state = "text"
                else:
                    self.csi += character
                continue
            if self.state == "osc":
                if character == "\a":
                    self.state = "text"
                elif character == "\x1b":
                    self.state = "osc_escape"
                continue
            if self.state == "osc_escape":
                self.state = "text" if character == "\\" else "osc"
                continue
            if character == "\x1b":
                self.state = "escape"
            elif character == "\r":
                self.column = 0
            elif character == "\n":
                self.row = min(self.row + 1, len(self.cells) - 1)
            elif character == "\b":
                self.column = max(0, self.column - 1)
            elif character >= " ":
                self.put(character)

    def apply_csi(self, command: str) -> None:
        parameters = self.csi.lstrip("?>!")
        values = [int(value) if value.isdigit() else 0 for value in parameters.split(";")]
        first = values[0] if values else 0
        second = values[1] if len(values) > 1 else 0
        if command in {"H", "f"}:
            self.row = max(0, (first or 1) - 1)
            self.column = max(0, (second or 1) - 1)
        elif command == "A":
            self.row = max(0, self.row - (first or 1))
        elif command == "B":
            self.row = min(len(self.cells) - 1, self.row + (first or 1))
        elif command == "C":
            self.column = min(len(self.cells[0]) - 1, self.column + (first or 1))
        elif command == "D":
            self.column = max(0, self.column - (first or 1))
        elif command == "G":
            self.column = max(0, (first or 1) - 1)
        elif command == "d":
            self.row = max(0, (first or 1) - 1)
        elif command == "J" and first in {2, 3}:
            self.cells = [[" "] * len(self.cells[0]) for _ in self.cells]
            self.row = self.column = 0
        elif command == "K":
            start = 0 if first == 2 else self.column
            end = len(self.cells[0]) if first in {0, 2} else self.column + 1
            self.cells[self.row][start:end] = [" "] * (end - start)

    def put(self, character: str) -> None:
        if self.row < len(self.cells) and self.column < len(self.cells[0]):
            self.cells[self.row][self.column] = character
        self.column = min(self.column + 1, len(self.cells[0]) - 1)

    def text(self) -> str:
        return "\n".join("".join(row).rstrip() for row in self.cells)


class InlineCompletionAcceptance(unittest.TestCase):
    def test_choose_file_word_completion_and_save_it(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("complete completion\ncom\n", encoding="utf-8")
            process, terminal = self.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                shown = self.read_until(process, terminal, screen, "complete", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.text())

                # Move to "com" and cycle twice to choose the second matching file word.
                keys = b"\x1b[B\x1b[F\x17\x17"
                os.write(terminal, keys)
                shown = self.read_until(
                    process, terminal, screen, "Candidates: complete [completion]", 10
                )
                self.assertTrue(
                    shown,
                    f"completion candidates or selection were not displayed; input={keys!r}; "
                    f"terminal screen={screen.text()!r}",
                )
                os.write(terminal, b"\x13\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "complete completion\ncompletion\n")
            finally:
                self.close(process, terminal)

            process, terminal = self.launch(path)
            try:
                screen = TerminalScreen(30, 100)
                shown = self.read_until(process, terminal, screen, "completion", 20)
                self.assertTrue(shown, "saved completion was not rendered: " + screen.text())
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
    def read_until(
        proc: subprocess.Popen[bytes], fd: int, screen: TerminalScreen, needle: str, timeout: float
    ) -> bool:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline and proc.poll() is None:
            ready, _, _ = select.select([fd], [], [], 0.1)
            if ready:
                try:
                    screen.feed(os.read(fd, 4096))
                except OSError:
                    break
                if needle in screen.text():
                    break
        return needle in screen.text()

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
