from __future__ import annotations

import fcntl
import os
import struct
import tempfile
import termios
import unittest
from pathlib import Path

from tests.acceptance import test_status_bar as status

TerminalScreen = status.TerminalScreen


class WrapAcceptance(unittest.TestCase):
    def test_wrapped_screen_visual_movement_and_save(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-wrap-") as directory:
            path = Path(directory) / "wrap.txt"
            original = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMN\r\nshort\r\n"
            path.write_bytes(original)
            proc, fd = status.StatusBarAcceptance.launch(path)
            try:
                screen = TerminalScreen(30, 100)
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "UTF-8" in screen.line(29), 60))
                self.assertTrue(status.StatusBarAcceptance.disable_line_numbers(proc, fd, screen))
                fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 8, 20, 0, 0))
                screen = TerminalScreen(8, 20)
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: screen.line(1) == "short", 10))
                os.write(fd, b"\x12wrap true\r")
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: screen.line(1) == "uvwxyzABCDEFGHIJKLMN", 10), repr(screen.cells))
                self.assertEqual(screen.line(0), "abcdefghijklmnopqrst")
                # Down moves one displayed row within the same document line.
                # An inserted marker makes its document position externally observable.
                os.write(fd, b"\x1b[B!\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_bytes(), original[:20] + b"!" + original[20:])
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_selection_across_wrap_and_toggle_preserves_content(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-wrap-") as directory:
            path = Path(directory) / "wrap.txt"
            path.write_bytes(b"abcdefghijklmnopqrstuvwxyz0123456789\nTAIL\n")
            proc, fd = status.StatusBarAcceptance.launch(
                path,
                '[keybindings.editor]\ncopy = ["ctrl+c"]\ncut = ["ctrl+x"]\npaste = ["ctrl+v"]\n',
            )
            try:
                screen = TerminalScreen(30, 100)
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "UTF-8" in screen.line(29), 60))
                self.assertTrue(status.StatusBarAcceptance.disable_line_numbers(proc, fd, screen))
                fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 8, 20, 0, 0))
                screen = TerminalScreen(8, 20)
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: screen.line(1) == "TAIL", 10))
                os.write(fd, b"\x12wrap\r")
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: screen.line(1) == "uvwxyz0123456789", 10))
                # Select first displayed row, copy, switch off without losing selection,
                # replace it, then paste at the logical line end.
                os.write(fd, b"\x1b[1;2B\x03\x12wrap false\r!\x1b[F\x16\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_bytes(), b"!uvwxyz0123456789abcdefghijklmnopqrst\nTAIL\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_repeated_motion_is_processed_without_a_lingering_backlog(self) -> None:
        import time

        for text in ("abcdefghijklmnop" * 50, "日本語" * 250):
            with self.subTest(unicode=text.startswith("日")), tempfile.TemporaryDirectory(prefix="nana-wrap-motion-") as directory:
                path = Path(directory) / "motion.txt"
                source = (text + "\n") * 80
                path.write_text(source, encoding="utf-8")
                proc, fd = status.StatusBarAcceptance.launch(path)
                try:
                    screen = TerminalScreen(30, 100)
                    self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "UTF-8" in screen.line(29), 60))
                    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
                    screen = TerminalScreen(40, 120)
                    self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "UTF-8" in screen.line(39), 10))
                    os.write(fd, b"\x12wrap true\r")
                    self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "Wrap" in screen.line(39), 10))
                    started = time.monotonic()
                    os.write(fd, b"\x1b[C" * 200 + b"!\x13\x11")
                    status.StatusBarAcceptance.wait_for_exit(proc, fd, 2)
                    self.assertLess(time.monotonic() - started, 2)
                    self.assertEqual(proc.returncode, 0)
                    self.assertEqual(path.read_text(encoding="utf-8"), source[:200] + "!" + source[200:])
                finally:
                    status.StatusBarAcceptance.close(proc, fd)

    def test_queued_wrap_and_gutter_changes_use_the_new_geometry(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-wrap-geometry-") as directory:
            path = Path(directory) / "motion.txt"
            source = "a" * 2000 + "\n"
            path.write_text(source, encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            try:
                screen = TerminalScreen(30, 100)
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "UTF-8" in screen.line(29), 60))
                self.assertTrue(status.StatusBarAcceptance.disable_line_numbers(proc, fd, screen))
                # width100, gutter4 (two digit upper-bound line number + spaces).
                # After first Down offset100 becomes x4 on the reflowed second row,
                # so next Down yields196, not200. Commands and moves share one burst.
                os.write(fd, b"\x12wrap true\r\x1b[B\x12line-number true\r\x1b[B!\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), source[:196] + "!" + source[196:])
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_queued_sticky_toggle_uses_the_new_page_height(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-sticky-geometry-") as directory:
            path = Path(directory) / "scopes.txt"
            source = "root\n    middle\n" + "        leaf\n" * 200
            path.write_text(source, encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            try:
                screen = TerminalScreen(30, 100)
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "UTF-8" in screen.line(29), 60
                    )
                )
                fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 12, 40, 0, 0))
                screen = TerminalScreen(12, 40)
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "UTF-8" in screen.line(11), 10
                    )
                )
                os.write(fd, b"\x12goto-line 100\r")
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc,
                        fd,
                        screen,
                        lambda: any(screen.line(row).startswith("100 ") for row in range(11)),
                        10,
                    ),
                    "goto-line 100 was not visible in the body",
                )
                # Removing two pinned rows increases the page from 9 to 11 rows.
                # The command and PageDown arrive in one input burst.
                os.write(fd, b"\x12sticky-scroll false\r\x12page-down\r!\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                lines = source.splitlines(keepends=True)
                expected_offset = sum(len(line) for line in lines[:110])
                self.assertEqual(
                    path.read_text(encoding="utf-8"),
                    source[:expected_offset] + "!" + source[expected_offset:],
                )
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_resize_and_queued_movement_use_the_new_width(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-wrap-resize-") as directory:
            path = Path(directory) / "motion.txt"
            source = "a" * 2000 + "\n"
            path.write_text(source, encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            try:
                screen = TerminalScreen(30, 100)
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "UTF-8" in screen.line(29), 60))
                self.assertTrue(status.StatusBarAcceptance.disable_line_numbers(proc, fd, screen))
                os.write(fd, b"\x12wrap true\r")
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "Wrap" in screen.line(29), 10))
                fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 8, 40, 0, 0))
                os.write(fd, b"\x1b[B!\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), source[:40] + "!" + source[40:])
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_japanese_markdown_all_directions_at_80_by_60(self) -> None:
        import select
        import time

        with tempfile.TemporaryDirectory(prefix="nana-wrap-markdown-") as directory:
            path = Path(directory) / "notes.md"
            line = "日本語を含む Markdown の説明文です。短い行を表示します。"
            source = (line + "\n") * 200
            path.write_text(source, encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            try:
                screen = TerminalScreen(30, 100)
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "UTF-8" in screen.line(29), 60))
                fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 60, 80, 0, 0))
                screen = TerminalScreen(60, 80)
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "UTF-8" in screen.line(59), 10))
                os.write(fd, b"\x12wrap true\r")
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "Wrap" in screen.line(59), 10))
                self.assertIn("notes.md", screen.line(59))
                self.assertIn("Markdown", screen.line(59))
                self.assertIn("UTF-8", screen.line(59))
                self.assertIn("LF", screen.line(59))
                self.assertTrue(status.StatusBarAcceptance.read_until(
                    proc, fd, screen, lambda: "1/200:1/33" in screen.line(59), 10
                ), screen.line(59))
                self.assertNotIn("Wrap: on", screen.line(59))
                # Drain the last frame's tail, then ensure idle polling emits no repeated redraw.
                while select.select([fd], [], [], 0.05)[0]:
                    os.read(fd, 4096)
                self.assertFalse(select.select([fd], [], [], 0.25)[0], "idle wrap kept redrawing")
                started = time.monotonic()
                os.write(fd, b"\x1b[C\x1b[B\x1b[D\x1b[A" * 100 + b"!\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 2)
                self.assertLess(time.monotonic() - started, 2)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "!" + source)
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_typing_preserves_the_visible_top_and_cursor_row(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-wrap-edit-") as directory:
            path = Path(directory) / "notes.md"
            source = "".join(f"row{i:02d} 日本語の説明\n" for i in range(80))
            path.write_text(source, encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            try:
                screen = TerminalScreen(30, 100)
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "UTF-8" in screen.line(29), 60))
                self.assertTrue(status.StatusBarAcceptance.disable_line_numbers(proc, fd, screen))
                os.write(fd, b"\x12wrap true\r")
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "Wrap" in screen.line(29), 10))
                os.write(fd, b"\x1b[B" * 40)
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "41/80:1/" in screen.line(29), 10))
                os.write(fd, b"\x1b[A" * 18)
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "23/80:1/" in screen.line(29), 10))
                os.write(fd, b"!")
                self.assertTrue(status.StatusBarAcceptance.read_until(proc, fd, screen, lambda: "!row22" in screen.line(10), 3), repr([screen.line(i) for i in range(30)]))
                self.assertTrue(screen.line(0).startswith("row12"))
                os.write(fd, b"\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(path.read_text(encoding="utf-8"), source.replace("row22", "!row22", 1))
            finally:
                status.StatusBarAcceptance.close(proc, fd)
