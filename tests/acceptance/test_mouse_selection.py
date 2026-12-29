from __future__ import annotations

import os
import select
import tempfile
import time
import unittest
from pathlib import Path

from tests.acceptance import test_status_bar as status

TerminalScreen = status.TerminalScreen


class MouseCaptureScreen(TerminalScreen):
    def __init__(self, rows: int, columns: int) -> None:
        super().__init__(rows, columns)
        self.tail = b""
        self.enabled: set[int] = set()
        self.disabled: set[int] = set()

    def feed(self, data: bytes) -> None:
        combined = self.tail + data
        for mode in (1000, 1002, 1003, 1015, 1006):
            if f"\x1b[?{mode}h".encode() in combined:
                self.enabled.add(mode)
            if f"\x1b[?{mode}l".encode() in combined:
                self.disabled.add(mode)
        self.tail = combined[-32:]
        super().feed(data)


def mouse(code: int, x: int, y: int, *, release: bool = False) -> bytes:
    final = "m" if release else "M"
    return f"\x1b[<{code};{x};{y}{final}".encode()


class MouseSelectionAcceptance(unittest.TestCase):
    def test_double_click_groups_japanese_scripts_and_stops_at_punctuation(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-double-click-japanese-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("私は「猫カフェ」へ。 self.abc\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                # The Japanese script run ends at brackets; '.' splits the code token.
                os.write(
                    fd,
                    mouse(0, 12, 1)
                    + mouse(0, 12, 1, release=True)
                    + mouse(0, 12, 1)
                    + mouse(0, 12, 1, release=True)
                    + b"\x1b[3~",
                )
                time.sleep(0.05)
                os.write(
                    fd,
                    mouse(0, 17, 1)
                    + mouse(0, 17, 1, release=True)
                    + mouse(0, 17, 1)
                    + mouse(0, 17, 1, release=True)
                    + b"\x1b[3~\x13\x11",
                )
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "私は「」へ。 .abc\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_double_click_selects_and_deletes_a_word(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-double-click-word-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("alpha beta\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                # Two clicks on the same cell select alpha; Delete proves the selection.
                os.write(
                    fd,
                    mouse(0, 5, 1)
                    + mouse(0, 5, 1, release=True)
                    + mouse(0, 5, 1)
                    + mouse(0, 5, 1, release=True)
                    + b"\x1b[3~\x13\x11",
                )
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), " beta\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_click_after_horizontal_wheel_uses_scrolled_unicode_position(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-horizontal-click-") as directory:
            path = Path(directory) / "sample.txt"
            source = "abc界defghijklmnop\n"
            path.write_text(source, encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(status.StatusBarAcceptance.read_until(
                    proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60))
                self.assertTrue(status.StatusBarAcceptance.disable_line_numbers(proc, fd, screen))
                os.write(fd, mouse(67, 1, 1))
                self.assertTrue(status.StatusBarAcceptance.read_until(
                    proc, fd, screen, lambda: screen.line(0).startswith("界"), 5))
                os.write(fd, mouse(0, 3, 1) + mouse(0, 3, 1, release=True) + b"!\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "abc界!defghijklmnop\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_horizontal_wheel_renders_and_keyboard_restores_cursor(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-horizontal-wheel-") as directory:
            path = Path(directory) / "sample.txt"
            log = Path(directory) / "events.log"
            source = "abcdefghijklmnopqrstuvwxyz" + "z" * 180 + "\n"
            path.write_text(source, encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path, key_log=log)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(status.StatusBarAcceptance.read_until(
                    proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60))
                os.write(fd, mouse(67, 10, 1))
                self.assertTrue(status.StatusBarAcceptance.read_until(
                    proc, fd, screen, lambda: "defghijk" in screen.line(0) and "abcdefgh" not in screen.line(0), 5))
                os.write(fd, mouse(66, 10, 1))
                self.assertTrue(status.StatusBarAcceptance.read_until(
                    proc, fd, screen, lambda: "abcdefghijklmnopqrstuvwxyz" in screen.line(0), 5))
                os.write(fd, mouse(69, 10, 1))  # Shift + wheel down
                self.assertTrue(status.StatusBarAcceptance.read_until(
                    proc, fd, screen, lambda: "defghijk" in screen.line(0) and "abcdefgh" not in screen.line(0), 5))
                os.write(fd, b"X\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "X" + source)
                self.assertIn("mouse kind=ScrollRight", log.read_text(encoding="utf-8"))
                self.assertIn("mouse kind=ScrollLeft", log.read_text(encoding="utf-8"))
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_paste_at_quit_confirmation_preserves_scrolled_view(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-quit-paste-scroll-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("".join(f"abcROW-{row:02d}\n" for row in range(60)), encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(status.StatusBarAcceptance.read_until(
                    proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60))
                self.assertTrue(status.StatusBarAcceptance.disable_line_numbers(proc, fd, screen))
                os.write(fd, b"!" + mouse(65, 1, 1) + mouse(67, 1, 1) + b"\x11")
                self.assertTrue(status.StatusBarAcceptance.read_until(
                    proc, fd, screen, lambda: "Save changes?" in screen.line(29), 5))
                self.assertEqual(screen.line(0), "ROW-03")
                # Cancel after the paste so the normal status bar confirms both events ran.
                os.write(fd, b"\x1b[200~n\x1b[201~\x1b")
                self.assertTrue(status.StatusBarAcceptance.read_until(
                    proc, fd, screen, lambda: "sample.txt" in screen.line(29), 5))
                self.assertEqual(screen.line(0), "ROW-03")
                os.write(fd, b"\x11n")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_wheel_scroll_preserves_cursor_position(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-mouse-wheel-") as directory:
            path = Path(directory) / "sample.txt"
            log = Path(directory) / "events.log"
            path.write_text("abcdefghij\n" * 20, encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path, key_log=log)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                # Scrolling the viewport does not move the insertion point.
                os.write(fd, mouse(65, 10, 5) + b"X\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertRegex(log.read_text(encoding="utf-8"), r"mouse kind=ScrollDown")
                self.assertEqual(path.read_text(encoding="utf-8"), "Xabcdefghij\n" + "abcdefghij\n" * 19)
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_cursor_movement_after_wheel_scroll_restores_cursor_visibility(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-mouse-wheel-cursor-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("abcdefghij\n" * 20, encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                os.write(fd, mouse(65, 10, 5) + b"\x1b[BX\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "abcdefghij\nXabcdefghij\n" + "abcdefghij\n" * 18)
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_alt_drag_replaces_a_rectangular_selection(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-rectangular-mouse-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("abcd\ns\nefgh\nijkl\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                self.assertTrue(status.StatusBarAcceptance.disable_line_numbers(proc, fd, screen))
                # Alt+drag from column one to two across four logical lines.
                os.write(
                    fd,
                    mouse(8, 2, 1)
                    + mouse(40, 3, 4)
                    + mouse(8, 3, 4, release=True)
                    + b"X\x13\x11",
                )
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "aXcd\nsX\neXgh\niXkl\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_alt_mouse_event_is_in_terminal_diagnostic_log(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-mouse-log-") as directory:
            root = Path(directory)
            path = root / "sample.txt"
            log = root / "events.log"
            path.write_text("one\ntwo\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path, key_log=log)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                os.write(fd, mouse(8, 2, 2) + mouse(8, 2, 2, release=True) + b"\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertRegex(
                    log.read_text(encoding="utf-8"),
                    r"mouse kind=Down\(Left\) column=1 row=1 modifiers=.*ALT",
                )
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_alt_click_adds_cursor_and_up_moves_each_before_edit(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-multi-cursor-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("one\ntwo\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                self.assertTrue(status.StatusBarAcceptance.disable_line_numbers(proc, fd, screen))
                # SGR button bit 3 reports Alt; x=2/y=2 is column one on line two.
                os.write(fd, mouse(8, 2, 2) + mouse(8, 2, 2, release=True))
                time.sleep(0.05)
                os.write(fd, b"\x1b[A")
                time.sleep(0.05)
                os.write(fd, b"X\x1b")
                time.sleep(0.05)
                os.write(fd, b"Y\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "XYoXne\ntwo\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_shift_vertical_selects_and_replaces_at_every_cursor(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-multi-cursor-shift-vertical-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("abcd\nabcd\nabcd\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                self.assertTrue(status.StatusBarAcceptance.disable_line_numbers(proc, fd, screen))
                # Add a cursor at row two, column three, then select downward from both.
                os.write(fd, mouse(8, 4, 2) + mouse(8, 4, 2, release=True))
                time.sleep(0.05)
                os.write(fd, b"\x1b[1;2BX\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "XabcXd\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_left_click_moves_cursor_to_a_grapheme_boundary(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-mouse-click-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("ab界cd\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                # Click on c, after the two-cell Japanese grapheme.
                os.write(fd, mouse(0, 8, 1) + mouse(0, 8, 1, release=True))
                moved = status.StatusBarAcceptance.read_until(
                    proc, fd, screen, lambda: "1/1:4/5" in screen.line(29), 5
                )
                self.assertTrue(moved, f"cursor did not follow mouse click: {screen.line(29)}")
                os.write(fd, b"!\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "ab界!cd\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_shift_click_selects_from_existing_cursor_in_both_directions(self) -> None:
        for anchor, endpoint in ((3, 7), (7, 3)):
            with self.subTest(anchor=anchor, endpoint=endpoint), tempfile.TemporaryDirectory(
                prefix="nana-shift-click-"
            ) as directory:
                path = Path(directory) / "sample.txt"
                path.write_text("abcdefghij\n", encoding="utf-8")
                proc, fd = status.StatusBarAcceptance.launch(path)
                screen = TerminalScreen(30, 100)
                try:
                    self.assertTrue(
                        status.StatusBarAcceptance.read_until(
                            proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                        )
                    )
                    # SGR mouse modifier bit 4 represents Shift.
                    os.write(
                        fd,
                        mouse(0, anchor + 3, 1)
                        + mouse(0, anchor + 3, 1, release=True)
                        + mouse(4, endpoint + 3, 1)
                        + mouse(4, endpoint + 3, 1, release=True)
                        + b"\x18\x13\x11",
                    )
                    status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                    self.assertEqual(proc.returncode, 0)
                    self.assertEqual(path.read_text(encoding="utf-8"), "abghij\n")
                finally:
                    status.StatusBarAcceptance.close(proc, fd)

    def test_shift_click_uses_selection_start_as_anchor_when_selection_exists(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-shift-click-existing-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("abcdefghij\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                # First select [2, 6), leaving the cursor at 6, then extend from 2 to 9.
                os.write(
                    fd,
                    mouse(0, 6, 1)
                    + mouse(32, 10, 1)
                    + mouse(0, 10, 1, release=True)
                    + mouse(4, 13, 1)
                    + mouse(4, 13, 1, release=True)
                    + b"\x18\x13\x11",
                )
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "abj\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_left_drag_selects_in_both_directions_for_internal_copy(self) -> None:
        for anchor, endpoint in ((3, 7), (7, 3)):
            with self.subTest(direction="reverse" if anchor > endpoint else "forward"), tempfile.TemporaryDirectory(
                prefix="nana-mouse-drag-"
            ) as directory:
                path = Path(directory) / "sample.txt"
                path.write_text("abcdefghij\n", encoding="utf-8")
                proc, fd = status.StatusBarAcceptance.launch(
                    path,
                    '[keybindings.editor]\ncopy = ["ctrl+c"]\ncut = ["ctrl+x"]\npaste = ["ctrl+v"]\n',
                )
                screen = TerminalScreen(30, 100)
                try:
                    self.assertTrue(
                        status.StatusBarAcceptance.read_until(
                            proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                        )
                    )
                    os.write(
                        fd,
                        mouse(0, anchor + 3, 1)
                        + mouse(32, endpoint + 3, 1)
                        + mouse(0, endpoint + 3, 1, release=True),
                    )
                    expected_col = endpoint
                    moved = status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: f"1/1:{expected_col}" in screen.line(29), 5
                    )
                    self.assertTrue(moved, f"drag endpoint was not applied: {screen.line(29)}")
                    os.write(fd, b"\x03" + mouse(0, 14, 1) + mouse(0, 14, 1, release=True) + b"\x16")
                    os.write(fd, mouse(0, 6, 1) + mouse(32, 10, 1) + mouse(0, 10, 1, release=True) + b"\x18\x13\x11")
                    status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                    self.assertEqual(proc.returncode, 0)
                    self.assertEqual(path.read_text(encoding="utf-8"), "abghijcdef\n")
                finally:
                    status.StatusBarAcceptance.close(proc, fd)

    def test_mouse_coordinates_account_for_wrap_and_line_number_gutter(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-mouse-wrap-") as directory:
            path = Path(directory) / "sample.txt"
            source = ("abcdefghijklmnopqrstuvwxyz" * 10) + "\n"
            path.write_text(source, encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                os.write(fd, b"\x12line-number true\r")
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: screen.line(0).startswith("1  "), 10
                    )
                )
                os.write(fd, mouse(0, 8, 1) + mouse(0, 8, 1, release=True))
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "1/1:5" in screen.line(29), 5
                    ),
                    f"nonwrapped gutter click landed at {screen.line(29)}",
                )
                # Return to the first document position before enabling wrap.
                os.write(fd, mouse(0, 4, 1) + mouse(0, 4, 1, release=True))
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "1/1:1" in screen.line(29), 5
                    )
                )
                os.write(fd, b"\x12wrap true\r")
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "Wrap" in screen.line(29), 10
                    )
                )
                # At 100x30 the gutter is four cells and the wrapped row starts
                # at offset 96. Cell 3 on that row maps to offset 99.
                os.write(fd, mouse(0, 8, 2) + mouse(0, 8, 2, release=True))
                moved = status.StatusBarAcceptance.read_until(
                    proc, fd, screen, lambda: "1/1:100" in screen.line(29), 5
                )
                self.assertTrue(moved, f"wrapped click landed at {screen.line(29)}")
                os.write(fd, b"!\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), source[:99] + "!" + source[99:])
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_unsupported_buttons_and_status_bar_do_not_move_cursor(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-mouse-outside-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("abcdefghij\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                os.write(fd, b"\x12line-number true\r")
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: screen.line(0).startswith("1  "), 10
                    )
                )
                os.write(
                    fd,
                    mouse(2, 5, 1)
                    + mouse(2, 5, 1, release=True)
                    + mouse(64, 5, 1)
                    + mouse(0, 10, 30)
                    + mouse(0, 10, 30, release=True)
                    + b"!\x13\x11",
                )
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "!abcdefghij\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_keyboard_selection_after_mouse_drag_uses_a_fresh_anchor(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-mouse-keyboard-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("abcdefghij\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(
                path,
                '[keybindings.editor]\ncopy = ["ctrl+c"]\ncut = ["ctrl+x"]\npaste = ["ctrl+v"]\n',
            )
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                os.write(
                    fd,
                    mouse(0, 6, 1)
                    + mouse(32, 10, 1)
                    + mouse(0, 10, 1, release=True)
                    + b"\x1b[C\x1b[1;2D\x03"
                    + mouse(0, 14, 1)
                    + mouse(0, 14, 1, release=True)
                    + b"\x16\x13\x11",
                )
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "abcdefghijg\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_mouse_events_do_not_interfere_with_command_input(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-mouse-command-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("abcdefghij\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                os.write(fd, b"\x12" + mouse(0, 6, 1) + mouse(0, 6, 1, release=True) + b"line-number true\r!\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "!abcdefghij\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_mouse_selection_replaces_command_input(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-mouse-command-select-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("before\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                os.write(fd, b"\x12insert-text abc")
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "insert-text abc" in screen.line(29), 5
                    )
                )
                # The colon occupies cell 0; select the trailing abc in the prompt.
                os.write(fd, mouse(0, 14, 30) + mouse(32, 17, 30) + mouse(0, 17, 30, release=True) + b"xyz\r\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "xyzbefore\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_mouse_selection_replaces_search_query(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-mouse-search-select-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("needle xyz\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = TerminalScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                os.write(fd, b"\x07needle")
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "Search: needle" in screen.line(29), 5
                    )
                )
                # Search: plus its surrounding spaces occupies the first nine cells.
                os.write(fd, mouse(0, 10, 30) + mouse(32, 16, 30) + mouse(0, 16, 30, release=True) + b"xyz\r!\x13\x11")
                status.StatusBarAcceptance.wait_for_exit(proc, fd, 10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "needle !xyz\n")
            finally:
                status.StatusBarAcceptance.close(proc, fd)

    def test_mouse_capture_is_disabled_on_exit(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-mouse-mode-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("text\n", encoding="utf-8")
            proc, fd = status.StatusBarAcceptance.launch(path)
            screen = MouseCaptureScreen(30, 100)
            try:
                self.assertTrue(
                    status.StatusBarAcceptance.read_until(
                        proc, fd, screen, lambda: "sample.txt" in screen.line(29), 60
                    )
                )
                self.assertEqual(screen.enabled, {1000, 1002, 1003, 1015, 1006})
                os.write(fd, b"\x11")
                deadline = time.monotonic() + 10
                while time.monotonic() < deadline:
                    ready, _, _ = select.select([fd], [], [], 0.1)
                    if ready:
                        try:
                            screen.feed(os.read(fd, 4096))
                        except OSError:
                            break
                    elif proc.poll() is not None:
                        break
                self.assertEqual(proc.wait(timeout=1), 0)
                self.assertEqual(screen.disabled, {1000, 1002, 1003, 1015, 1006})
            finally:
                status.StatusBarAcceptance.close(proc, fd)


if __name__ == "__main__":
    unittest.main()
