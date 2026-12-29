from __future__ import annotations

import os
import tempfile
import unittest
from pathlib import Path

from tests.acceptance import test_selection_clipboard as terminal_helpers


class SelectionSurroundAcceptance(unittest.TestCase):
    def test_closing_bracket_surrounds_keyboard_selection_by_default(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-surround-default-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("abc outside\n", encoding="utf-8")
            process, terminal = terminal_helpers.SelectionClipboardAcceptance.launch(path)
            try:
                _, shown = terminal_helpers.SelectionClipboardAcceptance.read_until(
                    process, terminal, b"abc outside", 30
                )
                self.assertTrue(shown, "file was not rendered")
                os.write(terminal, b"\x1b[1;2C" * 3 + b")\x13\x11")
                terminal_helpers.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "(abc) outside\n")
            finally:
                terminal_helpers.SelectionClipboardAcceptance.close(process, terminal)

    def test_configured_pair_surrounds_and_escapes_selection(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-surround-config-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("a<<<b\n", encoding="utf-8")
            config = (
                "[[settings.common.surround-pairs]]\n"
                'triggers = "x"\n'
                'start = "<<<"\n'
                'end = ">>>"\n'
                'escape = "\\\\"\n'
            )
            process, terminal = terminal_helpers.SelectionClipboardAcceptance.launch(path, config)
            try:
                _, shown = terminal_helpers.SelectionClipboardAcceptance.read_until(
                    process, terminal, b"a<<<b", 30
                )
                self.assertTrue(shown, "file was not rendered")
                os.write(terminal, b"\x1b[1;2C" * 5 + b"x\x13\x11")
                terminal_helpers.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "<<<a\\<<<b>>>\n")
            finally:
                terminal_helpers.SelectionClipboardAcceptance.close(process, terminal)


if __name__ == "__main__":
    unittest.main()
