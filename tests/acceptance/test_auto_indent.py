from __future__ import annotations

import os
import select
import subprocess
import tempfile
import time
import unittest
from pathlib import Path

from tests.acceptance import test_edit_save, test_inline_completion


class AutoIndentAcceptance(unittest.TestCase):
    def test_indent_and_unindent_apply_to_every_selected_line(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            original = "one\ntwo\nthree\n"
            path.write_text(original, encoding="utf-8")
            selection = b"\x1b[1;2B\x1b[1;2B\x1b[1;2F"
            process, terminal = test_edit_save.EditSaveAcceptance.launch(path)
            screen = test_inline_completion.TerminalScreen(30, 100)
            try:
                shown, initial_output = self.read_until(process, terminal, screen, "one", 60)
                self.assertTrue(shown, f"file was not rendered: {initial_output!r}")
                os.write(terminal, selection + b"\t\x13\x11")
                test_edit_save.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "    one\n    two\n    three\n")
            finally:
                test_edit_save.EditSaveAcceptance.close(process, terminal)

            process, terminal = test_edit_save.EditSaveAcceptance.launch(path)
            screen = test_inline_completion.TerminalScreen(30, 100)
            try:
                shown, initial_output = self.read_until(process, terminal, screen, "one", 60)
                self.assertTrue(shown, f"file was not rendered: {initial_output!r}")
                os.write(terminal, selection + b"\x1b[Z\x13\x11")
                test_edit_save.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), original)
            finally:
                test_edit_save.EditSaveAcceptance.close(process, terminal)

    def test_shift_tab_removes_one_tab_indent_level(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.go"
            path.write_text("\talpha\n", encoding="utf-8")
            process, terminal = test_edit_save.EditSaveAcceptance.launch(path)
            screen = test_inline_completion.TerminalScreen(30, 100)
            try:
                shown, initial_output = self.read_until(process, terminal, screen, "alpha", 60)
                self.assertTrue(
                    shown,
                    f"initial text was not rendered; input=b''; exit={process.poll()}; "
                    f"terminal screen={screen.text()!r}; output={initial_output!r}",
                )
                keys = b"\x1b[Z\x13\x11"
                os.write(terminal, keys)
                test_edit_save.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "alpha\n")
            finally:
                test_edit_save.EditSaveAcceptance.close(process, terminal)

    def test_tab_indents_line_start_even_when_cursor_is_inside_line(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("alpha\n", encoding="utf-8")
            process, terminal = test_edit_save.EditSaveAcceptance.launch(path)
            screen = test_inline_completion.TerminalScreen(30, 100)
            try:
                shown, initial_output = self.read_until(process, terminal, screen, "alpha", 60)
                self.assertTrue(
                    shown,
                    f"initial text was not rendered; input=b''; exit={process.poll()}; "
                    f"terminal screen={screen.text()!r}; output={initial_output!r}",
                )
                keys = b"\x1b[C\t\x13\x11"
                os.write(terminal, keys)
                test_edit_save.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "    alpha\n")
            finally:
                test_edit_save.EditSaveAcceptance.close(process, terminal)

    def test_new_line_keeps_current_indentation_and_saves(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("    fn main() {}\n", encoding="utf-8")
            process, terminal = test_edit_save.EditSaveAcceptance.launch(path)
            screen = test_inline_completion.TerminalScreen(30, 100)
            try:
                shown, initial_output = self.read_until(process, terminal, screen, "fn main() {}", 60)
                self.assertTrue(
                    shown,
                    f"initial text was not rendered; input=b''; exit={process.poll()}; "
                    f"terminal screen={screen.text()!r}; output={initial_output!r}",
                )
                keys = b"\x1b[F\rlet value = 1;\x13\x11"
                os.write(terminal, keys)
                test_edit_save.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(
                    path.read_text(encoding="utf-8"),
                    "    fn main() {}\n    let value = 1;\n",
                    f"input={keys!r}; initial terminal output={initial_output[-8192:]!r}",
                )
            finally:
                test_edit_save.EditSaveAcceptance.close(process, terminal)

    @staticmethod
    def read_until(
        process: subprocess.Popen[bytes],
        fd: int,
        screen: test_inline_completion.TerminalScreen,
        needle: str,
        timeout: float,
    ) -> tuple[bool, bytes]:
        output = bytearray()
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline and process.poll() is None:
            ready, _, _ = select.select([fd], [], [], 0.1)
            if ready:
                try:
                    chunk = os.read(fd, 4096)
                except OSError:
                    break
                output.extend(chunk)
                screen.feed(chunk)
                if needle in screen.text():
                    return True, bytes(output)
        return needle in screen.text(), bytes(output)

if __name__ == "__main__":
    unittest.main()
