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


class TerminalScreen:
    def __init__(self, rows: int, columns: int) -> None:
        self.cells = [[" "] * columns for _ in range(rows)]
        self.foregrounds = [[None] * columns for _ in range(rows)]
        self.foreground: tuple[int, int, int] | None = None
        self.row = 0
        self.column = 0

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
                        params = text[index + 2 : end]
                        if text[end] == "m":
                            self.set_style(params)
                        else:
                            self.csi(params, text[end])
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
                    self.foregrounds[self.row][self.column] = self.foreground
                self.column += 1
            index += 1

    def set_style(self, raw: str) -> None:
        values = [int(value) if value.isdigit() else 0 for value in raw.lstrip("?").split(";")]
        index = 0
        while index < len(values):
            value = values[index]
            if value == 0 or value == 39:
                self.foreground = None
            elif value == 38 and index + 4 < len(values) and values[index + 1] == 2:
                self.foreground = tuple(values[index + 2 : index + 5])
                index += 4
            elif value == 38 and index + 2 < len(values) and values[index + 1] == 5:
                self.foreground = (values[index + 2],) * 3
                index += 2
            elif value == 48 and index + 4 < len(values) and values[index + 1] == 2:
                # Skip the RGB background payload so channel values are not
                # mistaken for foreground SGR parameters.
                index += 4
            elif value == 48 and index + 2 < len(values) and values[index + 1] == 5:
                index += 2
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
            self.foregrounds = [[None] * len(self.cells[0]) for _ in self.cells]
        elif final == "K":
            for column in range(self.column, len(self.cells[self.row])):
                self.cells[self.row][column] = " "
                self.foregrounds[self.row][column] = None

    def line(self, row: int) -> str:
        return "".join(self.cells[row]).rstrip()

    def foreground_of(self, row: int, text: str) -> tuple[int, int, int] | None:
        column = self.line(row).index(text)
        return self.foregrounds[row][column]


