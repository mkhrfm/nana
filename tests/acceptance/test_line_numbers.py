from __future__ import annotations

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


class TerminalScreen:
    def __init__(self, rows: int, columns: int) -> None:
        self.cells = [[" "] * columns for _ in range(rows)]
        self.row = 0
        self.column = 0
        self.saved = (0, 0)

    def feed(self, data: bytes) -> None:
        text = data.decode("utf-8", errors="replace")
        index = 0
        while index < len(text):
            char = text[index]
            if char == "\x1b" and index + 1 < len(text):
                if text[index + 1] == "[":
                    end = index + 2
                    while end < len(text) and not "@" <= text[end] <= "~":
                        end += 1
                    if end < len(text):
                        self.csi(text[index + 2 : end], text[end])
                        index = end + 1
                        continue
                index += 2
                continue
            if char == "\r":
                self.column = 0
            elif char == "\n":
                self.row = min(self.row + 1, len(self.cells) - 1)
            elif char == "\b":
                self.column = max(0, self.column - 1)
            elif char >= " " and char != "\x7f":
                if self.row < len(self.cells) and self.column < len(self.cells[self.row]):
                    self.cells[self.row][self.column] = char
                self.column += 1
            index += 1

    def csi(self, raw: str, final: str) -> None:
        params = raw.lstrip("?").split(";")
        values = [int(value) if value.isdigit() else 0 for value in params]
        first = values[0] if values else 0
        if final in ("H", "f"):
            self.row = max(0, (values[0] if values and values[0] else 1) - 1)
            self.column = max(0, (values[1] if len(values) > 1 and values[1] else 1) - 1)
        elif final == "A":
            self.row = max(0, self.row - max(1, first))
        elif final == "B":
            self.row = min(len(self.cells) - 1, self.row + max(1, first))
        elif final == "C":
            self.column += max(1, first)
        elif final == "D":
            self.column = max(0, self.column - max(1, first))
        elif final == "G":
            self.column = max(0, first - 1)
        elif final == "d":
            self.row = max(0, first - 1)
        elif final == "J" and first in (2, 3):
            self.cells = [[" "] * len(self.cells[0]) for _ in self.cells]
        elif final == "K":
            for column in range(self.column, len(self.cells[self.row])):
                self.cells[self.row][column] = " "
        elif final == "s":
            self.saved = (self.row, self.column)
        elif final == "u":
            self.row, self.column = self.saved

    def line(self, row: int) -> str:
        return "".join(self.cells[row]).rstrip()


