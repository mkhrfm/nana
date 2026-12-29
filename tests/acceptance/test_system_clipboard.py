from __future__ import annotations

import base64
import fcntl
import os
import pty
import struct
import subprocess
import sys
import tempfile
import termios
import time
import unittest
from pathlib import Path
from unittest.mock import patch

from tests.acceptance import test_selection_clipboard as terminal_helpers
from tests.acceptance import test_mouse_selection as mouse_acceptance
from tests.acceptance.test_selection_clipboard import wait_for_exit


INTERNAL = '[keybindings.editor]\ncopy = ["ctrl+c"]\ncut = ["ctrl+x"]\npaste = ["ctrl+v"]\n'


def command(name: str) -> bytes:
    return b"\x12" + name.encode() + b"\r"


def paste(text: bytes) -> bytes:
    return b"\x1b[200~" + text + b"\x1b[201~"


class SystemClipboardAcceptance(unittest.TestCase):
    def edit(
        self,
        initial: bytes,
        keys: bytes,
        expected: bytes,
        config: str | None = INTERNAL,
    ) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-system-clipboard-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_bytes(initial)
            process, terminal = terminal_helpers.SelectionClipboardAcceptance.launch(
                path, config
            )
            try:
                screen, shown = terminal_helpers.SelectionClipboardAcceptance.read_until(process, terminal, initial.split()[0].decode("utf-8")[0].encode("utf-8"), 60)
                self.assertTrue(shown, repr(screen))
                os.write(terminal, keys + b"\x13\x11")
                wait_for_exit(process, terminal, 20)
                self.assertEqual(process.returncode, 0)
                self.assertEqual(path.read_bytes(), expected)
            finally:
                terminal_helpers.SelectionClipboardAcceptance.close(process, terminal)

    def test_terminal_paste_preserves_text_without_indenting_or_executing_keys(self) -> None:
        text = "日本語🙂\r\n  two\n".encode() + b"\x13\x11"
        self.edit(b"  original\n", b"\x1b[F" + paste(text), b"  original" + text + b"\n")

    def test_command_paste_does_not_execute_multiline_commands(self) -> None:
        self.edit(b"original\n", b"\x12" + paste(b"insert-text bad\n") + b"\x1b[27u", b"original\n")
        self.edit(b"original\n", b"\x12" + paste(b"insert-text 'ok'") + b"\r", b"okoriginal\n")

    def test_failed_cut_preserves_selection_and_internal_clipboard(self) -> None:
        # Keep the macOS RTF refusal and isolate Linux from the desktop.
        with patch.dict(os.environ, {"WAYLAND_DISPLAY": "", "DISPLAY": ""}):
            self.check_failed_cut()

    @patch.dict(os.environ, SSH_TTY="/dev/pts/1", DISPLAY=":0", WAYLAND_DISPLAY="wayland-0")
    def test_ssh_rejects_explicit_cut_and_defaults_to_internal(self) -> None:
        self.check_failed_cut(config=None, initial=b"alpha text\n")

    def check_failed_cut(self, config: str | None = INTERNAL, initial: bytes = b"{\\rtf text\n") -> None:
        select = b"\x1b[1;2C" * 5
        self.edit(initial, select + command("clipboard-cut") + b"\x03\x1b[F\x16", initial[:-1] + initial[:5] + b"\n", config)

    @patch.dict(os.environ, SSH_TTY="/dev/pts/1")
    def test_osc52_ssh_copy_and_internal_paste(self) -> None:
        enabled = "[settings.common]\nosc52 = true\n"
        helper = terminal_helpers.SelectionClipboardAcceptance
        text = "あ🙂".encode()
        frame = b"\x1b]52;c;" + base64.b64encode(text) + b"\x07"
        for config, key, send in [
            (enabled, b"\x03", True),
            (enabled, b"\x18", True),
            ("", b"\x03", False),
            (enabled + INTERNAL, b"\x18", False),
        ]:
            with self.subTest(config=config, key=key), tempfile.TemporaryDirectory() as directory:
                path = Path(directory) / "sample.txt"
                path.write_bytes(text + b"tail\n")
                process, terminal = helper.launch(path, config)
                try:
                    _, shown = helper.read_until(process, terminal, b"tail", 60)
                    self.assertTrue(shown)
                    os.write(terminal, b"\x1b[1;2C" * 2 + key + b"\x1b[F\x16")
                    screen, shown = helper.read_until(process, terminal, text, 5)
                    self.assertTrue(shown, repr(screen))
                    self.assertEqual(screen.count(b"\x1b]52;"), int(send))
                    if send:
                        self.assertIn(frame, screen)
                    os.write(terminal, b"\x13\x11")
                    wait_for_exit(process, terminal, 10)
                    self.assertEqual(process.returncode, 0)
                    prefix = text if key == b"\x03" else b""
                    self.assertEqual(path.read_bytes(), prefix + b"tail" + text + b"\n")
                finally:
                    helper.close(process, terminal)

    @patch.dict(os.environ, SSH_TTY="/dev/pts/1")
    def test_osc52_large_line_cut_keeps_text_and_previous_copy(self) -> None:
        initial = b"A" + b"b" * 65538 + b"\n"
        self.edit(initial, b"\x1b[1;2C\x03\x06\x0b\x16",
                  initial[:2] + b"A" + initial[2:], "[settings.common]\nosc52 = true\n")

    @patch.dict(os.environ, SSH_TTY="/dev/pts/1")
    def test_osc52_redirected_output_refuses_cut(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            path = root / "sample.txt"
            path.write_bytes(b"alpha\n")
            config = root / "config.toml"
            config.write_text("[settings.common]\nosc52 = true\n", encoding="utf-8")
            output = root / "output"
            master, slave = pty.openpty()
            try:
                fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
                with output.open("wb") as stream, subprocess.Popen(
                    ["cargo", "run", "--quiet", "--locked", "--", "--config", config, path],
                    cwd=terminal_helpers.ROOT, stdin=slave, stdout=stream,
                    stderr=slave, start_new_session=True,
                    # With no controlling tty and redirected stdout, Crossterm
                    # uses tput to determine the terminal size.
                    env=os.environ | {"TERM": "xterm-256color"},
                ) as process:
                    try:
                        deadline = time.monotonic() + 60
                        while b"alpha" not in terminal_helpers.plain_terminal_text(output.read_bytes()):
                            self.assertIsNone(process.poll())
                            self.assertLess(time.monotonic(), deadline)
                            time.sleep(0.05)
                        os.write(master, b"\x1b[1;2C\x18\x1b[FZ\x13\x11")
                        self.assertEqual(process.wait(timeout=10), 0)
                        self.assertNotIn(b"\x1b]52;", output.read_bytes())
                        self.assertEqual(path.read_bytes(), b"alphaZ\n")
                    finally:
                        if process.poll() is None:
                            process.kill()
            finally:
                os.close(master)
                os.close(slave)

    @unittest.skipUnless(sys.platform == "darwin", "real macOS pasteboard required")
    def test_real_macos_clipboard_roundtrip_and_cut(self) -> None:
        if any(name in os.environ for name in ("SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY")):
            self.fail("macOS clipboard acceptance requires a local session")
        # Preserve all pasteboard types, not just its plain-text representation.
        backup = subprocess.Popen(["/usr/bin/swift", "-e", '''
import AppKit
let p = NSPasteboard.general
let saved = (p.pasteboardItems ?? []).map { item -> NSPasteboardItem in
    let result = NSPasteboardItem()
    for type in item.types { if let data = item.data(forType: type) { result.setData(data, forType: type) } }
    return result
}
print("ready"); fflush(stdout)
_ = readLine()
p.clearContents(); p.writeObjects(saved)
'''], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            self.assertEqual(backup.stdout.readline().strip(), b"ready")
            env = os.environ | {"LC_ALL": "en_US.UTF-8"}
            text = "日本語🙂\r\nsecond\n".encode()
            subprocess.run(["/usr/bin/pbcopy"], input=text, env=env, check=True, timeout=5)
            self.edit(b"original\n", b"\x16", text + b"original\n", config=None)
            self.edit(b"alpha\n", b"\x1b[1;2C\x03", b"alpha\n", config="[settings.common]\nosc52 = true\n")
            self.assertEqual(subprocess.check_output(["/usr/bin/pbpaste"], env=env, timeout=5), b"a")
            subprocess.run(["/usr/bin/pbcopy"], input=text, env=env, check=True, timeout=5)
            self.edit(b"original\n", command("clipboard-paste"), text + b"original\n")
            self.edit(b"alpha\n", b"\x1b[1;2C" * 2 + command("clipboard-paste"), text + b"pha\n")
            unicode_text = "日本🙂".encode()
            self.edit(
                unicode_text + b"\n",
                b"\x1b[1;2C" * 3 + b"\x03",
                unicode_text + b"\n",
                config=None,
            )
            self.assertEqual(subprocess.check_output(["/usr/bin/pbpaste"], env=env, timeout=5), unicode_text)
            self.edit(
                b"alpha\n",
                b"\x12file-start\x1b[1;2D\x03\r",
                b"alpha\n",
                config=None,
            )
            self.assertEqual(subprocess.check_output(["/usr/bin/pbpaste"], env=env, timeout=5), b"t")
            self.edit(
                b"alpha\n",
                b"\x07alpha\x1b[1;2D\x03\r",
                b"alpha\n",
                config=None,
            )
            self.assertEqual(subprocess.check_output(["/usr/bin/pbpaste"], env=env, timeout=5), b"a")
            self.edit(unicode_text + b"\n", b"\x1b[1;2C" * 3 + command("clipboard-copy"), unicode_text + b"\n")
            self.assertEqual(subprocess.check_output(["/usr/bin/pbpaste"], env=env, timeout=5), unicode_text)
            self.edit(b"alpha\n", b"\x1b[1;2C" * 2 + command("clipboard-copy"), b"alpha\n")
            self.assertEqual(subprocess.check_output(["/usr/bin/pbpaste"], env=env, timeout=5), b"al")
            self.edit(b"alpha\n", b"\x1b[1;2C" * 2 + b"\x18", b"pha\n", config=None)
            self.assertEqual(subprocess.check_output(["/usr/bin/pbpaste"], env=env, timeout=5), b"al")
            self.edit(b"alpha beta\n", b"\x1b[1;2C" * 2 + b"\x0b", b"al\n", config=None)
            self.assertEqual(
                subprocess.check_output(["/usr/bin/pbpaste"], env=env, timeout=5),
                b"pha beta",
            )
            self.edit(b"alpha\n", b"\x1b[1;2C" * 2 + command("clipboard-cut"), b"pha\n")
            self.assertEqual(subprocess.check_output(["/usr/bin/pbpaste"], env=env, timeout=5), b"al")
            subprocess.run(["/usr/bin/pbcopy"], input=b"", env=env, check=True, timeout=5)
            self.edit(b"alpha\n", b"\x1b[1;2C" * 2 + command("clipboard-paste"), b"alpha\n")
            with tempfile.TemporaryDirectory(prefix="nana-system-multicut-") as directory:
                path = Path(directory) / "sample.txt"
                path.write_text("alpha tail\nbeta tail\n", encoding="utf-8")
                process, terminal = terminal_helpers.SelectionClipboardAcceptance.launch(
                    path, None
                )
                screen = mouse_acceptance.TerminalScreen(30, 100)
                try:
                    self.assertTrue(
                        mouse_acceptance.status.StatusBarAcceptance.read_until(
                            process,
                            terminal,
                            screen,
                            lambda: "sample.txt" in screen.line(29),
                            60,
                        )
                    )
                    self.assertTrue(
                        mouse_acceptance.status.StatusBarAcceptance.disable_line_numbers(
                            process, terminal, screen
                        )
                    )
                    os.write(
                        terminal,
                        b"\x1b[C" * 6
                        + mouse_acceptance.mouse(8, 2, 2)
                        + mouse_acceptance.mouse(8, 2, 2, release=True),
                    )
                    time.sleep(0.05)
                    os.write(terminal, b"\x0b\x13\x11")
                    wait_for_exit(process, terminal, 20)
                    self.assertEqual(process.returncode, 0)
                    self.assertEqual(path.read_bytes(), b"alpha \nb\n")
                    self.assertEqual(
                        subprocess.check_output(
                            ["/usr/bin/pbpaste"], env=env, timeout=5
                        ),
                        b"tail\neta tail",
                    )
                finally:
                    terminal_helpers.SelectionClipboardAcceptance.close(process, terminal)
        finally:
            backup.communicate(b"restore\n", timeout=60)
            self.assertEqual(backup.returncode, 0)
