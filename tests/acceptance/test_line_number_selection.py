from __future__ import annotations

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from tests.acceptance import test_status_bar as status
from tests.acceptance.test_mouse_selection import TerminalScreen, mouse

INTERNAL_CLIPBOARD = '[keybindings.editor]\ncopy = ["ctrl+c"]\ncut = ["ctrl+x"]\npaste = ["ctrl+v"]\n'


class LineNumberSelectionAcceptance(unittest.TestCase):
    def test_line_number_click_copies_one_crlf_line(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-line-click-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_bytes(b"alpha\r\nbeta\r\ngamma\r\n")
            proc, fd = status.StatusBarAcceptance.launch(path, INTERNAL_CLIPBOARD)
            screen = TerminalScreen(30, 100)
            try:
                self.enable_line_numbers(proc, fd, screen)
                os.write(fd, mouse(0, 1, 2) + mouse(0, 1, 2, release=True) + b"\x03")
                os.write(fd, mouse(0, 4, 3) + mouse(0, 4, 3, release=True) + b"\x16\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_bytes(), b"alpha\r\nbeta\r\nbeta\r\ngamma\r\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_line_number_drag_selects_multiple_lines_in_both_directions(self) -> None:
        for anchor_row, endpoint_row in ((2, 3), (3, 2)):
            with self.subTest(anchor=anchor_row, endpoint=endpoint_row), tempfile.TemporaryDirectory(
                prefix="nana-line-drag-"
            ) as directory:
                path = Path(directory) / "sample.txt"
                path.write_text("one\ntwo\nthree\nfour\n", encoding="utf-8")
                proc, fd = status.StatusBarAcceptance.launch(path, INTERNAL_CLIPBOARD)
                screen = TerminalScreen(30, 100)
                try:
                    self.enable_line_numbers(proc, fd, screen)
                    os.write(
                        fd,
                        mouse(0, 1, anchor_row)
                        + mouse(32, 1, endpoint_row)
                        + mouse(0, 1, endpoint_row, release=True)
                        + b"\x03",
                    )
                    os.write(fd, mouse(0, 4, 4) + mouse(0, 4, 4, release=True) + b"\x16\x13\x11")
                    status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                    self.assertEqual(proc.returncode, 0)
                    self.assertEqual(path.read_text(encoding="utf-8"), "one\ntwo\nthree\ntwo\nthree\nfour\n")
                finally:
                    status.StatusBarAcceptance.close(proc, fd)

    def test_click_on_wrapped_continuation_selects_the_logical_line(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-line-wrap-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text(("x" * 110) + "\nsecond\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path, INTERNAL_CLIPBOARD)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                os.write(fd, b"\x12wrap true\r")
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "Wrap" in screen.line(29), 10
                    )
                )
                os.write(fd, b"\x12line-number true\r")
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: " 1  " in screen.line(0), 10
                    )
                )
                # Row 2 is the continuation of logical line 1 at 100x30.
                os.write(fd, mouse(0, 1, 2) + mouse(0, 1, 2, release=True) + b"\x18\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "second\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_cutting_an_empty_line_preserves_its_neighbors(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-line-empty-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("one\n\nthree\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path, INTERNAL_CLIPBOARD)
            screen = TerminalScreen(30, 100)
            try:
                self.enable_line_numbers(proc, fd, screen)
                os.write(fd, mouse(0, 1, 2) + mouse(0, 1, 2, release=True) + b"\x18\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "one\nthree\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    @staticmethod
    def enable_line_numbers(
        proc: subprocess.Popen[bytes],
        fd: int,
        screen: TerminalScreen,
    ) -> None:
        if not status.StatusBarAcceptance.read_until(
            proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
        ):
            raise AssertionError(f"status bar was not rendered: {screen.line(29)}")
        os.write(fd, b"\x12line-number true\r")
        if not status.StatusBarAcceptance.read_until(
            proc, fd, screen, lambda: screen.line(0).startswith("1  "), 10
        ):
            raise AssertionError(f"line numbers were not enabled: {screen.line(0)}")


if __name__ == "__main__":
    unittest.main()