class SyntaxHighlightAcceptance(unittest.TestCase):
    def test_default_and_bundled_formats_have_syntax_colors(self) -> None:
        fixtures = [
            (
                "main.zig",
                'const message = "hello";\n',
                "Zig | UTF-8",
                0,
                "const",
                "message",
            ),
            (
                "sample.ts",
                'const message: string = "hello";\n',
                "TypeScript | UTF-8",
                0,
                "const",
                "message",
            ),
            (
                "Cargo.toml",
                '[package]\nname = "nana"\n',
                "TOML | UTF-8",
                1,
                "name",
                '"nana"',
            ),
            (
                "Dockerfile.dev",
                'FROM alpine:3.20\nRUN echo "hello"\n',
                "Dockerfile | UTF-8",
                0,
                "FROM",
                "alpine",
            ),
            (
                "profile.ps1",
                '$message = "hello"\nWrite-Output $message\n',
                "PowerShell | UTF-8",
                0,
                "$message",
                '"hello"',
            ),
            (
                "Main.swift",
                'let message = "hello"\n',
                "Swift | UTF-8",
                0,
                "let",
                "message",
            ),
            (
                "module.wat",
                '(module (func (export "run")))\n',
                "WebAssembly Text | UTF-8",
                0,
                "module",
                '"run"',
            ),
            (
                ".gitignore",
                '!*.log\n',
                "Gitignore | UTF-8",
                0,
                "!",
                "log",
            ),
            (
                "CMakeLists.txt",
                'project(demo)\n',
                "CMake | UTF-8",
                0,
                "project",
                "demo",
            ),
            (
                "style.scss",
                '@mixin button { $primary: #336699; }\n.button { color: $primary; }\n',
                "SCSS | UTF-8",
                0,
                "@mixin",
                "$primary",
            ),
            (
                "Main.java",
                "public class Hello {\n    public static void main(String[] args) {}\n}\n",
                "Java | UTF-8",
                0,
                "class",
                "Hello",
            ),
            (
                "hello.rb",
                "def greet(name)\n  puts name\nend\n",
                "Ruby | UTF-8",
                0,
                "def",
                "greet",
            ),
            (
                "module.lua",
                'local message = "hello"\n',
                "Lua | UTF-8",
                0,
                "local",
                "message",
            ),
        ]
        for name, source, status, row, first_token, second_token in fixtures:
            with self.subTest(mode=name), tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
                path = Path(directory) / name
                path.write_text(source, encoding="utf-8")
                process, terminal = self.launch(path)
                screen = TerminalScreen(30, 100)
                try:
                    self.assertTrue(
                        self.read_until(process, terminal, screen, lambda: first_token in screen.line(row), 60),
                        f"{name} source was not rendered",
                    )
                    self.assertIn(status, screen.line(29))
                    self.assertNotEqual(
                        screen.foreground_of(row, first_token),
                        screen.foreground_of(row, second_token),
                        f"{name} syntax tokens had the same color",
                    )
                    os.write(terminal, b"\x11")
                    self.wait_for_exit(process, terminal, 10)
                    self.assertEqual(process.returncode, 0)
                finally:
                    self.close(process, terminal)

    def test_hcl_detection_selection_settings_and_theme_colors(self) -> None:
        cases = [
            ("main.hcl", "auto", "nana-dark"),
            ("main.TF", "auto", "nana-light"),
            ("vars.tfvars", "auto", "nana-dark"),
            ("missing.HCL", "new", "nana-dark"),
            ("plain.txt", "command", "nana-dark"),
            ("plain.txt", "picker", "nana-light"),
            ("plain.txt", "cli", "nana-dark"),
        ]
        for name, method, theme in cases:
            with self.subTest(name=name, method=method, theme=theme), tempfile.TemporaryDirectory(prefix="nana-hcl-") as directory:
                path = Path(directory) / name
                source = 'enabled = true\ntext = "hello ${false}"\n'
                if method != "new":
                    path.write_text(source, encoding="utf-8")
                config_dir = path.parent / ".xdg-config" / "nana"
                config_dir.mkdir(parents=True)
                (config_dir / "config.toml").write_text(
                    f'[theme]\nsyntax = "{theme}"\n[settings.hcl]\nwrap = true\nindent-width = 2\n', encoding="utf-8"
                )
                args = ("--language-mode", "hcl") if method == "cli" else ()
                process, terminal = self.launch(path, args)
                screen = TerminalScreen(30, 100)
                try:
                    self.assertTrue(self.read_until(process, terminal, screen, lambda: "UTF-8" in screen.line(29), 60))
                    if method in {"command", "picker"}:
                        self.assertIn("Text | UTF-8", screen.line(29))
                        os.write(terminal, b"\x12language-mode hcl\r" if method == "command" else b"\x12language-mode\r")
                        if method == "picker":
                            self.assertTrue(self.read_until(process, terminal, screen, lambda: any("language-mode:" in screen.line(row) for row in range(30)), 10))
                            os.write(terminal, b"hcl")
                            self.assertTrue(self.read_until(process, terminal, screen, lambda: any("language-mode: hcl" in screen.line(row) for row in range(30)), 10))
                            os.write(terminal, b"\r")
                    self.assertTrue(self.read_until(process, terminal, screen, lambda: "HCL | UTF-8" in screen.line(29), 10))
                    self.assertIn("Wrap", screen.line(29))
                    if method == "new":
                        self.assertFalse(path.exists())
                        continue
                    self.assertNotEqual(screen.foreground_of(0, "enabled"), screen.foreground_of(0, "true"))
                    self.assertNotEqual(screen.foreground_of(1, "hello"), screen.foreground_of(1, "false"))
                    os.write(terminal, b"\x11")
                    self.wait_for_exit(process, terminal, 10)
                    self.assertEqual(process.returncode, 0)
                    self.assertEqual(path.read_text(encoding="utf-8"), source)
                finally:
                    self.close(process, terminal)

    def test_ssh_config_names_and_command_use_the_ssh_config_syntax(self) -> None:
        source = "Host jump\n    HostName jump.example\n    Port 22\n    IdentityFile ~/.ssh/id_ed25519\n"
        fixtures = [
            (".ssh/config", False),
            ("ssh_config", False),
            ("team.sshconfig", False),
            ("plain.txt", True),
        ]
        for relative_name, select_format in fixtures:
            with self.subTest(name=relative_name), tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
                path = Path(directory) / relative_name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(source, encoding="utf-8")
                process, terminal = self.launch(path)
                screen = TerminalScreen(30, 100)
                try:
                    if select_format:
                        initially_rendered = self.read_until(
                            process,
                            terminal,
                            screen,
                            lambda: "Host jump" in screen.line(0),
                            60,
                        )
                        self.assertTrue(initially_rendered, "SSH config sample was not rendered")
                        os.write(terminal, b"\x12language-mode sshconfig\r")
                        screen = TerminalScreen(30, 100)
                    rendered = self.read_until(
                        process,
                        terminal,
                        screen,
                        lambda: "Host jump" in screen.line(0),
                        60,
                    )
                    self.assertTrue(rendered, f"SSH config was not rendered: {screen.line(0)}")
                    self.assertIn("SSH Config | UTF-8", screen.line(29))
                    self.assertNotEqual(
                        screen.foreground_of(0, "Host"),
                        screen.foreground_of(0, "jump"),
                        f"{relative_name} Host keyword had the same color as its pattern",
                    )
                    os.write(terminal, b"\x11")
                    self.wait_for_exit(process, terminal, 10)
                    self.assertEqual(process.returncode, 0)
                finally:
                    self.close(process, terminal)

    def test_makefile_names_and_mk_extension_have_syntax_colors(self) -> None:
        fixtures = ["Makefile", "makefile", "GNUmakefile", "build.mk"]
        source = 'include common.mk\nall: build\n\t@echo "hello"\n'
        for name in fixtures:
            with self.subTest(name=name), tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
                path = Path(directory) / name
                path.write_text(source, encoding="utf-8")
                process, terminal = self.launch(path)
                screen = TerminalScreen(30, 100)
                try:
                    rendered = self.read_until(
                        process,
                        terminal,
                        screen,
                        lambda: '"hello"' in screen.line(2),
                        60,
                    )
                    self.assertTrue(rendered, f"{name} source was not rendered: {screen.line(0)}")
                    self.assertIn("| Makefile |", screen.line(29))
                    self.assertNotEqual(
                        screen.foreground_of(0, "include"),
                        screen.foreground_of(0, "common.mk"),
                        f"{name} include keyword had the same color as normal text",
                    )
                    os.write(terminal, b"\x11")
                    self.wait_for_exit(process, terminal, 10)
                    self.assertEqual(process.returncode, 0)
                finally:
                    self.close(process, terminal)

    def test_go_and_python_keywords_and_strings_have_syntax_colors(self) -> None:
        fixtures = [
            ("sample.py", "def main():\n    message = \"hello\"\n", 0, "def", "main", 1, "\"hello\"", "message"),
            ("sample.go", "package main\nfunc main() {\n    message := \"hello\"\n}\n", 1, "func", "main", 2, "\"hello\"", "message"),
        ]
        for name, source, keyword_row, keyword, identifier, string_row, string, variable in fixtures:
            with self.subTest(mode=name), tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
                path = Path(directory) / name
                path.write_text(source, encoding="utf-8")
                process, terminal = self.launch(path)
                screen = TerminalScreen(30, 100)
                try:
                    rendered = self.read_until(
                        process,
                        terminal,
                        screen,
                        lambda: string in screen.line(string_row),
                        60,
                    )
                    self.assertTrue(rendered, f"{name} source was not rendered: {screen.line(0)}")
                    self.assertNotEqual(
                        screen.foreground_of(keyword_row, keyword),
                        screen.foreground_of(keyword_row, identifier),
                        f"{name} keyword had the same color as normal text",
                    )
                    self.assertNotEqual(
                        screen.foreground_of(string_row, string),
                        screen.foreground_of(string_row, variable),
                        f"{name} string had the same color as normal text",
                    )
                    os.write(terminal, b"\x11")
                    self.wait_for_exit(process, terminal, 10)
                    self.assertEqual(process.returncode, 0)
                finally:
                    self.close(process, terminal)

    def test_language_mode_command_enables_python_highlighting(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("def main():\n    message = \"hello\"\n", encoding="utf-8")
            process, terminal = self.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                rendered = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "def main" in screen.line(0),
                    60,
                )
                self.assertTrue(rendered, "Text source was not rendered: " + screen.line(0))
                os.write(terminal, b"\x12language-mode python\r")
                screen = TerminalScreen(30, 100)
                rendered = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "\"hello\"" in screen.line(1),
                    60,
                )
                self.assertTrue(rendered, "Python source was not rendered: " + screen.line(0))
                self.assertNotEqual(
                    screen.foreground_of(0, "def"),
                    screen.foreground_of(0, "main"),
                    "Python keyword had the same color as normal text after language-mode",
                )
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_language_mode_picker_filters_and_applies_the_selected_mode(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-mode-picker-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text('{"enabled": true}\n', encoding="utf-8")
            process, terminal = self.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    self.read_until(process, terminal, screen, lambda: "enabled" in screen.line(0), 60),
                    "source was not rendered before opening the mode picker",
                )
                os.write(terminal, b"\x12language-mode\r")
                self.assertTrue(
                    self.read_until(
                        process,
                        terminal,
                        screen,
                        lambda: any("language-mode:" in screen.line(row) for row in range(30)),
                        10,
                    ),
                    "mode picker was not displayed",
                )
                os.write(terminal, b"json")
                self.assertTrue(
                    self.read_until(
                        process,
                        terminal,
                        screen,
                        lambda: "language-mode: json" in " ".join(screen.line(row) for row in range(30)),
                        10,
                    ),
                    "mode picker did not show the filtered query",
                )
                os.write(terminal, b"\r")
                self.assertTrue(
                    self.read_until(
                        process,
                        terminal,
                        screen,
                        lambda: "JSON | UTF-8" in screen.line(29),
                        10,
                    ),
                    "selected JSON mode was not applied",
                )
                self.assertNotEqual(
                    screen.foreground_of(0, "true"),
                    screen.foreground_of(0, '"enabled"'),
                    "JSON boolean had the same color as its string key",
                )
                os.write(terminal, b"\x12language-mode\r")
                self.assertTrue(
                    self.read_until(
                        process,
                        terminal,
                        screen,
                        lambda: any("language-mode:" in screen.line(row) for row in range(30)),
                        10,
                    ),
                    "mode picker could not be reopened",
                )
                os.write(terminal, b"\x1b")
                self.assertTrue(
                    self.read_until(
                        process,
                        terminal,
                        screen,
                        lambda: "JSON | UTF-8" in screen.line(29)
                        and not any("language-mode:" in screen.line(row) for row in range(30)),
                        10,
                    ),
                    "Escape did not cancel the picker and preserve the selected mode",
                )
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_language_mode_picker_moves_with_control_p_and_control_n(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-mode-picker-control-nav-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("let value = true\n", encoding="utf-8")
            process, terminal = self.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    self.read_until(process, terminal, screen, lambda: "value" in screen.line(0), 60),
                    "source was not rendered before opening the mode picker",
                )
                os.write(terminal, b"\x12language-mode\rjava\x0e\r")
                self.assertTrue(
                    self.read_until(
                        process,
                        terminal,
                        screen,
                        lambda: "Java | UTF-8" in screen.line(29),
                        10,
                    ),
                    "Ctrl+N did not select the next matching mode: " + screen.line(29),
                )

                os.write(terminal, b"\x12language-mode\rjava\x0e\x10\r")
                self.assertTrue(
                    self.read_until(
                        process,
                        terminal,
                        screen,
                        lambda: "JavaScript | UTF-8" in screen.line(29),
                        10,
                    ),
                    "Ctrl+P did not select the previous matching mode: " + screen.line(29),
                )
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_sh_extension_uses_bash_syntax(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-bash-highlight-") as directory:
            path = Path(directory) / "script.sh"
            path.write_text('if [ "$value" = "ok" ]; then\n  printf "%s\\n" "$value"\nfi\n', encoding="utf-8")
            process, terminal = self.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    self.read_until(process, terminal, screen, lambda: '"ok"' in screen.line(0), 60),
                    "shell source was not rendered",
                )
                self.assertIn("Shell | UTF-8", screen.line(29))
                self.assertNotEqual(
                    screen.foreground_of(0, "if"),
                    screen.foreground_of(0, "value"),
                    "Bash keyword had the same color as an identifier",
                )
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_rust_keywords_and_strings_have_syntax_colors(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.rs"
            path.write_text('fn main() {\n    let message = "hello";\n}\n', encoding="utf-8")
            process, terminal = self.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                rendered = self.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: '"hello"' in screen.line(1),
                    60,
                )
                self.assertTrue(rendered, "Rust source was not rendered: " + screen.line(0))
                keyword = screen.foreground_of(0, "fn")
                identifier = screen.foreground_of(0, "main")
                string = screen.foreground_of(1, '"hello"')
                variable = screen.foreground_of(1, "message")
                self.assertNotEqual(keyword, identifier, "Rust keyword had the same color as normal text")
                self.assertNotEqual(string, variable, "Rust string had the same color as normal text")
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_rust_down_and_page_aliases_keep_the_saved_position(self) -> None:
        from tests.acceptance import test_status_bar as status

        for wrapped in (False, True):
            with self.subTest(wrap=wrapped), tempfile.TemporaryDirectory(prefix="nana-syntax-scroll-") as directory:
                path = Path(directory) / "scroll.rs"
                block = 'impl Foo {\n    fn example() {\n        if true {\n            let text = "日本語";\n        }\n    }\n}\n'
                source = block * 600
                path.write_text(source, encoding="utf-8")
                page_down_rows = 58
                page_up_rows = 57  # Context height can change when PageUp moves the viewport.
                proc, fd = status.StatusBarAcceptance.launch(path)
                screen = status.TerminalScreen(30, 100)
                try:
                    self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "UTF-8" in screen.line(29), 60))
                    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 60, 80, 0, 0))
                    screen = status.TerminalScreen(60, 80)
                    self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "UTF-8" in screen.line(59), 10))
                    if wrapped:
                        os.write(fd, b"\x12wrap true\r")
                        self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "Wrap" in screen.line(59), 10))
                    # Ctrl+N is one row; Ctrl+J is PageDown without enhanced keys.
                    os.write(fd, b"\x0e" * 600 + b"\x0a" * 4)
                    expected_line = 600 + 4 * page_down_rows + 1
                    reached = status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: f"{expected_line}/4200:1/" in screen.line(59), 5)
                    self.assertTrue(reached, f"expected {expected_line}/4200:1/, got {screen.line(59)}")
                    # Scroll back with Ctrl+P and Ctrl+U, then save a marker.
                    os.write(fd, b"\x10" * 300 + b"\x15" * 2 + b"!\x13\x11")
                    status.StatusBarAcceptance.wait_for_exit(proc, fd, 5)
                    self.assertEqual(proc.returncode, 0)
                    lines = source.splitlines(keepends=True)
                    saved_row = 600 + 4 * page_down_rows - 300 - 2 * page_up_rows
                    lines[saved_row] = "!" + lines[saved_row]
                    actual = path.read_text(encoding="utf-8")
                    self.assertEqual(actual, "".join(lines), f"marker rows: {[i for i, line in enumerate(actual.splitlines()) if line.startswith('!')]}")
                finally:
                    status.StatusBarAcceptance.close(proc, fd)

    @staticmethod
    def launch(path: Path, arguments: tuple[str, ...] = ()) -> tuple[subprocess.Popen[bytes], int]:
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
        env = os.environ | {
            "TERM": "xterm-256color",
            "LC_ALL": "C.UTF-8",
            "XDG_CONFIG_HOME": str(path.parent / ".xdg-config"),
        }
        env.pop("NO_COLOR", None)
        proc = subprocess.Popen(
            ["cargo", "run", "--quiet", "--locked", "--", *arguments, str(path)],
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
    def read_until(proc, fd, screen, condition, timeout: float) -> bool:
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
    def wait_for_exit(proc, fd, timeout: float) -> None:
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
    def close(cls, proc, fd) -> None:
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
