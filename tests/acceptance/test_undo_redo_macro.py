from __future__ import annotations

import os
import tempfile
import unittest
from pathlib import Path

from tests.acceptance import test_edit_save


class UndoRedoMacroAcceptance(unittest.TestCase):
    def test_typing_is_one_undo_group_and_redo_survives_save(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-history-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("base\n", encoding="utf-8")
            process, terminal = test_edit_save.EditSaveAcceptance.launch(path)
            try:
                screen, shown = test_edit_save.EditSaveAcceptance.read_until(
                    process, terminal, b"base", 60
                )
                self.assertTrue(shown, screen[-2000:].decode(errors="replace"))
                os_keys = b"xyz\x13\x1a\x19\x13\x11"
                os.write(terminal, os_keys)
                test_edit_save.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "xyzbase\n")
            finally:
                test_edit_save.EditSaveAcceptance.close(process, terminal)

    def test_recorded_insert_and_movement_replay_at_current_position(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-macro-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("base\n", encoding="utf-8")
            process, terminal = test_edit_save.EditSaveAcceptance.launch(path)
            try:
                screen, shown = test_edit_save.EditSaveAcceptance.read_until(
                    process, terminal, b"base", 60
                )
                self.assertTrue(shown, screen[-2000:].decode(errors="replace"))
                os.write(
                    terminal,
                    b"\x12macro-record\r\x12insert-text 'X'\r\x05\x12macro-stop\r"
                    b"\x01\x12macro-play\r\x1a\x19\x13\x11",
                )
                test_edit_save.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "XXbase\n")
            finally:
                test_edit_save.EditSaveAcceptance.close(process, terminal)

    def test_replayed_edit_uses_shift_selection(self) -> None:
        for edit, expected in ((b"\x1b[3~", "ef"), (b"\x7f", "ef"), (b"\r", "\n\nef")):
            with self.subTest(edit=edit), tempfile.TemporaryDirectory() as directory:
                path = Path(directory) / "sample.txt"
                path.write_text("abcdef", encoding="utf-8")
                process, terminal = test_edit_save.EditSaveAcceptance.launch(path)
                try:
                    screen, shown = test_edit_save.EditSaveAcceptance.read_until(
                        process, terminal, b"abcdef", 60
                    )
                    self.assertTrue(shown, screen[-2000:].decode(errors="replace"))
                    shift_right = b"\x1b[1;2C"
                    os.write(
                        terminal,
                        b"\x12macro-record\r" + shift_right * 2 + edit
                        + b"\x12macro-stop\r\x12macro-play\r\x13\x11",
                    )
                    test_edit_save.wait_for_exit(process, terminal, 20)
                    self.assertEqual(process.returncode, 0)
                    self.assertEqual(path.read_text(encoding="utf-8"), expected)
                finally:
                    test_edit_save.EditSaveAcceptance.close(process, terminal)

    def test_cancelled_repeat_restores_the_state_before_playback(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-macro-cancel-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("base\n", encoding="utf-8")
            process, terminal = test_edit_save.EditSaveAcceptance.launch(path)
            try:
                screen, shown = test_edit_save.EditSaveAcceptance.read_until(
                    process, terminal, b"base", 60
                )
                self.assertTrue(shown, screen[-2000:].decode(errors="replace"))
                os.write(
                    terminal,
                    b"\x12macro-record\rX\x12macro-stop\r\x01"
                    b"\x12macro-play 1000\r\x07\x13\x11",
                )
                test_edit_save.wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "Xbase\n")
            finally:
                test_edit_save.EditSaveAcceptance.close(process, terminal)


    def test_macro_records_document_edits_and_ignores_command_prompt_input(self) -> None:
        record = b"\x12macro-record\r"
        stop = b"\x12macro-stop\r"
        play = b"\x12macro-play\r"
        paste_start, paste_end = b"\x1b[200~", b"\x1b[201~"
        for name, keys in (
            ("pasted command", record + b"\x12" + paste_start + b"insert-text X" + paste_end + b"\r" + stop),
            ("pasted document text", record + paste_start + b"X" + paste_end + stop),
            ("cancelled command", record + b"X" + stop + record + b"\x12ignored\x1b[27u" + stop),
        ):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                path = Path(directory) / "sample.txt"
                path.write_bytes(b"base\n")
                process, terminal = test_edit_save.EditSaveAcceptance.launch(path)
                try:
                    screen, shown = test_edit_save.EditSaveAcceptance.read_until(
                        process, terminal, b"base", 60
                    )
                    self.assertTrue(shown, screen[-2000:].decode(errors="replace"))
                    os.write(terminal, keys + play + b"\x13\x11")
                    test_edit_save.wait_for_exit(process, terminal, 20)
                    self.assertEqual(process.returncode, 0)
                    self.assertEqual(path.read_bytes(), b"XXbase\n")
                finally:
                    test_edit_save.EditSaveAcceptance.close(process, terminal)


if __name__ == "__main__":
    unittest.main()
