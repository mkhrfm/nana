from __future__ import annotations

import fcntl
import os
import pty
import re
import select
import signal
import stat
import struct
import subprocess
import sys
import tempfile
import termios
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def plain_terminal_text(data: bytes) -> bytes:
    return re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]", b"", data)


def wait_for_exit(proc: subprocess.Popen[bytes], fd: int, timeout: float) -> None:
    # Drain terminal output while waiting, so PTY backpressure cannot block exit.
    deadline = time.monotonic() + timeout
    while proc.poll() is None:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise subprocess.TimeoutExpired(proc.args, timeout)
        ready, _, _ = select.select([fd], [], [], min(0.1, remaining))
        if ready:
            try:
                os.read(fd, 4096)
            except OSError:
                proc.wait(timeout=max(0.001, deadline - time.monotonic()))


class EditSaveAcceptance(unittest.TestCase):
    def test_refused_setid_save_can_save_edits_elsewhere_in_the_same_session(self) -> None:
        from tests.acceptance import test_status_bar as status
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "privileged.txt"
            source.write_bytes(b"original")
            source.chmod(0o4755)
            before = source.stat()
            self.assertEqual(stat.S_IMODE(before.st_mode), 0o4755, "fixture requires setuid-capable filesystem")
            process, terminal = self.launch(source, root)
            screen = status.TerminalScreen(30, 100)

            def shown(message: str) -> bool:
                return status.StatusBarAcceptance.read_until(
                    process, terminal, screen, lambda: any(message in screen.line(row) for row in range(30)), 10)

            try:
                self.assertTrue(shown("privileged.txt"))
                os.write(terminal, b"edit-\x13")
                self.assertTrue(shown("set-user-ID"))
                self.assertTrue(shown("Save as (same directory)"))
                os.write(terminal, b"\x1b")
                self.assertTrue(shown("[+]"))
                os.write(terminal, b"\x13")
                self.assertTrue(shown("Save as (same directory)"))
                os.write(terminal, b"plain.txt\r")
                self.assertTrue(shown("plain.txt"))
                os.write(terminal, b"\x11")
                wait_for_exit(process, terminal, 10)
                self.assertEqual(source.read_bytes(), b"original")
                self.assertEqual(source.stat().st_ino, before.st_ino)
                self.assertEqual(source.stat().st_mode, before.st_mode)
                self.assertEqual((root / "plain.txt").read_bytes(), b"edit-original")
                self.assertEqual((root / "plain.txt").stat().st_mode & 0o6000, 0)
            finally:
                self.close(process, terminal)

    def test_existing_save_keeps_native_access_acl_under_inheriting_parent(self) -> None:
        if sys.platform not in ("darwin", "linux"):
            self.skipTest("native save ACL coverage is for macOS and Linux")
        for explicit in (True, False):
            with self.subTest(explicit=explicit), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                source = root / "source.txt"
                source.write_bytes(b"original")
                source.chmod(0o754)
                if sys.platform == "darwin":
                    if explicit:
                        subprocess.run(["chmod", "+a", "user:nobody deny read", source], check=True)
                    subprocess.run(["chmod", "+a", "user:nobody allow read,file_inherit,directory_inherit", root], check=True)

                    def access_acl() -> list[bytes]:
                        return subprocess.check_output(["ls", "-ledn", source]).splitlines()[1:]
                else:
                    undefined = 0xffffffff
                    acl = struct.pack("<I", 2) + b"".join(
                        struct.pack("<HHI", tag, bits, principal) for tag, bits, principal in (
                            (1, 7, undefined), (2, 0, 65534), (4, 5, undefined),
                            (16, 5, undefined), (32, 4, undefined),
                        )
                    )
                    if explicit:
                        os.setxattr(source, "system.posix_acl_access", acl)
                    os.setxattr(root, "system.posix_acl_default", acl)

                    def access_acl() -> list[bytes]:
                        name = "system.posix_acl_access"
                        return [os.getxattr(source, name)] if name in os.listxattr(source) else []
                before, expected = source.stat(), access_acl()
                self.assertEqual(bool(expected), explicit)
                process, terminal = self.launch(source, root)
                try:
                    self.assertTrue(self.read_until(process, terminal, b"source.txt", 20)[1])
                    os.write(terminal, b"edited-\x13\x11")
                    wait_for_exit(process, terminal, 15)
                    self.assertEqual(process.returncode, 0)
                finally:
                    self.close(process, terminal)
                after = source.stat()
                self.assertEqual(source.read_bytes(), b"edited-original")
                self.assertNotEqual(before.st_ino, after.st_ino)
                self.assertEqual((before.st_uid, before.st_gid, before.st_mode),
                                 (after.st_uid, after.st_gid, after.st_mode))
                self.assertEqual(expected, access_acl())
                self.assertEqual(list(root.glob(".nana-*")), [])

    def test_emergency_creation_failure_reports_error_and_restores_terminal(self) -> None:
        from tests.acceptance.test_terminal_paste_receive import Receiver

        for sig in (signal.SIGTERM, signal.SIGHUP):
            with self.subTest(signal=sig.name), tempfile.TemporaryDirectory() as directory:
                parent = Path(directory) / "work"
                parent.mkdir()
                path = parent / "source.txt"
                path.write_bytes(b"alpha\n")
                receiver = Receiver(path)
                try:
                    receiver.write(b"!")
                    receiver.wait(lambda: b"[+]" in plain_terminal_text(receiver.screen), 5)
                    # Make the original absolute path fail with ENOTDIR even as root.
                    moved = parent.rename(parent.with_name("moved"))
                    parent.write_bytes(b"keep")
                    receiver.proc.send_signal(sig)
                    self.assertEqual(receiver.proc.wait(timeout=5), 1)
                    receiver.drain()
                    self.assertIn(b"nana: ", receiver.screen)
                    # macOS marks input for reprocessing (PENDIN) on returning
                    # to canonical mode. Probe read readiness as the shell would.
                    self.assertEqual(select.select([receiver.slave], [], [], 0)[0], [])
                    self.assertEqual(termios.tcgetattr(receiver.slave), receiver.original_termios)
                    self.assertIn(b"\x1b[?2004l", receiver.screen)
                    self.assertEqual((moved / path.name).read_bytes(), b"alpha\n")
                    self.assertEqual(parent.read_bytes(), b"keep")
                    self.assertEqual(list(moved.glob("*.save*")), [])
                finally:
                    receiver.close()

    def test_sigterm_and_sighup_save_modified_buffers_without_changing_source(self) -> None:
        for received_signal in (signal.SIGTERM, signal.SIGHUP):
            with self.subTest(signal=received_signal.name), tempfile.TemporaryDirectory(
                prefix="nana-signal-save-"
            ) as directory:
                path = Path(directory) / "source.txt"
                path.write_bytes(b"original")
                process, terminal = self.launch(path)
                try:
                    _, shown = self.read_until(process, terminal, b"source.txt", 60)
                    self.assertTrue(shown, "editor did not open source file")
                    os.write(terminal, b"-edit")
                    _, edited = self.read_until(process, terminal, b"[+]", 5)
                    self.assertTrue(edited, "edit was not reflected in the editor")

                    self.signal_and_wait(process, terminal, received_signal)

                    self.assertEqual(path.read_bytes(), b"original")
                    self.assertEqual(path.with_name("source.txt.save").read_bytes(), b"-editoriginal")
                finally:
                    self.close(process, terminal)

    def test_signals_do_not_save_unchanged_or_read_only_buffers(self) -> None:
        for received_signal in (signal.SIGTERM, signal.SIGHUP):
            with self.subTest(signal=received_signal.name, mode="unchanged"), tempfile.TemporaryDirectory(
                prefix="nana-signal-clean-"
            ) as directory:
                path = Path(directory) / "source.txt"
                path.write_bytes(b"original")
                process, terminal = self.launch(path)
                try:
                    _, shown = self.read_until(process, terminal, b"source.txt", 60)
                    self.assertTrue(shown, "editor did not open source file")
                    self.signal_and_wait(process, terminal, received_signal)
                    self.assertEqual(path.read_bytes(), b"original")
                    self.assertFalse(path.with_name("source.txt.save").exists())
                finally:
                    self.close(process, terminal)

            with self.subTest(signal=received_signal.name, mode="read-only"), tempfile.TemporaryDirectory(
                prefix="nana-signal-read-only-"
            ) as directory:
                path = Path(directory) / "source.txt"
                path.write_bytes(b"original")
                process, terminal = self.launch(path, args=("--read-only",))
                try:
                    _, shown = self.read_until(process, terminal, b"[RO]", 60)
                    self.assertTrue(shown, "read-only session did not start")
                    os.write(terminal, b"-edit")
                    _, edited = self.read_until(process, terminal, b"[+]", 5)
                    self.assertTrue(edited, "read-only edit was not reflected")
                    self.signal_and_wait(process, terminal, received_signal)
                    self.assertEqual(path.read_bytes(), b"original")
                    self.assertFalse(path.with_name("source.txt.save").exists())
                finally:
                    self.close(process, terminal)

    def test_emergency_save_preserves_existing_save_and_utf8_bom(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-signal-save-collision-") as directory:
            path = Path(directory) / "source.txt"
            path.write_bytes(b"\xef\xbb\xbforiginal")
            existing_save = path.with_name("source.txt.save")
            existing_save.write_bytes(b"previous recovery")
            process, terminal = self.launch(path)
            try:
                _, shown = self.read_until(process, terminal, b"source.txt", 60)
                self.assertTrue(shown, "editor did not open BOM file")
                os.write(terminal, b"-edit")
                _, edited = self.read_until(process, terminal, b"[+]", 5)
                self.assertTrue(edited, "edit was not reflected in the editor")
                self.signal_and_wait(process, terminal, signal.SIGTERM)

                self.assertEqual(path.read_bytes(), b"\xef\xbb\xbforiginal")
                self.assertEqual(existing_save.read_bytes(), b"previous recovery")
                self.assertEqual(
                    path.with_name("source.txt.save.1").read_bytes(),
                    b"\xef\xbb\xbf-editoriginal",
                )
            finally:
                self.close(process, terminal)

    def test_untitled_signal_creates_nana_save(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-signal-untitled-") as directory:
            process, terminal = self.launch_untitled(Path(directory))
            try:
                _, shown = self.read_until(process, terminal, b"[untitled]", 60)
                self.assertTrue(shown, "untitled editor did not start")
                os.write(terminal, b"unsaved text")
                screen, edited = self.read_until(process, terminal, b"unsaved text", 5)
                self.assertTrue(
                    edited,
                    "untitled edit was not reflected: " + screen.decode(errors="replace"),
                )
                self.signal_and_wait(process, terminal, signal.SIGHUP)
                self.assertEqual((Path(directory) / "nana.save").read_bytes(), b"unsaved text")
            finally:
                self.close(process, terminal)

    def test_save_rejects_a_file_without_current_write_access(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-no-file-write-") as directory:
            path = Path(directory) / "source.txt"
            path.write_text("original", encoding="utf-8")
            original_mode = stat.S_IMODE(path.stat().st_mode)
            path.chmod(original_mode & ~0o222)
            try:
                try:
                    with path.open("r+b"):
                        pass
                except PermissionError:
                    pass
                else:
                    self.skipTest("current user can open the chmod read-only file for writing")

                process, terminal = self.launch(path)
                try:
                    self.read_until(process, terminal, b"source.txt", 60)
                    os.write(terminal, b"!\x13")
                    screen, shown = self.read_until(process, terminal, b"Cannot save:", 5)
                    self.assertTrue(shown, "save did not report denied file access: " + screen.decode(errors="replace"))
                    self.assertEqual(path.read_text(encoding="utf-8"), "original")
                    os.write(terminal, b"\x11n")
                    wait_for_exit(process, terminal, 20)
                    self.assertEqual(process.returncode, 0)
                finally:
                    self.close(process, terminal)
            finally:
                path.chmod(original_mode)

    def test_read_only_session_allows_edits_but_never_saves_on_quit(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-read-only-save-") as directory:
            path = Path(directory) / "source.txt"
            path.write_text("original", encoding="utf-8")
            process, terminal = self.launch(path, args=("--read-only",))
            try:
                screen, shown = self.read_until(process, terminal, b"[RO]", 60)
                self.assertTrue(shown, "read-only status was not shown: " + screen.decode(errors="replace"))
                os.write(terminal, b"-edit")
                _, edited = self.read_until(process, terminal, b"[+]", 5)
                self.assertTrue(edited, "read-only edit was not reflected")
                os.write(terminal, b"\x11")
                screen, shown = self.read_until(process, terminal, b"Save", 5)
                self.assertTrue(
                    shown,
                    "Ctrl+Q did not ask how to handle edits: " + screen.decode(errors="replace"),
                )
                os.write(terminal, b"y")
                screen, shown = self.read_until(process, terminal, b"Cannot save in", 5)
                self.assertTrue(shown, "quit-save did not reject saving: " + screen.decode(errors="replace"))
                self.assertEqual(path.read_text(encoding="utf-8"), "original")
                os.write(terminal, b"\x11")
                _, shown = self.read_until(process, terminal, b"Save", 5)
                self.assertTrue(shown, "read-only session did not return to quit confirmation")
                os.write(terminal, b"n")
                wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "original")
            finally:
                self.close(process, terminal)

    def test_utf8_bom_is_hidden_from_text_and_preserved_when_saving(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-utf8-bom-") as directory:
            path = Path(directory) / "bom.txt"
            path.write_bytes(b"\xef\xbb\xbfhello")
            process, terminal = self.launch(path)
            try:
                screen, shown = self.read_until(process, terminal, b"UTF-8 BOM", 60)
                self.assertTrue(shown, "BOM encoding was not shown: " + screen.decode(errors="replace"))
                self.assertIn(b"hello", screen)
                os.write(terminal, b"!\x13\x11")
                wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_bytes(), b"\xef\xbb\xbf!hello")
            finally:
                self.close(process, terminal)

    def test_file_end_edit_preserves_original_terminator_with_and_without_bom(self) -> None:
        for prefix in (b"", b"\xef\xbb\xbf"):
            for body, expected in (
                (b"", b"!"),
                (b"x", b"x!"),
                (b"\n", b"!\n"),
                (b"\r\n", b"!\r\n"),
                (b"hello\n", b"hello!\n"),
                (b"hello\r\n", b"hello!\r\n"),
                (b"\nabc", b"\nabc!"),
                (b"\r\nabc", b"\r\nabc!"),
            ):
                with self.subTest(bom=bool(prefix), body=body), tempfile.TemporaryDirectory(
                    prefix="nana-file-end-bom-"
                ) as directory:
                    path = Path(directory) / "tail.txt"
                    path.write_bytes(prefix + body)
                    process, terminal = self.launch(path)
                    try:
                        _, shown = self.read_until(process, terminal, b"tail.txt", 60)
                        self.assertTrue(shown, "editor did not open source file")
                        os.write(terminal, b"\x12file-end\r!\x13\x11")
                        wait_for_exit(process, terminal, 20)
                        self.assertEqual(process.returncode, 0)
                        self.assertEqual(path.read_bytes(), prefix + expected)
                    finally:
                        self.close(process, terminal)

    def test_ctrl_q_prompts_and_saves_through_ctrl_s_flow(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-quit-save-") as directory:
            path = Path(directory) / "source.txt"
            path.write_text("original", encoding="utf-8")
            process, terminal = self.launch(path)
            try:
                _, shown = self.read_until(process, terminal, b"source.txt", 60)
                self.assertTrue(shown, "editor did not open source file")
                os.write(terminal, b"-nana\x11")
                screen, shown = self.read_until(process, terminal, b"Esc (or Ctrl+[) to cancel", 5)
                self.assertTrue(shown, "Ctrl+Q did not ask whether to save: " + screen.decode(errors="replace"))
                os.write(terminal, b"y")
                wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "-nanaoriginal")
            finally:
                self.close(process, terminal)

    def test_ctrl_q_can_cancel_or_exit_without_saving(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-quit-discard-") as directory:
            path = Path(directory) / "source.txt"
            path.write_text("original", encoding="utf-8")
            process, terminal = self.launch(path)
            try:
                self.read_until(process, terminal, b"source.txt", 60)
                os.write(terminal, b"-nana\x11")
                screen, shown = self.read_until(process, terminal, b"Esc (or Ctrl+[) to cancel", 5)
                self.assertTrue(shown, "Ctrl+Q did not ask whether to save: " + screen.decode(errors="replace"))
                os.write(terminal, b"\x1b")
                _, shown = self.read_until(process, terminal, b"[+]", 5)
                self.assertTrue(shown, "cancel did not return to the edited document")
                os.write(terminal, b"\x11")
                self.read_until(process, terminal, b"Esc (or Ctrl+[) to cancel", 5)
                os.write(terminal, b"n")
                wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "original")
            finally:
                self.close(process, terminal)

    def test_quit_command_exits_without_unsaved_changes(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "source.txt"
            path.write_bytes(b"original")
            process, terminal = self.launch(path)
            try:
                self.assertTrue(self.read_until(process, terminal, b"source.txt", 60)[1])
                os.write(terminal, b"\x12quit\r")
                wait_for_exit(process, terminal, 5)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_bytes(), b"original")
            finally:
                self.close(process, terminal)

    def test_quit_command_preserves_save_confirmation(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "source.txt"
            path.write_bytes(b"original")
            process, terminal = self.launch(path)
            try:
                self.assertTrue(self.read_until(process, terminal, b"source.txt", 60)[1])
                os.write(terminal, b"edit-\x12quit\r")
                self.assertTrue(self.read_until(process, terminal, b"[y] yes", 5)[1])
                os.write(terminal, b"\x1b")
                self.assertTrue(self.read_until(process, terminal, b"[+]", 5)[1])
                self.assertEqual(path.read_bytes(), b"original")

                os.write(terminal, b"\x12quit\r")
                self.assertTrue(self.read_until(process, terminal, b"[y] yes", 5)[1])
                os.write(terminal, b"y")
                wait_for_exit(process, terminal, 5)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_bytes(), b"edit-original")
            finally:
                self.close(process, terminal)

    def test_save_command_opens_save_as_for_untitled_document(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            process, terminal = self.launch_untitled(root)
            try:
                self.assertTrue(self.read_until(process, terminal, b"[untitled]", 60)[1])
                os.write(terminal, b"content\x12save\r")
                self.assertTrue(self.read_until(process, terminal, b"Save as (current directory)", 5)[1])
                os.write(terminal, b"saved.txt\r\x11")
                wait_for_exit(process, terminal, 5)
                self.assertEqual(process.returncode, 0)
                self.assertEqual((root / "saved.txt").read_bytes(), b"content")
            finally:
                self.close(process, terminal)

    def test_save_command_preserves_external_change_confirmation(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            path = root / "source.txt"
            path.write_bytes(b"original")
            process, terminal = self.launch(path)
            try:
                self.assertTrue(self.read_until(process, terminal, b"source.txt", 60)[1])
                os.write(terminal, b"edit-")
                self.assertTrue(self.read_until(process, terminal, b"[+]", 5)[1])
                replacement = root / "replacement"
                replacement.write_bytes(b"external version")
                replacement.replace(path)

                os.write(terminal, b"\x12save\r")
                self.assertTrue(self.read_until(process, terminal, b"[o] overwrite", 5)[1])
                self.assertEqual(path.read_bytes(), b"external version")
                os.write(terminal, b"o\x11")
                wait_for_exit(process, terminal, 5)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_bytes(), b"edit-original")
            finally:
                self.close(process, terminal)

    def test_read_stdin_without_file_then_save_under_entered_name(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-stdin-untitled-") as directory:
            process, terminal = self.launch_with_stdin(None, b"piped input", Path(directory))
            try:
                screen, shown = self.read_until(process, terminal, b"input", 60)
                self.assertTrue(shown, "piped standard input was not loaded: " + screen.decode(errors="replace"))
                os.write(terminal, b"\x13from-stdin.txt\r\x11")
                wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual((Path(directory) / "from-stdin.txt").read_text(), "piped input")
            finally:
                self.close(process, terminal)

    def test_read_stdin_for_missing_named_file_then_save_to_that_path(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-stdin-named-") as directory:
            path = Path(directory) / "from-stdin.txt"
            process, terminal = self.launch_with_stdin(path, b"named piped input", Path(directory))
            try:
                screen, shown = self.read_until(process, terminal, b"input", 60)
                self.assertTrue(shown, "piped standard input was not loaded: " + screen.decode(errors="replace"))
                os.write(terminal, b"\x13\x11")
                wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(), "named piped input")
            finally:
                self.close(process, terminal)

    def test_open_missing_file_in_existing_directory_and_create_it_on_save(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-new-file-") as directory:
            parent = Path(directory) / "existing-directory"
            parent.mkdir()
            path = parent / "new-file.txt"
            process, terminal = self.launch(path)
            try:
                screen, shown = self.read_until(process, terminal, b"new-file.txt", 60)
                self.assertTrue(shown, "editor did not open the requested missing file")
                os.write(terminal, b"new content\x13\x11")
                wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "new content")
            finally:
                self.close(process, terminal)

    def test_start_without_file_and_save_as_in_starting_directory(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-untitled-") as directory:
            master, slave = pty.openpty()
            fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
            env = os.environ | {"TERM": "xterm-256color", "LC_ALL": "C.UTF-8", "XDG_CONFIG_HOME": str(Path(directory) / ".xdg-config")}
            process = subprocess.Popen(
                [
                    "cargo", "run", "--quiet", "--locked", "--manifest-path",
                    str(ROOT / "Cargo.toml"),
                ],
                cwd=directory, env=env, stdin=slave, stdout=slave, stderr=slave,
                close_fds=True,
                start_new_session=True,
            )
            os.close(slave)
            try:
                _, shown = self.read_until(process, master, b"[untitled]", 60)
                self.assertTrue(shown, "untitled editor did not start")
                os.write(master, b"hello\x13new.txt\r\x11")
                wait_for_exit(process, master, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual((Path(directory) / "new.txt").read_text(), "hello")
            finally:
                self.close(process, master)

    def test_save_as_combines_typed_and_bracketed_pasted_filename(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-save-as-paste-") as directory:
            root = Path(directory)
            process, terminal = self.launch_untitled(root)
            try:
                _, shown = self.read_until(process, terminal, b"[untitled]", 60)
                self.assertTrue(shown, "untitled editor did not start")
                os.write(terminal, b"document text\x13")
                _, shown = self.read_until(process, terminal, b"Save as", 5)
                self.assertTrue(shown, "save-as prompt was not displayed")
                os.write(terminal, b"type-\x1b[200~paste\x1b[201~.txt\r\x11")
                wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual((root / "type-paste.txt").read_bytes(), b"document text")
            finally:
                self.close(process, terminal)

    def test_save_as_tab_completes_filename_in_starting_directory(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-save-as-completion-") as directory:
            root = Path(directory)
            (root / "sample.txt").write_text("existing", encoding="utf-8")
            master, slave = pty.openpty()
            fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
            env = os.environ | {"TERM": "xterm-256color", "LC_ALL": "C.UTF-8", "XDG_CONFIG_HOME": str(root / ".xdg-config")}
            process = subprocess.Popen(
                ["cargo", "run", "--quiet", "--locked", "--manifest-path", str(ROOT / "Cargo.toml")],
                cwd=directory, env=env, stdin=slave, stdout=slave, stderr=slave,
                close_fds=True, start_new_session=True,
            )
            os.close(slave)
            try:
                self.read_until(process, master, b"[untitled]", 60)
                os.write(master, b"content\x13\t-copy\r\x11")
                wait_for_exit(process, master, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual((root / "sample.txt-copy").read_text(encoding="utf-8"), "content")
                self.assertEqual((root / "sample.txt").read_text(encoding="utf-8"), "existing")
            finally:
                self.close(process, master)

    def test_save_as_failure_is_shown_in_status_bar(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-untitled-error-") as directory:
            master, slave = pty.openpty()
            fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
            env = os.environ | {"TERM": "xterm-256color", "LC_ALL": "C.UTF-8", "XDG_CONFIG_HOME": str(Path(directory) / ".xdg-config")}
            process = subprocess.Popen(
                [
                    "cargo", "run", "--quiet", "--locked", "--manifest-path",
                    str(ROOT / "Cargo.toml"),
                ],
                cwd=directory, env=env, stdin=slave, stdout=slave, stderr=slave,
                close_fds=True,
                start_new_session=True,
            )
            os.close(slave)
            try:
                self.read_until(process, master, b"[untitled]", 60)
                os.write(master, b"\x13.\r")
                _, shown = self.read_until(process, master, b"Error:", 5)
                self.assertTrue(shown, "save error was not displayed")
                os.write(master, b"\x11")
                wait_for_exit(process, master, 10)
            finally:
                self.close(process, master)

    def test_external_change_can_be_saved_under_a_new_name(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-conflict-save-as-") as directory:
            root = Path(directory)
            source_directory = root / "existing"
            source_directory.mkdir()
            source = source_directory / "source.txt"
            source.write_text("original", encoding="utf-8")
            process, terminal = self.launch(source, root)
            try:
                _, shown = self.read_until(process, terminal, b"source.txt", 60)
                self.assertTrue(shown, "editor did not open source file")
                os.write(terminal, b"-nana")
                _, shown = self.read_until(process, terminal, b"[+]", 5)
                self.assertTrue(shown, "edit was not reflected in the editor")
                replacement = source.with_suffix(".replacement")
                replacement.write_text("external version", encoding="utf-8")
                os.replace(replacement, source)
                os.write(terminal, b"\x13")
                _, shown = self.read_until(process, terminal, b"File", 5)
                self.assertTrue(shown, "save conflict choices were not shown")
                os.write(terminal, b"\x1b")
                _, shown = self.read_until(process, terminal, b"[+]", 5)
                self.assertTrue(shown, "cancel did not return to the edited document")
                os.write(terminal, b"\x13")
                _, shown = self.read_until(process, terminal, b"File", 5)
                self.assertTrue(shown, "conflict prompt did not reopen after cancel")
                os.write(terminal, b"a")
                _, shown = self.read_until(process, terminal, b"as (same", 5)
                self.assertTrue(shown, "same-directory save-as prompt was not opened")
                os.write(terminal, b"s\t-copy.txt\r")
                _, shown = self.read_until(process, terminal, b"source.txt-copy.tx", 5)
                self.assertTrue(shown, "new destination was not saved")
                os.write(terminal, b"\x11")
                wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(source.read_text(encoding="utf-8"), "external version")
                self.assertEqual((source_directory / "source.txt-copy.txt").read_text(encoding="utf-8"), "-nanaoriginal")
            finally:
                self.close(process, terminal)

    def test_external_change_can_be_explicitly_overwritten(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-conflict-overwrite-") as directory:
            source = Path(directory) / "source.txt"
            source.write_text("original", encoding="utf-8")
            process, terminal = self.launch(source, source.parent)
            try:
                _, shown = self.read_until(process, terminal, b"source.txt", 60)
                self.assertTrue(shown, "editor did not open source file")
                os.write(terminal, b"-nana")
                _, shown = self.read_until(process, terminal, b"[+]", 5)
                self.assertTrue(shown, "edit was not reflected in the editor")
                replacement = source.with_suffix(".replacement")
                replacement.write_text("external version", encoding="utf-8")
                os.replace(replacement, source)
                os.write(terminal, b"\x13")
                _, shown = self.read_until(process, terminal, b"File", 5)
                self.assertTrue(shown, "save conflict choices were not shown")
                os.write(terminal, b"o\x11")
                wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(source.read_text(encoding="utf-8"), "-nanaoriginal")
            finally:
                self.close(process, terminal)

    def test_changed_destination_requires_a_new_decision_after_save_prompt(self) -> None:
        for disappeared in (True, False):
            with self.subTest(disappeared=disappeared), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                source = root / "source.txt"
                source.write_bytes(b"original")
                process, terminal = self.launch(source, root)
                from tests.acceptance import test_status_bar as status
                screen = status.TerminalScreen(30, 100)

                def shown(message: str) -> bool:
                    return status.StatusBarAcceptance.read_until(
                        process, terminal, screen,
                        lambda: any(message in screen.line(row) for row in range(30)), 10
                    )

                try:
                    self.assertTrue(shown("source.txt"))
                    os.write(terminal, b"edit-")
                    self.assertTrue(shown("[+]"))
                    if disappeared:
                        replacement = root / "replacement"
                        replacement.write_bytes(b"external")
                        replacement.replace(source)
                    else:
                        source.unlink()
                    os.write(terminal, b"\x11")
                    self.assertTrue(shown("Save changes?"))
                    os.write(terminal, b"y")
                    self.assertTrue(shown("File"))
                    if disappeared:
                        source.unlink()
                    else:
                        source.write_bytes(b"claimed by another writer")
                    os.write(terminal, b"o" if disappeared else b"r")
                    new_choice = "recreate" if disappeared else "overwrite"
                    self.assertTrue(shown(new_choice))
                    self.assertIsNone(process.poll())
                    if disappeared:
                        self.assertFalse(source.exists())
                    else:
                        self.assertEqual(source.read_bytes(), b"claimed by another writer")
                    os.write(terminal, b"\x1b")
                    self.assertTrue(shown("[+]"))
                    os.write(terminal, b"\x13")
                    self.assertTrue(shown("File"))
                    os.write(terminal, b"a")
                    self.assertTrue(shown("as (same"))
                    os.write(terminal, b"recovered.txt\r")
                    self.assertTrue(shown("recovered.tx"))
                    os.write(terminal, b"\x11")
                    wait_for_exit(process, terminal, 10)
                    self.assertEqual((root / "recovered.txt").read_bytes(), b"edit-original")
                finally:
                    self.close(process, terminal)

    def test_deleted_file_requires_explicit_recreation_to_save_at_original_path(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-conflict-deleted-") as directory:
            source = Path(directory) / "source.txt"
            source.write_text("original", encoding="utf-8")
            process, terminal = self.launch(source, source.parent)
            try:
                _, shown = self.read_until(process, terminal, b"source.txt", 60)
                self.assertTrue(shown, "editor did not open source file")
                os.write(terminal, b"-nana")
                _, shown = self.read_until(process, terminal, b"[+]", 5)
                self.assertTrue(shown, "edit was not reflected in the editor")
                source.unlink()
                os.write(terminal, b"\x13")
                _, shown = self.read_until(process, terminal, b"File", 5)
                self.assertTrue(shown, "deleted-file choices were not shown")
                os.write(terminal, b"r\x11")
                wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(source.read_text(encoding="utf-8"), "-nanaoriginal")
            finally:
                self.close(process, terminal)

    def test_open_move_insert_delete_save_and_reopen(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-acceptance-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("alpha\nbeta\n", encoding="utf-8")
            process, terminal = self.launch(path)
            try:
                screen, shown = self.read_until(process, terminal, b"alpha", 60)
                self.assertTrue(shown, "file was not rendered: " + screen.decode(errors="replace"))
                os.write(terminal, b"\x1b[F\x7f!\r\x13\x11")
                wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_text(encoding="utf-8"), "alph!\n\nbeta\n")
            finally:
                self.close(process, terminal)

            process, terminal = self.launch(path)
            try:
                screen, shown = self.read_until(process, terminal, b"alph!", 20)
                self.assertTrue(shown, "saved content was not rendered: " + screen.decode(errors="replace"))
                os.write(terminal, b"\x11")
                wait_for_exit(process, terminal, 10)
                self.assertEqual(process.returncode, 0)
            finally:
                self.close(process, terminal)

    @staticmethod
    def launch(
        path: Path, cwd: Path = ROOT, args: tuple[str, ...] = ()
    ) -> tuple[subprocess.Popen[bytes], int]:
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
        env = os.environ | {
            "TERM": "xterm-256color",
            "LC_ALL": "C.UTF-8",
            "XDG_CONFIG_HOME": str(path.parent / ".xdg-config"),
        }
        proc = subprocess.Popen(
            ["cargo", "run", "--quiet", "--locked", "--manifest-path", str(ROOT / "Cargo.toml"), "--", *args, str(path)],
            cwd=cwd, env=env, stdin=slave, stdout=slave, stderr=slave,
            close_fds=True, start_new_session=True,
        )
        os.close(slave)
        return proc, master

    @staticmethod
    def launch_with_stdin(
        path: Path | None, data: bytes, cwd: Path
    ) -> tuple[subprocess.Popen[bytes], int]:
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
        env = os.environ | {
            "TERM": "xterm-256color",
            "LC_ALL": "C.UTF-8",
            "XDG_CONFIG_HOME": str(Path(cwd) / ".xdg-config"),
        }
        args = ["cargo", "run", "--quiet", "--locked", "--manifest-path", str(ROOT / "Cargo.toml")]
        if path is not None:
            args.extend(["--", str(path)])
        proc = subprocess.Popen(
            args, cwd=cwd, env=env, stdin=subprocess.PIPE, stdout=slave, stderr=slave,
            close_fds=True, start_new_session=True,
            preexec_fn=lambda: fcntl.ioctl(1, termios.TIOCSCTTY, 0),
        )
        os.close(slave)
        assert proc.stdin is not None
        proc.stdin.write(data)
        proc.stdin.close()
        return proc, master

    @staticmethod
    def launch_untitled(cwd: Path) -> tuple[subprocess.Popen[bytes], int]:
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
        env = os.environ | {
            "TERM": "xterm-256color",
            "LC_ALL": "C.UTF-8",
            "XDG_CONFIG_HOME": str(cwd / ".xdg-config"),
        }
        proc = subprocess.Popen(
            ["cargo", "run", "--quiet", "--locked", "--manifest-path", str(ROOT / "Cargo.toml")],
            cwd=cwd,
            env=env,
            stdin=slave,
            stdout=slave,
            stderr=slave,
            close_fds=True,
            start_new_session=True,
        )
        os.close(slave)
        return proc, master

    @staticmethod
    def read_until(proc: subprocess.Popen[bytes], fd: int, needle: bytes, timeout: float) -> tuple[bytes, bool]:
        data = bytearray()
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline and proc.poll() is None:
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
    def close(proc: subprocess.Popen[bytes], fd: int) -> None:
        if proc.poll() is None:
            try:
                os.write(fd, b"\x11")
                wait_for_exit(proc, fd, 2)
            except (OSError, subprocess.TimeoutExpired):
                proc.kill()
                wait_for_exit(proc, fd, 2)
        os.close(fd)

    @staticmethod
    def signal_and_wait(
        proc: subprocess.Popen[bytes], fd: int, received_signal: signal.Signals
    ) -> None:
        os.killpg(proc.pid, received_signal)
        wait_for_exit(proc, fd, 20)
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            try:
                os.killpg(proc.pid, 0)
            except ProcessLookupError:
                break
            ready, _, _ = select.select([fd], [], [], 0.05)
            if ready:
                try:
                    os.read(fd, 4096)
                except OSError:
                    pass
        else:
            raise AssertionError(f"process group {proc.pid} did not exit after {received_signal.name}")


if __name__ == "__main__":
    unittest.main()
