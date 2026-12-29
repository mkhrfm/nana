from __future__ import annotations

import os
import tempfile
import unittest
from pathlib import Path

import tests.acceptance.test_inline_completion as inline_completion


class IncrementalSearchAcceptance(unittest.TestCase):
    def test_bracketed_paste_edits_the_search_query_and_refreshes_the_match(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-search-paste-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("alpha\nalphaZ remains\n", encoding="utf-8")
            process, terminal = inline_completion.InlineCompletionAcceptance.launch(path)
            screen = inline_completion.TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    inline_completion.InlineCompletionAcceptance.read_until(
                        process, terminal, screen, "alphaZ remains", 30
                    ),
                    "file was not rendered: " + screen.text(),
                )
                os.write(terminal, b"\x1b[103;5ualpha")
                self.assertTrue(
                    inline_completion.InlineCompletionAcceptance.read_until(
                        process, terminal, screen, "Search: alpha", 5
                    ),
                    "search query was not rendered: " + screen.text(),
                )
                os.write(terminal, b"\x1b[200~Z\x1b[201~\r!\x13\x11")
                inline_completion.InlineCompletionAcceptance.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "alpha\n!alphaZ remains\n")
            finally:
                inline_completion.InlineCompletionAcceptance.close(process, terminal)

    def test_ctrl_g_searches_cycles_modes_and_edit_starts_at_the_match(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-search-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text(
                "first line\nneedle one\nneedle two\nneedle three\nlast line\n",
                encoding="utf-8",
            )
            process, terminal = inline_completion.InlineCompletionAcceptance.launch(path)
            screen = inline_completion.TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    inline_completion.InlineCompletionAcceptance.read_until(
                        process, terminal, screen, "first line", 30
                    ),
                    "file was not rendered: " + screen.text(),
                )
                os.write(terminal, b"\x1b[103;5u")
                self.assertTrue(
                    inline_completion.InlineCompletionAcceptance.read_until(
                        process, terminal, screen, "Search:", 5
                    ),
                    "search prompt was not rendered: " + screen.text(),
                )
                for label in ("Search[i]:", "Search[*]:", "Search[*i]:", "Search:"):
                    os.write(terminal, b"\x1b[103;5u")
                    self.assertTrue(
                        inline_completion.InlineCompletionAcceptance.read_until(
                            process, terminal, screen, label, 5
                        ),
                        f"search mode {label} was not rendered: {screen.text()}",
                    )
                    self.assertEqual(
                        "(windowed: 16 KiB overlap)" in screen.text(),
                        "*" in label,
                        f"window notice for {label}: {screen.text()}",
                    )
                os.write(
                    terminal,
                    b"needle\x1b[A\x1b[110;5u\x1b[B\x1b[112;5u\x1b[A\rX\x13\x11",
                )
                inline_completion.InlineCompletionAcceptance.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(
                    path.read_text(encoding="utf-8"),
                    "first line\nneedle one\nXneedle two\nneedle three\nlast line\n",
                )
            finally:
                inline_completion.InlineCompletionAcceptance.close(process, terminal)


if __name__ == "__main__":
    unittest.main()
