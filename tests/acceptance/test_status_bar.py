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
        self.decoder = codecs.getincrementaldecoder("utf-8")(errors="replace")
        self.pending = ""
        self.raw = bytearray()

    def feed(self, data: bytes) -> None:
        self.raw.extend(data)
        text = self.pending + self.decoder.decode(data)
        self.pending = ""
        index = 0
        while index < len(text):
            char = text[index]
            if char == "\x1b":
                if index + 1 >= len(text):
                    self.pending = text[index:]
                    break
                if text[index + 1] == "[":
                    end = index + 2
                    while end < len(text) and not "@" <= text[end] <= "~":
                        end += 1
                    if end < len(text):
                        self.csi(text[index + 2 : end], text[end])
                        index = end + 1
                        continue
                    self.pending = text[index:]
                    break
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
        values = [int(value) if value.isdigit() else 0 for value in raw.lstrip("?").split(";")]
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

    def line(self, row: int) -> str:
        return "".join(self.cells[row]).rstrip()


class StatusBarAcceptance(unittest.TestCase):
    def test_syntax_info_command_shows_and_hides_cursor_scope_and_color(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-syntax-info-") as directory:
            path = Path(directory) / "sample.rs"
            path.write_text("fn main() {}\n", encoding="utf-8")
            process, terminal = self.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    self.read_until(
                        process,
                        terminal,
                        screen,
                        lambda: "sample.rs" in screen.line(29),
                        60,
                    ),
                    "initial status bar was not rendered",
                )
                self.assertNotIn("storage.type.function.rust", screen.line(29))

                os.write(terminal, b"\x12syntax-info\r")
                shown = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "storage.type.function.rust #C792EA" in screen.line(29),
                    10,
                )
                self.assertTrue(shown, "cursor scope/color was not shown: " + screen.line(29))

                os.write(terminal, b"\x1b[C\x1b[C\x1b[C")
                moved = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "entity.name.function.rust" in screen.line(29)
                    and "entity.name.function.rust #42E8E0" in screen.line(29),
                    10,
                )
                self.assertTrue(moved, "scope/color did not follow the cursor: " + screen.line(29))

                os.write(terminal, b"\x12syntax-info\r")
                hidden = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "storage.type.function.rust" not in screen.line(29)
                    and "entity.name.function.rust" not in screen.line(29),
                    10,
                )
                self.assertTrue(hidden, "cursor scope/color was not hidden: " + screen.line(29))
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_ui_theme_command_switches_lists_and_preserves_theme_on_error(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-ui-theme-command-") as directory:
            root = Path(directory)
            path = root / "sample.txt"
            path.write_text("theme test\n", encoding="utf-8")
            process, terminal = self.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    self.read_until(process, terminal, screen, lambda: "sample.txt" in screen.line(29), 60),
                    "initial status bar was not rendered",
                )
                os.write(terminal, b"\x12ui-theme\r")
                listed = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "Available:" in screen.line(29) and "nana-light" in screen.line(29),
                    10,
                )
                self.assertTrue(listed, "theme list was not shown: " + screen.line(29))

                os.write(terminal, b"\x12ui-theme nana-light\r")
                switched = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "theme changed to 'nana-light'" in screen.line(29),
                    10,
                )
                self.assertTrue(switched, "theme switch was not reported: " + screen.line(29))
                self.assertIn(b"48;2;230;225;234", screen.raw)

                os.write(terminal, b"\x12ui-theme unknown-theme\r")
                rejected = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "unknown UI theme" in screen.line(29),
                    10,
                )
                self.assertTrue(rejected, "unknown theme was not rejected: " + screen.line(29))
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_ui_theme_default_and_explicit_selection_change_rendered_colors(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-ui-theme-colors-") as directory:
            root = Path(directory)
            path = root / "sample.txt"
            path.write_text("theme test\n", encoding="utf-8")

            process, terminal = self.launch(path, "[settings.common]\nline-numbers = false\n")
            screen = TerminalScreen(30, 100)
            try:
                shown = self.read_until(process, terminal, screen, lambda: "sample.txt" in screen.line(29), 60)
                self.assertTrue(shown, "dark default theme did not render: " + screen.line(29))
                self.assertIn(b"48;2;29;30;31", screen.raw)
                self.assertIn(b"38;2;242;233;228", screen.raw)
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

            process, terminal = self.launch(path, '[theme]\nui = "nana-light"\n')
            screen = TerminalScreen(30, 100)
            try:
                shown = self.read_until(process, terminal, screen, lambda: "sample.txt" in screen.line(29), 60)
                self.assertTrue(shown, "light theme did not render: " + screen.line(29))
                self.assertIn(b"48;2;187;181;197", screen.raw)
                self.assertIn(b"38;2;41;38;50", screen.raw)
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_position_totals_finish_during_idle_polling(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-position-idle-") as directory:
            path = Path(directory) / "long.txt"
            path.write_text("x" * 20000 + "\nlast", encoding="utf-8")
            process, terminal = self.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(self.read_until(
                    process, terminal, screen,
                    lambda: "1/2:1/20000" in screen.line(29), 10,
                ), screen.line(29))
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_position_totals_follow_unicode_newlines_and_undo(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-position-") as directory:
            path = Path(directory) / "empty.txt"
            path.write_text("", encoding="utf-8")
            process, terminal = self.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                def expect(position: str) -> None:
                    self.assertTrue(self.read_until(
                        process, terminal, screen,
                        lambda: position in screen.line(29), 10,
                    ), screen.line(29))

                expect("1/1:1/0")
                os.write(terminal, b"\x1b[200~" + "日e\u0301\t\nxy".encode() + b"\x1b[201~")
                expect("2/2:3/2")
                os.write(terminal, b"\x1a")
                expect("1/1:1/0")
                os.write(terminal, b"\x19")
                expect("2/2:3/2")
                os.write(terminal, b"\x12goto-line 1\r\x01")
                expect("1/2:1/3")
                os.write(terminal, b"\x1b[F")
                expect("1/2:4/3")
                os.write(terminal, b"\x13\x11")
                self.wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_status_bar_shows_format_encoding_newline_position_and_modified_state(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            root = Path(directory)
            rust_path = root / "sample.rs"
            rust_path.write_bytes(b"fn main() {}\n")
            process, terminal = self.launch(rust_path)
            screen = TerminalScreen(30, 100)
            try:
                status = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "sample.rs" in screen.line(29),
                    60,
                )
                self.assertTrue(status, "status bar was not rendered: " + screen.line(29))
                self.assert_fields(
                    screen.line(29), "sample.rs", "Rust", "UTF-8", "LF", "space 4", "1/1:1/12 U+0066"
                )

                os.write(terminal, b"\x1b[C\x1b[C")
                on_space = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "1/1:3/12 U+0020" in screen.line(29),
                    10,
                )
                self.assertTrue(on_space, "space codepoint was missing: " + screen.line(29))
                os.write(terminal, b"\x1b[Dx")
                changed = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "[+] sample.rs" in screen.line(29)
                    and "1/1:3/13 U+006E" in screen.line(29),
                    10,
                )
                self.assertTrue(changed, "edit state or cursor position was missing: " + screen.line(29))
                self.assertLess(screen.line(29).index("[+]"), screen.line(29).index("sample.rs"))
                os.write(terminal, b"\x13")
                saved = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "[+]" not in screen.line(29)
                    and "1/1:3/13 U+006E" in screen.line(29),
                    10,
                )
                self.assertTrue(saved, "saved state was not cleared: " + screen.line(29))
                os.write(terminal, b"\x12set-indent tab 2\r")
                configured = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "tab 2" in screen.line(29),
                    10,
                )
                self.assertTrue(configured, "indent setting was not reflected: " + screen.line(29))
                os.write(terminal, b"\x1b[F")
                eol = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "EOL" in screen.line(29),
                    10,
                )
                self.assertTrue(eol, "EOL marker was not shown: " + screen.line(29))
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

            text_path = root / "notes.txt"
            text_path.write_bytes(b"first\r\nsecond\r\n")
            process, terminal = self.launch(text_path)
            screen = TerminalScreen(30, 100)
            try:
                rendered = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "notes.txt" in screen.line(29),
                    60,
                )
                self.assertTrue(rendered, "status bar was not rendered: " + screen.line(29))
                self.assert_fields(screen.line(29), "notes.txt", "Text", "UTF-8", "CRLF", "space 4", "1/2:1/5")
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    @staticmethod
    def assert_fields(status: str, *fields: str) -> None:
        for field in fields:
            if field not in status:
                raise AssertionError(f"status bar omitted {field!r}: {status!r}")

    @staticmethod
    def disable_line_numbers(
        proc: subprocess.Popen[bytes], fd: int, screen: TerminalScreen
    ) -> bool:
        os.write(fd, b"\x12line-number false\r")
        return StatusBarAcceptance.read_until(
            proc, fd, screen, lambda: not screen.line(0).startswith(" 1  "), 10
        )

    @staticmethod
    def launch(
        path: Path, config: str | None = None, key_log: Path | None = None
    ) -> tuple[subprocess.Popen[bytes], int]:
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
        env = os.environ | {
            "TERM": "xterm-256color",
            "LC_ALL": "C.UTF-8",
            "XDG_CONFIG_HOME": str(path.parent / ".xdg-config"),
        }
        env.pop("NO_COLOR", None)
        if key_log is not None:
            env["NANA_KEY_LOG"] = str(key_log)
        args = ["cargo", "run", "--quiet", "--locked", "--"]
        if config is not None:
            config_path = path.parent / "config.toml"
            config_path.write_text(config, encoding="utf-8")
            args.extend(["--config", str(config_path)])
        args.append(str(path))
        proc = subprocess.Popen(
            args,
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
                while select.select([fd], [], [], 0.02)[0]:
                    try:
                        screen.feed(os.read(fd, 4096))
                    except OSError:
                        break
                return True
            ready, _, _ = select.select([fd], [], [], 0.1)
            if ready:
                try:
                    screen.feed(os.read(fd, 4096))
                except OSError:
                    return False
        return bool(condition())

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


class TerminalScreenParserTests(unittest.TestCase):
    def test_utf8_and_escape_sequences_can_be_split_between_reads(self) -> None:
        data = "\x1b[2J\x1b[2;3H日\x1b[3;1HUTF-8\x1b[?25h".encode("utf-8")
        whole = TerminalScreen(4, 20)
        whole.feed(data)
        split = TerminalScreen(4, 20)
        for byte in data:
            split.feed(bytes([byte]))
        self.assertEqual(split.cells, whole.cells)
        self.assertEqual((split.row, split.column), (whole.row, whole.column))
        self.assertEqual(split.line(1), "  日")
        self.assertEqual(split.line(2), "UTF-8")