class LineNumbersAcceptance(unittest.TestCase):
    def test_goto_line_command_moves_to_the_requested_line(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("first\nsecond\nthird\n", encoding="utf-8")
            process, terminal = self.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                shown = self.read_until(process, terminal, screen, lambda: screen.line(0) == "1  first", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.line(0))

                os.write(terminal, b"\x12goto-l\t2\r!\x13\x11")
                wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "first\n!second\nthird\n")
            finally:
                self.close(process, terminal)

    def test_command_history_arrows_and_control_aliases_restore_the_draft(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("first\nsecond\n", encoding="utf-8")
            process, terminal = self.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                shown = self.read_until(process, terminal, screen, lambda: screen.line(0) == "1  first", 60)
                self.assertTrue(shown, "startup line number was not displayed: " + screen.line(0))

                os.write(terminal, b"\x12line-number true\r")
                numbered = self.read_until(process, terminal, screen, lambda: screen.line(0) == "1  first", 10)
                self.assertTrue(numbered, "first history command did not execute")
                os.write(terminal, b"\x12line-number false\r")
                hidden = self.read_until(process, terminal, screen, lambda: screen.line(0) == "first", 10)
                self.assertTrue(hidden, "second history command did not execute")

                os.write(terminal, b"\x12wrap true\x1b[A")
                recalled = self.read_until(
                    process, terminal, screen, lambda: screen.line(29).endswith(":line-number false"), 10
                )
                self.assertTrue(recalled, "Up did not recall the most recent command")
                os.write(terminal, b"\x1b[A")
                recalled = self.read_until(
                    process, terminal, screen, lambda: screen.line(29).endswith(":line-number true"), 10
                )
                self.assertTrue(recalled, "Up did not move to the older command")
                os.write(terminal, b"\x1b[B\x1b[B")
                restored = self.read_until(
                    process, terminal, screen, lambda: screen.line(29).endswith(":wrap true"), 10
                )
                self.assertTrue(restored, "Down did not restore the draft command")

                os.write(terminal, b"\x10")
                recalled = self.read_until(
                    process, terminal, screen, lambda: screen.line(29).endswith(":line-number false"), 10
                )
                self.assertTrue(recalled, "Ctrl+P did not recall the most recent command")
                os.write(terminal, b"\x0e")
                restored = self.read_until(
                    process, terminal, screen, lambda: screen.line(29).endswith(":wrap true"), 10
                )
                self.assertTrue(restored, "Ctrl+N did not restore the draft command")

                os.write(terminal, b"\x1b")
                prompt_closed = self.read_until(
                    process, terminal, screen, lambda: "UTF-8" in screen.line(29), 10
                )
                self.assertTrue(prompt_closed, "Esc did not close the command prompt")
                os.write(terminal, b"\x11")
                wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_command_toggles_line_number_display(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("first\nsecond\n", encoding="utf-8")
            process, terminal = self.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                shown = self.read_until(process, terminal, screen, lambda: screen.line(0).endswith("first"), 60)
                self.assertTrue(shown, "file was not rendered: " + screen.line(0))
                self.assertEqual(screen.line(0), "1  first", "line numbers should be enabled at startup")

                os.write(terminal, b"\x12set number\r")
                numbered = self.read_until(process, terminal, screen, lambda: screen.line(0) == "1  first", 10)
                self.assertTrue(numbered, "line number was not displayed: " + screen.line(0))
                self.assertEqual(screen.line(1), "2  second")

                os.write(terminal, b"\x12set nonumber\r")
                hidden = self.read_until(process, terminal, screen, lambda: screen.line(0) == "first", 10)
                self.assertTrue(hidden, "line numbers were not hidden: " + screen.line(0))
                self.assertEqual(screen.line(1), "second")

                os.write(terminal, b"\x11")
                wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_typed_boolean_defaults_toggle_and_type_errors(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("first\nsecond\n", encoding="utf-8")
            process, terminal = self.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                shown = self.read_until(process, terminal, screen, lambda: screen.line(0).endswith("first"), 60)
                self.assertTrue(shown, "file was not rendered: " + screen.line(0))
                self.assertEqual(screen.line(0), "1  first", "line numbers should be enabled at startup")

                os.write(terminal, b"\x12line-number true\r")
                numbered = self.read_until(process, terminal, screen, lambda: screen.line(0) == "1  first", 10)
                self.assertTrue(numbered, "true argument did not enable line numbers")

                os.write(terminal, b"\x12line-number\r")
                hidden = self.read_until(process, terminal, screen, lambda: screen.line(0) == "first", 10)
                self.assertTrue(hidden, "default toggle did not hide line numbers")

                os.write(terminal, b"\x12line-number toggle\r")
                numbered = self.read_until(process, terminal, screen, lambda: screen.line(0) == "1  first", 10)
                self.assertTrue(numbered, "toggle argument did not enable line numbers")

                os.write(terminal, b"\x12line-number invalid\r")
                error_shown = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "true" in screen.line(29) and "false" in screen.line(29),
                    5,
                )
                self.assertTrue(error_shown, "type error was not shown in the information bar")
                error_hidden = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "Error:" not in screen.line(29),
                    5,
                )
                self.assertTrue(error_hidden, "type error did not disappear after a few seconds")

                os.write(terminal, b"\x11")
                wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_insert_text_accepts_single_quoted_spaces(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("tail\n", encoding="utf-8")
            process, terminal = self.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                shown = self.read_until(process, terminal, screen, lambda: screen.line(0).endswith("tail"), 60)
                self.assertTrue(shown, "file was not rendered: " + screen.line(0))

                os.write(terminal, b"\x12insert-text 'hello world'\r\x13\x11")
                wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "hello worldtail\n")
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
        proc: subprocess.Popen[bytes],
        fd: int,
        screen: TerminalScreen,
        condition: object,
        timeout: float,
    ) -> bool:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline and proc.poll() is None:
            if condition():
                return True
            ready, _, _ = select.select([fd], [], [], 0.1)
            if ready:
                try:
                    screen.feed(os.read(fd, 4096))
                except OSError:
                    return False
        return bool(condition())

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
