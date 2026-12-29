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

from tests.acceptance import test_mouse_selection as mouse_acceptance
from tests.acceptance import test_status_bar as status_acceptance

ROOT = Path(__file__).resolve().parents[2]


def plain_terminal_text(data: bytes) -> bytes:
    return re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]", b"", data)


class KeybindingCommandAcceptance(unittest.TestCase):
    def test_empty_command_opens_searchable_picker(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-command-picker-") as directory:
            path = Path(directory) / "sample.txt"
            config = Path(directory) / "config.toml"
            path.write_text("alpha\n", encoding="utf-8")
            config.write_text('[aliases]\nextra-insert = "insert-text !"\n', encoding="utf-8")
            process, terminal = self.launch(path, ("--config", str(config)))
            screen = status_acceptance.TerminalScreen(30, 100)

            def wait_for(condition, message, timeout=10):
                self.assertTrue(
                    status_acceptance.StatusBarAcceptance.read_until(
                        process, terminal, screen, condition, timeout
                    ),
                    message,
                )

            def popup_contains(text):
                return any(text in screen.line(row) for row in range(29))

            try:
                wait_for(lambda: "sample.txt" in screen.line(29), "file was not rendered", 60)
                os.write(terminal, b"\x12\r")
                wait_for(lambda: popup_contains("command:"), "command picker did not open")

                os.write(terminal, b"no-such-command\r")
                wait_for(
                    lambda: popup_contains("No matching commands"),
                    "Enter on an empty result should leave the picker open",
                )
                os.write(terminal, b"\x15INSERT")
                wait_for(
                    lambda: popup_contains("command: INSERT")
                    and popup_contains("extra-insert") and popup_contains("insert-text"),
                    "case-insensitive substring filter did not show built-ins and aliases",
                )
                os.write(terminal, b"\x0e\r")
                wait_for(
                    lambda: screen.line(29) == ":insert-text" and not popup_contains("command:"),
                    "Ctrl+N and Enter did not put the selected command into the prompt",
                )
                os.write(terminal, b'"hello world"\r')
                wait_for(lambda: "hello worldalpha" in screen.line(0), "selected command did not run")

                os.write(terminal, b"\x12 \rextra\r\r")
                wait_for(lambda: "hello world!alpha" in screen.line(0), "selected alias did not run")

                os.write(terminal, b"\x12\r")
                wait_for(lambda: popup_contains("command:"), "command picker did not reopen")
                os.write(terminal, b"\x1b")
                wait_for(
                    lambda: "sample.txt" in screen.line(29) and not popup_contains("command:"),
                    "Esc did not return to the editor",
                )
                os.write(terminal, b"\x13\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "hello world!alpha\n")
            finally:
                self.close(process, terminal)

    def test_command_picker_shows_long_aliases_in_a_short_terminal(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-command-picker-") as directory:
            path = Path(directory) / "sample.txt"
            config = Path(directory) / "config.toml"
            path.write_text("alpha\n", encoding="utf-8")
            first = "demo-" + "a" * 53 + "-first"
            second = first.removesuffix("-first") + "-second"
            config.write_text(
                f'[aliases]\n{first} = "file-start"\n{second} = "file-end"\n'
                f'[keybindings.editor]\n{first} = ["f9"]\n{second} = ["f10"]\n',
                encoding="utf-8",
            )
            process, terminal = self.launch(path, ("--config", str(config)), rows=3)
            screen = status_acceptance.TerminalScreen(3, 100)
            read_until = status_acceptance.StatusBarAcceptance.read_until
            try:
                self.assertTrue(
                    read_until(process, terminal, screen, lambda: "sample.txt" in screen.line(2), 60)
                )
                os.write(terminal, b"\x12\rdemo-")
                self.assertTrue(
                    read_until(
                        process, terminal, screen,
                        lambda: f"{first}  f9" in screen.line(0)
                        and f"{second}  f10" in screen.line(1), 10,
                    ),
                    "the popup should show both full names and keys when they fit",
                )
                os.write(terminal, b"\x1b")
                self.assertTrue(
                    read_until(process, terminal, screen, lambda: "sample.txt" in screen.line(2), 10)
                )
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_command_picker_annotates_only_effective_editor_shortcuts(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-command-shortcuts-") as directory:
            path = Path(directory) / "sample.txt"
            config = Path(directory) / "config.toml"
            path.write_text("alpha\n", encoding="utf-8")
            config.write_text(
                '[aliases]\nsave-now = "save"\nprompt-only = "file-end"\n'
                '[keybindings.common]\nsave-now = ["f2"]\n'
                '[keybindings.editor]\nsave = ["CTRL+x", "alt+return", "\\t", "f2"]\n'
                'undo = []\nsave-now = ["f6", "ctrl+l"]\n'
                '[keybindings.command]\nprompt-only = ["f8"]\n',
                encoding="utf-8",
            )
            process, terminal = self.launch(path, ("--config", str(config)))
            screen = status_acceptance.TerminalScreen(30, 100)

            def expect_rows(query, *expected):
                def frame_matches():
                    popup_rows = [screen.line(row).split("│", 2) for row in range(29)]
                    rows = {fields[1].strip() for fields in popup_rows if len(fields) == 3}
                    return screen.line(29) == f":command {query}" and rows.issuperset(expected)

                self.wait_for_frame(
                    process, terminal, screen, frame_matches,
                    f"command filter {query!r} omitted expected rows {expected}",
                )

            try:
                self.wait_for_frame(
                    process, terminal, screen,
                    lambda: "sample.txt" in screen.line(29), "file was not rendered", 60,
                )
                os.write(terminal, b"!\x12\rsave")
                expect_rows("save", "save  alt+enter, ctrl+x, f2", "save-now  ctrl+l, f6")
                os.write(terminal, b"\r")
                self.wait_for_frame(
                    process, terminal, screen,
                    lambda: screen.line(29) == ":save", "Enter did not insert the selected name",
                )
                self.assertEqual(path.read_text(encoding="utf-8"), "alpha\n")
                os.write(terminal, b"\r")
                self.wait_for_frame(
                    process, terminal, screen,
                    lambda: "sample.txt" in screen.line(29), "the second Enter did not run save",
                )
                self.assertEqual(path.read_text(encoding="utf-8"), "!alpha\n")

                os.write(terminal, b"\x12\rsearch")
                expect_rows("search", "search  ctrl+g", "start-search  ctrl+g")
                for query, expected in (
                    ("undo", "undo"),
                    ("toggle-comment", "toggle-comment"),
                    ("prompt-only", "prompt-only"),
                    ("ctrl+x", "No matching commands"),
                ):
                    os.write(terminal, b"\x15" + query.encode("ascii"))
                    expect_rows(query, expected)
                os.write(terminal, b"\x1b")
                self.wait_for_frame(
                    process, terminal, screen,
                    lambda: "sample.txt" in screen.line(29), "Esc did not return to the editor",
                )
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_keybindings_browser_filters_the_loaded_assignments_by_mode(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-keybindings-") as directory:
            path = Path(directory) / "sample.txt"
            config = Path(directory) / "config.toml"
            path.write_text("sample\n", encoding="utf-8")
            config.write_text(
                '[aliases]\njump-review = "file-start"\n'
                '[keybindings.editor]\nsave = ["CTRL+x", "alt+return"]\n'
                'move-left = []\njump-review = ["ctrl+l"]\n'
                '[keybindings.command]\ncomplete = ["ctrl+t"]\n'
                '[keybindings.search]\nnext-match = ["ctrl+t"]\n'
                '[keybindings.save-as]\ncomplete = ["ctrl+t"]\n',
                encoding="utf-8",
            )
            process, terminal = self.launch(path, ("--config", str(config)))
            screen = status_acceptance.TerminalScreen(30, 100)

            def expect_row(mode, query, *fields):
                self.wait_for_frame(
                    process, terminal, screen,
                    lambda: screen.line(29).startswith(f":keybindings [{mode}] {query}")
                    and self.browser_row_contains(screen, *fields),
                    f"{mode} filter {query!r} omitted the expected row fields {fields}",
                )

            try:
                self.wait_for_frame(
                    process, terminal, screen,
                    lambda: "sample.txt" in screen.line(29), "file was not rendered", 60,
                )
                os.write(terminal, b"\x12keybindings\rCTRL+x")
                expect_row("editor", "CTRL+x", "ctrl+x", "alt+enter", "  save  ")
                os.write(terminal, b"\x15alt+return")
                expect_row("editor", "alt+return", "alt+enter", "  save  ")

                os.write(terminal, b"\x15ctrl+s")
                expect_row("editor", "ctrl+s", "No matching keybindings")
                os.write(terminal, b"\x15SAVE FILE")
                self.wait_for_frame(
                    process, terminal, screen,
                    lambda: screen.line(29).startswith(":keybindings [editor] SAVE FILE")
                    and self.browser_row_contains(screen, "  save  ", "Save file"),
                    "the description filter did not match independently of the operation name",
                )
                os.write(terminal, b"\x15MOVE-LEFT")
                expect_row("editor", "MOVE-LEFT", "unbound", "  move-left  ")
                os.write(terminal, b"\x15toggle-comment")
                expect_row("editor", "toggle-comment", "unbound", "  toggle-comment  ")
                os.write(terminal, b"\x15jump-review")
                expect_row("editor", "jump-review", "ctrl+l", "  jump-review  ", "file-start")

                os.write(terminal, b"\x15ctrl+t")
                expect_row("editor", "ctrl+t", "No matching keybindings")
                for key, mode, fields in (
                    (b"\t", "command", ("ctrl+t", "  complete  ")),
                    (b"\t", "search", ("ctrl+t", "  next-match  ")),
                    (b"\t", "save-as", ("ctrl+t", "  complete  ")),
                    (b"\t", "editor", ("No matching keybindings",)),
                    (b"\x1b[Z", "save-as", ("ctrl+t", "  complete  ")),
                ):
                    os.write(terminal, key)
                    expect_row(mode, "ctrl+t", *fields)
                os.write(terminal, b"\x1b")
                self.wait_for_frame(
                    process, terminal, screen,
                    lambda: "sample.txt" in screen.line(29), "the keybindings browser did not close",
                )
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_keybindings_browser_leaves_selection_document_and_undo_intact(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-keybindings-") as directory:
            path = Path(directory) / "sample.txt"
            original = b"alpha\nsecond\n"
            path.write_bytes(original)
            process, terminal = self.launch(path, ("--no-config",))
            screen = status_acceptance.TerminalScreen(30, 100)

            def editor_position_is_restored():
                status = screen.line(29)
                return "[+] sample.txt" in status and "2/2:4/6 U+006F" in status

            try:
                self.wait_for_frame(
                    process, terminal, screen,
                    lambda: "sample.txt" in screen.line(29), "file was not rendered", 60,
                )
                os.write(terminal, b"!\x12goto-line 2\r" + b"\x1b[1;2C" * 3)
                self.wait_for_frame(
                    process, terminal, screen, editor_position_is_restored,
                    "cursor did not reach the end of the selection",
                )

                # Exercise both standalone Escape and an explicitly modified Ctrl+[ event.
                for cancel_key in (b"\x1b", b"\x1b[91;5u"):
                    os.write(terminal, b"\x12keybindings\rctrl+s")
                    self.wait_for_frame(
                        process, terminal, screen,
                        lambda: screen.line(29).startswith(":keybindings [editor] ctrl+s")
                        and self.browser_row_contains(screen, "ctrl+s", "  save  "),
                        "the default save binding was not displayed",
                    )
                    os.write(terminal, b"\r\x13z")
                    self.wait_for_frame(
                        process, terminal, screen,
                        lambda: screen.line(29).startswith(":keybindings [editor] ctrl+sz")
                        and self.browser_row_contains(screen, "No matching keybindings"),
                        "Enter or Ctrl+S left the read-only browser",
                    )
                    self.assertEqual(path.read_bytes(), original)
                    os.write(terminal, cancel_key)
                    self.wait_for_frame(
                        process, terminal, screen, editor_position_is_restored,
                        "cancelling the browser did not restore the editor position",
                    )

                os.write(terminal, b"X")
                self.wait_for_frame(
                    process, terminal, screen, lambda: "Xond" in screen.line(1),
                    "inserting text did not replace the preserved selection",
                )
                os.write(terminal, b"\x1a\x1a")
                self.wait_for_frame(
                    process, terminal, screen,
                    lambda: "alpha" in screen.line(0) and "!alpha" not in screen.line(0)
                    and "second" in screen.line(1),
                    "Undo did not restore the two edits across browser entry and cancellation",
                )
                os.write(terminal, b"\x19\x19\x13\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_bytes(), b"!alpha\nXond\n")
            finally:
                self.close(process, terminal)

    def test_inclusive_range_selection_from_cli_and_command(self) -> None:
        for startup in (True, False):
            with self.subTest(startup=startup), tempfile.TemporaryDirectory(prefix="nana-select-") as directory:
                path = Path(directory) / "sample.txt"
                path.write_bytes("abc\r\n日é👩‍💻Z\r\ntail\r\n".encode())
                options = ("--no-config", "--select", "2..end") if startup else ("--no-config",)
                process, terminal = self.launch(path, options)
                try:
                    _, shown = self.read_until(process, terminal, b"sample.txt", 60)
                    self.assertTrue(shown)
                    if not startup:
                        os.write(terminal, b"\x12select 2..end\r")
                        time.sleep(0.2)
                    os.write(terminal, b"REPLACED\x13")
                    _, shown = self.read_until(process, terminal, b"REPLACED", 10)
                    self.assertTrue(shown)
                    os.write(terminal, b"\x11")
                    self.wait_for_exit(process, terminal, 20)
                    self.assertEqual(process.returncode, 0)
                    self.assertEqual(path.read_bytes(), b"abc\r\nREPLACED")
                finally:
                    self.close(process, terminal)

    def test_configured_startup_settings_apply_to_detected_language_mode(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-settings-") as directory:
            root = Path(directory)
            path = root / "sample.rs"
            config = root / "config.toml"
            path.write_text("fn main() { println!(\"sample\"); }\n", encoding="utf-8")
            config.write_text(
                "[settings.common]\nsearch-mode = 'regex-case-insensitive'\nlast-key = true\n"
                "[settings.rust]\nwrap = true\nindent-style = 'tab'\nindent-width = 2\n",
                encoding="utf-8",
            )
            process, terminal = self.launch(path, ("--config", str(config)))
            try:
                screen, shown = self.read_until(process, terminal, b"Wrap", 60)
                self.assertTrue(shown, "mode settings were not rendered: " + screen.decode(errors="replace"))
                self.assertIn(b"tab 2", screen)
                os.write(terminal, b"\x07")
                screen, shown = self.read_until(process, terminal, b"Search[*i]", 10)
                self.assertTrue(shown, "configured initial search mode was not applied: " + screen.decode(errors="replace"))
                self.assertIn(b"ctrl+g", screen)
                os.write(terminal, b"\x1b")
                time.sleep(0.1)
                os.write(terminal, b"\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_last_key_indicator_is_hidden_until_toggled_and_uses_binding_notation(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-last-key-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("sample\n", encoding="utf-8")
            process, terminal = self.launch(path)
            try:
                screen, shown = self.read_until(process, terminal, b"sample", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.decode(errors="replace"))
                self.assertNotIn(b"enter", screen)

                os.write(terminal, b"\x12last-key\r")
                screen, shown = self.read_until(process, terminal, b"enter", 10)
                self.assertTrue(shown, "indicator was not enabled: " + screen.decode(errors="replace"))
                self.assertIn(b"enter", screen)

                os.write(terminal, b"\x13")
                screen, shown = self.read_until(process, terminal, b"ctrl+s", 10)
                self.assertTrue(shown, "key was not formatted for config.toml: " + screen.decode(errors="replace"))
                os.write(terminal, b"\x12last-key\r\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    def test_configured_editor_binding_replaces_the_default(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-config-keys-") as directory:
            root = Path(directory)
            path = root / "sample.txt"
            config = root / "config.toml"
            path.write_text("before\n", encoding="utf-8")
            config.write_text(
                '[keybindings.editor]\nsave = ["ctrl+x"]\n', encoding="utf-8"
            )
            process, terminal = self.launch(path, ("--config", str(config)))
            try:
                screen, shown = self.read_until(process, terminal, b"before", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.decode(errors="replace"))

                os.write(terminal, b"!\x18\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "!before\n")
            finally:
                self.close(process, terminal)

    def test_command_alias_and_alias_keybinding_execute_commands(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-command-alias-") as directory:
            root = Path(directory)
            path = root / "sample.txt"
            config = root / "config.toml"
            path.write_text("alpha\nbeta\n", encoding="utf-8")
            config.write_text(
                '[aliases]\ntop = "file-start"\nto-end = "file-end"\n'
                '[keybindings.editor]\ntop = ["ctrl+x"]\n',
                encoding="utf-8",
            )
            process, terminal = self.launch(path, ("--config", str(config)))
            try:
                screen, shown = self.read_until(process, terminal, b"alpha", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.decode(errors="replace"))
                os.write(terminal, b"!\x18^\x12to-end\r$\x13\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "^!alpha\nbeta$\n")
            finally:
                self.close(process, terminal)

    def test_file_start_and_end_commands_move_cursor(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("alpha\nbeta\n", encoding="utf-8")
            process, terminal = self.launch(path)
            try:
                screen, shown = self.read_until(process, terminal, b"alpha", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.decode(errors="replace"))

                os.write(terminal, b"\x12file-start\r^\x12file-end\r!\x13\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "^alpha\nbeta!\n")
            finally:
                self.close(process, terminal)

    def test_mark_commands_select_between_exchanged_positions(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-mark-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_bytes(b"alpha\nbeta\n")
            process, terminal = self.launch(path, ("--no-config",))
            try:
                _, shown = self.read_until(process, terminal, b"alpha", 60)
                self.assertTrue(shown)
                os.write(
                    terminal,
                    b"\x06\x12set-mark\r\x12file-end\r\x12goto-mark\r"
                    b"\x06\x12exchange-point-and-mark\r\x12select-to-mark\r!\x13\x11",
                )
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_bytes(), b"a!pha\nbeta\n")
            finally:
                self.close(process, terminal)

    def test_language_mode_command_changes_comment_behavior(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("value = 1\n", encoding="utf-8")
            process, terminal = self.launch(path)
            try:
                screen, shown = self.read_until(process, terminal, b"value", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.decode(errors="replace"))

                os.write(terminal, b"\x12language-mode python\r\x0c\x13\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "# value = 1\n")
            finally:
                self.close(process, terminal)

    def test_startup_language_mode_overrides_file_detection(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("value = 1\n", encoding="utf-8")
            process, terminal = self.launch(path, ("--language-mode", "python"))
            try:
                screen, shown = self.read_until(process, terminal, b"value", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.decode(errors="replace"))
                os.write(terminal, b"\x0c\x13\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "# value = 1\n")
            finally:
                self.close(process, terminal)

    def test_cursor_and_edit_keys_execute_commands_and_save(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("alpha\nbeta\n", encoding="utf-8")
            process, terminal = self.launch(path)
            try:
                screen, shown = self.read_until(process, terminal, b"alpha", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.decode(errors="replace"))

                # Arrow and End keys dispatch movement commands; text, save, and quit
                # also go through the shared editor command dispatcher.
                os.write(terminal, b"\x1b[C\x1b[B\x1b[F!\x13\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "alpha\nbeta!\n")
            finally:
                self.close(process, terminal)

    def test_ctrl_k_cuts_from_cursor_to_line_end(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            config = Path(directory) / "config.toml"
            path.write_text("alpha beta \nnext\n", encoding="utf-8")
            config.write_text(
                '[keybindings.editor]\ncut = ["ctrl+x"]\npaste = ["ctrl+v"]\n',
                encoding="utf-8",
            )
            process, terminal = self.launch(path, ("--config", str(config)))
            try:
                screen, shown = self.read_until(process, terminal, b"alpha", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.decode(errors="replace"))
                # Move to the space, cut the rest of the line, then paste it on line two.
                os.write(terminal, b"\x1b[C" * 5 + b"\x0b\x1b[B\x01\x16\x13\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "alpha\n beta next\n")
            finally:
                self.close(process, terminal)

    def test_ctrl_k_cuts_each_cursor_row_and_copies_newline_joined_text(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            config = Path(directory) / "config.toml"
            path.write_text("alpha tail\nbeta tail\n", encoding="utf-8")
            config.write_text(
                '[keybindings.editor]\ncut = ["ctrl+x"]\npaste = ["ctrl+v"]\n',
                encoding="utf-8",
            )
            process, terminal = self.launch(path, ("--config", str(config)))
            try:
                screen = mouse_acceptance.TerminalScreen(30, 100)
                shown = mouse_acceptance.status.StatusBarAcceptance.read_until(
                    process,
                    terminal,
                    screen,
                    lambda: "sample.txt" in screen.line(29),
                    60,
                )
                self.assertTrue(shown, "file was not rendered")
                # Hide the gutter, place a second cursor after "b", and cut
                # both line tails from their independent cursor positions.
                self.assertTrue(
                    mouse_acceptance.status.StatusBarAcceptance.disable_line_numbers(
                        process, terminal, screen
                    )
                )
                os.write(
                    terminal,
                    b"\x1b[C" * 6
                    + mouse_acceptance.mouse(8, 2, 2)
                    + mouse_acceptance.mouse(8, 2, 2, release=True),
                )
                time.sleep(0.05)
                os.write(terminal, b"\x0b\x13\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "alpha \nb\n")
            finally:
                self.close(process, terminal)

    def test_emacs_key_aliases_match_cursor_and_edit_commands(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("alpha\nbeta\n", encoding="utf-8")
            process, terminal = self.launch(path)
            try:
                screen, shown = self.read_until(process, terminal, b"alpha", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.decode(errors="replace"))

                # Ctrl+F/N/P/B move like arrows; Ctrl+E/A like End/Home;
                # Ctrl+H/D delete like Backspace/Delete. Ctrl+[ cancels the command line.
                keys = b"\x06\x0e\x10\x06\x02\x05\x01X\x08\x04\x12set number\x1b"
                os.write(terminal, keys)
                time.sleep(0.15)  # Let crossterm distinguish Ctrl+[ from an Alt sequence.
                os.write(terminal, b"!\x13\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "!lpha\nbeta\n")
            finally:
                self.close(process, terminal)

    def test_page_keys_move_one_visible_text_page(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            original = [f"row{row:02}" for row in range(80)]
            path.write_text("\n".join(original) + "\n", encoding="utf-8")
            process, terminal = self.launch(path)
            try:
                screen, shown = self.read_until(process, terminal, b"row00", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.decode(errors="replace"))

                # At 30 terminal rows, 29 text rows are visible above the status bar.
                os.write(terminal, b"\x1b[6~\x01!\x1b[5~\x01?\x13\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                original[0] = "?" + original[0]
                original[29] = "!" + original[29]
                self.assertEqual(path.read_text(encoding="utf-8"), "\n".join(original) + "\n")
            finally:
                self.close(process, terminal)

    def test_control_j_u_page_aliases_without_enhanced_key_events(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            original = [f"row{row:02}" for row in range(80)]
            path.write_text("\n".join(original) + "\n", encoding="utf-8")
            process, terminal = self.launch(path)
            try:
                screen, shown = self.read_until(process, terminal, b"row00", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.decode(errors="replace"))

                # Ctrl+J / Ctrl+U are available through the legacy terminal encoding.
                os.write(terminal, b"\x0a\x01!\x15\x01?\x13\x11")
                self.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                original[0] = "?" + original[0]
                original[29] = "!" + original[29]
                self.assertEqual(path.read_text(encoding="utf-8"), "\n".join(original) + "\n")
            finally:
                self.close(process, terminal)

    @staticmethod
    def browser_row_contains(screen: status_acceptance.TerminalScreen, *fields: str) -> bool:
        return any(all(field in screen.line(row) for field in fields) for row in range(29))

    def wait_for_frame(self, process, terminal, screen, condition, message, timeout=10) -> None:
        shown = status_acceptance.StatusBarAcceptance.read_until(
            process, terminal, screen, condition, timeout
        )
        self.assertTrue(shown, message + "\n" + "\n".join(screen.line(row) for row in range(30)))

    @staticmethod
    def launch(
        path: Path, options: tuple[str, ...] = (), *, rows: int = 30
    ) -> tuple[subprocess.Popen[bytes], int]:
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, 100, 0, 0))
        env = os.environ | {
            "TERM": "xterm-256color",
            "LC_ALL": "C.UTF-8",
            "XDG_CONFIG_HOME": str(path.parent / ".xdg-config"),
        }
        process = subprocess.Popen(
            ["cargo", "run", "--quiet", "--locked", "--", *options, str(path)],
            cwd=ROOT,
            env=env,
            stdin=slave,
            stdout=slave,
            stderr=slave,
            close_fds=True,
            start_new_session=True,
        )
        os.close(slave)
        return process, master

    @staticmethod
    def read_until(
        process: subprocess.Popen[bytes], fd: int, needle: bytes, timeout: float
    ) -> tuple[bytes, bool]:
        data = bytearray()
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline and process.poll() is None:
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
    def wait_for_exit(process: subprocess.Popen[bytes], fd: int, timeout: float) -> None:
        deadline = time.monotonic() + timeout
        while process.poll() is None:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise subprocess.TimeoutExpired(process.args, timeout)
            ready, _, _ = select.select([fd], [], [], min(0.1, remaining))
            if ready:
                try:
                    os.read(fd, 4096)
                except OSError:
                    process.wait(timeout=max(0.001, deadline - time.monotonic()))

    @classmethod
    def close(cls, process: subprocess.Popen[bytes], fd: int) -> None:
        if process.poll() is None:
            try:
                os.write(fd, b"\x11")
                cls.wait_for_exit(process, fd, 2)
            except (OSError, subprocess.TimeoutExpired):
                process.kill()
                cls.wait_for_exit(process, fd, 2)
        os.close(fd)


if __name__ == "__main__":
    unittest.main()
