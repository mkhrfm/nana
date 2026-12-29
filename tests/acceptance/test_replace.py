from __future__ import annotations

import os
import tempfile
import unittest
from pathlib import Path

import tests.acceptance.test_inline_completion as terminal_helpers


class ReplaceAcceptance(unittest.TestCase):
    def test_input_batched_with_replace_runs_after_publication(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-replace-input-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_bytes(b"cat here\n")
            session = terminal_helpers.InlineCompletionAcceptance
            process, terminal = session.launch(path)
            screen = terminal_helpers.TerminalScreen(30, 100)
            try:
                self.assertTrue(session.read_until(process, terminal, screen, "cat here", 30))
                os.write(terminal, b"\x12replace cat dog")
                self.assertTrue(session.read_until(process, terminal, screen, "replace cat dog", 10))
                os.write(terminal, b"\rXY")
                self.assertTrue(session.read_until(process, terminal, screen, "dog here", 10))
                os.write(terminal, b"\x13\x11")
                session.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_bytes(), b"XYdog here\n")
            finally:
                session.close(process, terminal)

    def test_literal_replace_only_changes_the_keyboard_selection(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-replace-selection-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("cat outside cat\n", encoding="utf-8")
            process, terminal = terminal_helpers.InlineCompletionAcceptance.launch(path)
            screen = terminal_helpers.TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    terminal_helpers.InlineCompletionAcceptance.read_until(
                        process, terminal, screen, "cat outside", 30
                    ),
                    "file was not rendered: " + screen.text(),
                )
                shift_right = b"\x1b[1;2C"
                os.write(terminal, shift_right * 3 + b"\x12replace cat dog\r")
                self.assertTrue(
                    terminal_helpers.InlineCompletionAcceptance.read_until(
                        process, terminal, screen, "Replaced 1 occurrence(s)", 10
                    ),
                    "selection replacement did not complete: " + screen.text(),
                )
                os.write(terminal, b"\x13\x11")
                terminal_helpers.InlineCompletionAcceptance.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "dog outside cat\n")
            finally:
                terminal_helpers.InlineCompletionAcceptance.close(process, terminal)

    def test_regex_replace_expands_capture_and_saves(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-replace-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("cat-123 cat-456\n", encoding="utf-8")
            process, terminal = terminal_helpers.InlineCompletionAcceptance.launch(path)
            screen = terminal_helpers.TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    terminal_helpers.InlineCompletionAcceptance.read_until(
                        process, terminal, screen, "cat-123", 30
                    ),
                    "file was not rendered: " + screen.text(),
                )
                os.write(terminal, b"\x12replace-regex 'cat-(\\d+)' '$1'\r")
                self.assertTrue(
                    terminal_helpers.InlineCompletionAcceptance.read_until(
                        process, terminal, screen, "Replaced 2 occurrence(s)", 10
                    ),
                    "replace completion was not shown: " + screen.text(),
                )
                os.write(terminal, b"\x13\x11")
                terminal_helpers.InlineCompletionAcceptance.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "123 456\n")
            finally:
                terminal_helpers.InlineCompletionAcceptance.close(process, terminal)

    def test_long_replace_shows_progress_before_completion(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-replace-progress-") as directory:
            path = Path(directory) / "large.txt"
            with path.open("wb") as stream:
                stream.write(b"x\n" * (4 * 1024 * 1024))
                stream.write(b"needle\n")
            process, terminal = terminal_helpers.InlineCompletionAcceptance.launch(path)
            screen = terminal_helpers.TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    terminal_helpers.InlineCompletionAcceptance.read_until(
                        process, terminal, screen, "x", 30
                    ),
                    "file was not rendered: " + screen.text(),
                )
                os.write(terminal, b"\x12replace needle marker\r")
                shown = terminal_helpers.InlineCompletionAcceptance.read_until(
                    process, terminal, screen, "Replacing", 10
                )
                self.assertTrue(shown, "replacement progress was not shown: " + screen.text())
                completed = terminal_helpers.InlineCompletionAcceptance.read_until(
                    process, terminal, screen, "Replaced 1 occurrence(s)", 20
                )
                self.assertTrue(completed, "replace did not complete: " + screen.text())
                os.write(terminal, b"\x13\x11")
                terminal_helpers.InlineCompletionAcceptance.wait_for_exit(process, terminal, 30)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.stat().st_size, 8 * 1024 * 1024 + 7)
                with path.open("rb") as stream:
                    stream.seek(-7, os.SEEK_END)
                    self.assertEqual(stream.read(), b"marker\n")
            finally:
                terminal_helpers.InlineCompletionAcceptance.close(process, terminal)


if __name__ == "__main__":
    unittest.main()
