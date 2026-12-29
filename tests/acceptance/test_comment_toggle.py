from __future__ import annotations

import os
import tempfile
import unittest
from pathlib import Path

from tests.acceptance import test_inline_completion
from tests.acceptance import test_mouse_selection as mouse_helpers
from tests.acceptance import test_status_bar as status


class CommentToggleAcceptance(unittest.TestCase):
    def test_toggle_current_and_selected_lines_for_line_comment_syntaxes(self) -> None:
        fixtures = (
            ("sample.py", "    first()\n    second()\n", "    # first()\n    # second()\n"),
            ("sample.rs", "    first();\n    second();\n", "    // first();\n    // second();\n"),
            ("sample.js", "    first()\n    second()\n", "    // first()\n    // second()\n"),
            ("sample.toml", "    first()\n    second()\n", "    # first()\n    # second()\n"),
            ("sample.lua", "    first()\n    second()\n", "    -- first()\n    -- second()\n"),
            ("sample.lisp", "    first()\n    second()\n", "    ; first()\n    ; second()\n"),
            ("sample.wat", "    first()\n    second()\n", "    ;; first()\n    ;; second()\n"),
            ("sample.bat", "    first()\n    second()\n", "    REM first()\n    REM second()\n"),
        )
        for filename, original, commented in fixtures:
            with self.subTest(filename=filename), tempfile.TemporaryDirectory(
                prefix="nana-acceptance-"
            ) as directory:
                path = Path(directory) / filename
                path.write_text(original, encoding="utf-8")
                process, terminal = test_inline_completion.InlineCompletionAcceptance.launch(path)
                try:
                    screen = test_inline_completion.TerminalScreen(30, 100)
                    shown = test_inline_completion.InlineCompletionAcceptance.read_until(
                        process, terminal, screen, "first()", 60
                    )
                    self.assertTrue(shown, "file was not rendered: " + screen.text())

                    # Ctrl+L comments the current line; selecting the next line comments it too.
                    os.write(terminal, b"\x0c\x1b[B\x1b[1;2F\x0c\x13\x11")
                    test_inline_completion.InlineCompletionAcceptance.wait_for_exit(
                        process, terminal, 20
                    )
                    self.assertEqual(process.returncode, 0)
                    self.assertEqual(path.read_text(encoding="utf-8"), commented)
                finally:
                    test_inline_completion.InlineCompletionAcceptance.close(process, terminal)

                process, terminal = test_inline_completion.InlineCompletionAcceptance.launch(path)
                try:
                    screen = test_inline_completion.TerminalScreen(30, 100)
                    shown = test_inline_completion.InlineCompletionAcceptance.read_until(
                        process, terminal, screen, "first()", 20
                    )
                    self.assertTrue(shown, "saved comments were not rendered: " + screen.text())

                    # Select both lines and toggle the comments off before saving again.
                    os.write(terminal, b"\x1b[1;2B\x1b[1;2F\x0c\x13\x11")
                    test_inline_completion.InlineCompletionAcceptance.wait_for_exit(
                        process, terminal, 20
                    )
                    self.assertEqual(process.returncode, 0)
                    self.assertEqual(path.read_text(encoding="utf-8"), original)
                finally:
                    test_inline_completion.InlineCompletionAcceptance.close(process, terminal)

    def test_block_comment_wraps_selected_lines_together_and_commands_unwrap(self) -> None:
        for extension, opening, closing in (
            ("css", "/*", "*/"), ("html", "<!--", "-->"),
            ("xml", "<!--", "-->"), ("md", "<!--", "-->"),
        ):
            with self.subTest(extension=extension), tempfile.TemporaryDirectory(
                prefix="nana-block-comment-"
            ) as directory:
                path = Path(directory) / f"sample.{extension}"
                original = "first()\nsecond()\n"
                commented = f"{opening} first()\nsecond() {closing}\n"
                path.write_text(original, encoding="utf-8")
                for before, command, expected in (
                    (original, b"comment", commented),
                    (commented, b"toggle-comment", original),
                ):
                    self.assertEqual(path.read_text(encoding="utf-8"), before)
                    process, terminal = test_inline_completion.InlineCompletionAcceptance.launch(path)
                    try:
                        screen = test_inline_completion.TerminalScreen(30, 100)
                        self.assertTrue(test_inline_completion.InlineCompletionAcceptance.read_until(
                            process, terminal, screen, "first()", 60
                        ))
                        os.write(terminal, b"\x1b[1;2B\x1b[1;2F\x12" + command + b"\r\x13\x11")
                        test_inline_completion.InlineCompletionAcceptance.wait_for_exit(
                            process, terminal, 20
                        )
                        self.assertEqual(process.returncode, 0)
                        self.assertEqual(path.read_text(encoding="utf-8"), expected)
                    finally:
                        test_inline_completion.InlineCompletionAcceptance.close(process, terminal)

    def test_overlapping_cursor_selections_show_error_and_save_unchanged(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-overlap-comment-") as directory:
            path = Path(directory) / "sample.css"
            original = "abcdefgh\n"
            path.write_text(original, encoding="utf-8")
            process, terminal = status.StatusBarAcceptance.launch(path)
            screen = status.TerminalScreen(30, 100)
            try:
                self.assertTrue(status.StatusBarAcceptance.read_until(
                    process, terminal, screen, lambda: "sample.css" in screen.line(29), 60
                ))
                self.assertTrue(status.StatusBarAcceptance.disable_line_numbers(process, terminal, screen))
                # Add a cursor at offset two; Shift+Right makes ranges [0,4) and [2,6).
                os.write(terminal, mouse_helpers.mouse(8, 3, 1) + mouse_helpers.mouse(8, 3, 1, release=True))
                os.write(terminal, b"\x1b[1;2C" * 4 + b"\x0c")
                self.assertTrue(status.StatusBarAcceptance.read_until(
                    process, terminal, screen,
                    lambda: "Overlapping cursor selections" in screen.line(29), 20
                ), screen.line(29))
                os.write(terminal, b"\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), original)
            finally:
                status.StatusBarAcceptance.close(process, terminal)


if __name__ == "__main__":
    unittest.main()
