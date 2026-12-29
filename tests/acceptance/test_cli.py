from __future__ import annotations

import subprocess
import fcntl
import os
import pty
import resource
import select
import struct
import tempfile
import termios
import time
import tomllib
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class CliAcceptance(unittest.TestCase):
    def test_select_rejects_invalid_missing_duplicate_and_outside_ranges(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-select-cli-") as directory:
            path = Path(directory) / "sample.txt"
            path.write_text("abc\n", encoding="utf-8")
            for args in [
                ["--select"], ["--select", "1"],
                ["--select", "0", str(path)],
                ["--select", "1", "--select", "1", str(path)],
                ["--select", "3", str(path)],
                ["--select", "1:9..1:end", str(path)],
            ]:
                with self.subTest(args=args):
                    result = subprocess.run(["cargo", "run", "--quiet", "--locked", "--", "--no-config", *args], cwd=ROOT, capture_output=True, check=False, timeout=60)
                    self.assertEqual(result.returncode, 2, result.stderr)
                    self.assertIn(b"nana:", result.stderr)
                    self.assertNotIn(b"\x1b[?1049h", result.stdout)
            self.assertEqual(path.read_text(), "abc\n")

    def test_init_config_creates_a_valid_settings_template_and_agent_instructions(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-init-config-") as directory:
            env = os.environ | {"XDG_CONFIG_HOME": directory}
            created = subprocess.run(
                [str(ROOT / "target/debug/nana"), "--init-config"],
                cwd=ROOT,
                env=env,
                capture_output=True,
                check=False,
                timeout=5,
                umask=0o022,
            )
            config = Path(directory) / "nana" / "config.toml"
            instructions = config.with_name("AGENTS.md")
            self.assertEqual(created.returncode, 0, created.stderr.decode(errors="replace"))
            self.assertEqual(created.stdout, f"Created {config}\nCreated {instructions}\n".encode())
            self.assertIn(b"[settings.common]", config.read_bytes())
            self.assertIn(b"[theme]", config.read_bytes())
            self.assertEqual(config.stat().st_mode & 0o777, 0o644)
            self.assertIn(b"nana --config-reference", instructions.read_bytes())
            self.assertIn(
                b"nana --check-config --config ./config.toml", instructions.read_bytes()
            )
            self.assertCountEqual(config.parent.iterdir(), [config, instructions])
            checked = subprocess.run(
                [str(ROOT / "target/debug/nana"), "--check-config", "--config", "./config.toml"],
                cwd=config.parent,
                env=env,
                capture_output=True,
                check=False,
                timeout=5,
            )
            self.assertEqual(checked.returncode, 0, checked.stderr.decode(errors="replace"))
            self.assertIn(b"Status: valid", checked.stdout)

    def test_init_config_only_creates_missing_files(self) -> None:
        for existing in ("config.toml", "AGENTS.md"):
            with self.subTest(existing=existing), tempfile.TemporaryDirectory() as directory:
                env = os.environ | {"XDG_CONFIG_HOME": "", "HOME": directory}
                config_dir = Path(directory) / ".config" / "nana"
                config_dir.mkdir(parents=True)
                files = [config_dir / "config.toml", config_dir / "AGENTS.md"]
                # The original may even need repair. Initialization preserves it verbatim.
                original = b"custom content\r\n\r\n"
                (config_dir / existing).write_bytes(original)
                args = [str(ROOT / "target/debug/nana"), "--init-config"]
                first = subprocess.run(args, env=env, capture_output=True, timeout=5)
                self.assertEqual(first.returncode, 0, first.stderr)
                self.assertEqual(first.stderr, b"")
                self.assertEqual(
                    first.stdout,
                    "".join(
                        f"{'Kept' if path.name == existing else 'Created'} {path}\n"
                        for path in files
                    ).encode(),
                )
                self.assertEqual((config_dir / existing).read_bytes(), original)
                self.assertTrue(all(path.is_file() for path in files))
                contents = [path.read_bytes() for path in files]

                repeated = subprocess.run(args, env=env, capture_output=True, timeout=5)
                self.assertEqual(repeated.returncode, 0, repeated.stderr)
                self.assertEqual(repeated.stderr, b"")
                self.assertEqual(
                    repeated.stdout, "".join(f"Kept {path}\n" for path in files).encode()
                )
                self.assertEqual([path.read_bytes() for path in files], contents)
                self.assertCountEqual(config_dir.iterdir(), files)

    def test_concurrent_initialization_creates_each_file_once(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            env = os.environ | {"XDG_CONFIG_HOME": directory}
            args = [str(ROOT / "target/debug/nana"), "--init-config"]
            with ThreadPoolExecutor(max_workers=2) as executor:
                initializations = [
                    executor.submit(subprocess.run, args, env=env, capture_output=True, timeout=5)
                    for _ in range(2)
                ]
                results = [initialization.result() for initialization in initializations]

            for result in results:
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stderr, b"")
            config_dir = Path(directory) / "nana"
            files = [config_dir / "config.toml", config_dir / "AGENTS.md"]
            self.assertCountEqual(config_dir.iterdir(), files)
            self.assertCountEqual(
                [line for result in results for line in result.stdout.decode().splitlines()],
                [f"{verb} {path}" for verb in ("Created", "Kept") for path in files],
            )

    def test_init_config_reports_a_blocking_directory_and_can_retry(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            env = os.environ | {"XDG_CONFIG_HOME": directory}
            config = Path(directory) / "nana" / "config.toml"
            instructions = config.with_name("AGENTS.md")
            instructions.mkdir(parents=True)
            args = [str(ROOT / "target/debug/nana"), "--init-config"]
            blocked = subprocess.run(args, env=env, capture_output=True, timeout=5)
            self.assertEqual(blocked.returncode, 2)
            self.assertEqual(blocked.stdout, f"Created {config}\n".encode())
            self.assertEqual(
                blocked.stderr, f"nana: {instructions}: expected a regular file\n".encode()
            )
            self.assertTrue(instructions.is_dir())
            original = config.read_bytes()

            instructions.rmdir()
            retried = subprocess.run(args, env=env, capture_output=True, timeout=5)
            self.assertEqual(retried.returncode, 0, retried.stderr)
            self.assertEqual(retried.stdout, f"Kept {config}\nCreated {instructions}\n".encode())
            self.assertEqual(config.read_bytes(), original)
            self.assertTrue(instructions.is_file())

    def test_init_config_preserves_symlinks_and_rejects_a_dangling_one(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            env = os.environ | {"XDG_CONFIG_HOME": directory}
            config = Path(directory) / "nana" / "config.toml"
            config.parent.mkdir()
            target = Path(directory) / "managed.toml"
            config.symlink_to(target)
            args = [str(ROOT / "target/debug/nana"), "--init-config"]
            blocked = subprocess.run(args, env=env, capture_output=True, timeout=5)
            self.assertEqual(blocked.returncode, 2)
            self.assertEqual(blocked.stdout, b"")
            self.assertIn(f"{config}: cannot resolve symbolic link".encode(), blocked.stderr)
            self.assertEqual(config.readlink(), target)
            self.assertFalse(target.exists())

            target.write_bytes(b"# Managed configuration\n")
            created = subprocess.run(args, env=env, capture_output=True, timeout=5)
            self.assertEqual(created.returncode, 0, created.stderr)
            self.assertIn(f"Kept {config}\n".encode(), created.stdout)
            self.assertEqual(config.readlink(), target)
            self.assertEqual(target.read_bytes(), b"# Managed configuration\n")

    def test_config_reference_is_available_without_a_valid_configuration(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            env = os.environ | {"XDG_CONFIG_HOME": directory}
            config_dir = Path(directory) / "nana"
            config = config_dir / "config.toml"
            args = [str(ROOT / "target/debug/nana"), "--config-reference"]
            expected = (ROOT / "docs/config-reference.md").read_bytes()

            missing = subprocess.run(args, env=env, capture_output=True, timeout=5)
            self.assertEqual(missing.returncode, 0, missing.stderr)
            self.assertEqual(missing.stdout, expected)
            self.assertEqual(missing.stderr, b"")
            self.assertFalse(config_dir.exists())

            config_dir.mkdir()
            config.write_bytes(b"[invalid\n")
            for extra in ([], ["--config", str(config)]):
                with self.subTest(extra=extra):
                    invalid = subprocess.run(
                        [*args, *extra], env=env, capture_output=True, timeout=5
                    )
                    self.assertEqual(invalid.returncode, 0, invalid.stderr)
                    self.assertEqual(invalid.stdout, expected)
                    self.assertEqual(invalid.stderr, b"")
                    self.assertEqual(config.read_bytes(), b"[invalid\n")
                    self.assertEqual(list(config_dir.iterdir()), [config])

    def test_config_reference_toml_examples_pass_check_config(self) -> None:
        examples = (ROOT / "docs/config-reference.md").read_bytes().split(b"```toml\n")[1:]
        self.assertTrue(examples)
        with tempfile.TemporaryDirectory() as directory:
            config = Path(directory) / "config.toml"
            args = [str(ROOT / "target/debug/nana"), "--check-config", "--config", str(config)]
            for block in examples:
                example, _, _ = block.partition(b"\n```")
                with self.subTest(example=example.decode()):
                    config.write_bytes(example + b"\n")
                    result = subprocess.run(args, capture_output=True, timeout=5)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertIn(b"Status: valid", result.stdout)

    def test_check_config_loads_selected_ui_and_syntax_themes(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-ui-theme-cli-") as directory:
            config_dir = Path(directory) / "nana"
            config_dir.mkdir()
            config = config_dir / "config.toml"
            config.write_text(
                '[theme]\nui = "nana-light"\nsyntax = "nana-light"\n', encoding="utf-8"
            )
            args = [str(ROOT / "target/debug/nana"), "--config", str(config), "--check-config"]
            valid = subprocess.run(args, cwd=ROOT, capture_output=True, check=False)
            self.assertEqual(valid.returncode, 0, valid.stderr.decode(errors="replace"))

            config.write_text('[theme]\nui = "custom"\n', encoding="utf-8")
            theme_dir = config_dir / "themes" / "ui"
            theme_dir.mkdir(parents=True)
            (theme_dir / "custom.toml").write_text(
                '[common]\nforeground = "#123456"\n', encoding="utf-8"
            )
            custom = subprocess.run(args, cwd=ROOT, capture_output=True, check=False)
            self.assertEqual(custom.returncode, 0, custom.stderr.decode(errors="replace"))

            config.write_text(
                '[theme]\nui = "nana-light"\nsyntax = "custom-syntax"\n', encoding="utf-8"
            )
            syntax_theme_dir = config_dir / "themes" / "syntax"
            syntax_theme_dir.mkdir(parents=True)
            (syntax_theme_dir / "custom-syntax.tmTheme").write_bytes(
                (ROOT / "assets/themes/syntax/nana-light.tmTheme").read_bytes()
            )
            custom_syntax = subprocess.run(args, cwd=ROOT, capture_output=True, check=False)
            self.assertEqual(
                custom_syntax.returncode, 0, custom_syntax.stderr.decode(errors="replace")
            )

            config.write_text('[theme]\nsyntax = "missing-syntax"\n', encoding="utf-8")
            missing_syntax = subprocess.run(args, cwd=ROOT, capture_output=True, check=False)
            self.assertEqual(missing_syntax.returncode, 2)
            self.assertIn(b"unknown syntax theme 'missing-syntax'", missing_syntax.stderr)

            config.write_text('[theme]\nui = "missing"\n', encoding="utf-8")
            missing = subprocess.run(args, cwd=ROOT, capture_output=True, check=False)
            self.assertEqual(missing.returncode, 2)
            self.assertIn(b"unknown UI theme 'missing'", missing.stderr)

            config.write_text('[theme]\nui = "custom"\n', encoding="utf-8")
            (theme_dir / "custom.toml").write_text(
                '[common]\nforeground = "not-a-color"\n', encoding="utf-8"
            )
            invalid = subprocess.run(args, cwd=ROOT, capture_output=True, check=False)
            self.assertEqual(invalid.returncode, 2)
            self.assertIn(b"#RRGGBB", invalid.stderr)

            config.write_text('[ui]\ntheme = "nana-light"\n', encoding="utf-8")
            legacy = subprocess.run(args, cwd=ROOT, capture_output=True, check=False)
            self.assertEqual(legacy.returncode, 2)
            self.assertIn(b"unknown top-level key 'ui'", legacy.stderr)

    def test_opening_directory_reports_a_friendly_error(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-open-directory-") as directory:
            result = subprocess.run(
                [str(ROOT / "target/debug/nana"), directory],
                cwd=ROOT,
                capture_output=True,
                check=False,
                timeout=5,
            )

            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(result.stdout, b"")
            self.assertEqual(
                result.stderr.decode().strip(),
                f"nana: cannot open '{directory}': only regular files can be edited",
            )
            self.assertNotIn(b"Error: Custom {", result.stderr)

    def test_opening_fifo_without_a_writer_reports_a_friendly_error(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-open-fifo-") as directory:
            fifo = Path(directory) / "pipe"
            os.mkfifo(fifo)
            link = Path(directory) / "link"
            link.symlink_to(fifo.name)

            for path in (fifo, link):
                with self.subTest(path=path):
                    result = subprocess.run(
                        [str(ROOT / "target/debug/nana"), "--no-config", str(path)],
                        cwd=ROOT,
                        stdin=subprocess.DEVNULL,
                        capture_output=True,
                        check=False,
                        timeout=5,
                    )

                    self.assertEqual(result.returncode, 1)
                    self.assertEqual(result.stdout, b"")
                    self.assertEqual(
                        result.stderr,
                        f"nana: cannot open '{path}': only regular files can be edited\n".encode(),
                    )

    def test_oversized_stdin_is_rejected_without_creating_a_file_or_reading_ahead(self) -> None:
        limit = 64 * 1024**2
        with tempfile.TemporaryDirectory(prefix="nana-stdin-limit-") as directory:
            target = Path(directory) / "new.txt"
            with tempfile.TemporaryFile(dir=directory) as source:
                source.truncate(limit + 4096)
                for args in ([], [str(target)]):
                    with self.subTest(args=args):
                        source.seek(0)
                        result = subprocess.run(
                            [str(ROOT / "target/debug/nana"), "--no-config", *args],
                            cwd=directory,
                            stdin=source,
                            capture_output=True,
                            check=False,
                            timeout=10,
                            # Fail any attempt to grow the scratch file past the limit.
                            preexec_fn=lambda: resource.setrlimit(resource.RLIMIT_FSIZE, (limit, limit)),
                        )

                        self.assertEqual(result.returncode, 1)
                        self.assertEqual(result.stdout, b"")
                        self.assertEqual(
                            result.stderr, b"nana: standard input exceeds the 64 MiB limit\n",
                        )
                        self.assertEqual(source.tell(), limit + 1)
                        self.assertFalse(target.exists())
                        self.assertEqual(list(Path(directory).iterdir()), [])

    def test_opening_directory_escapes_control_characters_in_path(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-open-directory-") as directory:
            path = Path(directory) / "日本語\x1b\x07\r\n\x7f\x9b"
            path.mkdir()
            result = subprocess.run(
                [str(ROOT / "target/debug/nana"), "--no-config", str(path)],
                cwd=ROOT,
                capture_output=True,
                check=False,
                timeout=5,
            )

            self.assertEqual(result.returncode, 1)
            self.assertEqual(result.stdout, b"")
            self.assertEqual(
                result.stderr,
                (
                    f"nana: cannot open '{directory}/日本語"
                    r"\u{1b}\u{7}\r\n\u{7f}\u{9b}': only regular files can be edited"
                    "\n"
                ).encode(),
            )

    def test_invalid_option_and_language_mode_escape_control_characters(self) -> None:
        value = "日本語\x1b\x07\r\n"
        escaped = r"日本語\u{1b}\u{7}\r\n"
        for args, expected in (
            ([f"--{value}"], f"nana: unknown option: --{escaped}\nTry 'nana --help' for usage.\n"),
            (["--language-mode", value], f"nana: unknown language mode '{escaped}'\n"),
        ):
            with self.subTest(args=args):
                result = subprocess.run(
                    [str(ROOT / "target/debug/nana"), *args],
                    cwd=ROOT,
                    capture_output=True,
                    check=False,
                    timeout=5,
                )

                self.assertEqual(result.returncode, 2)
                self.assertEqual(result.stdout, b"")
                self.assertEqual(result.stderr, expected.encode())

    def test_config_commands_escape_control_characters_in_paths(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-config-cli-") as directory:
            config_home = Path(directory) / "設定\x1b\x07\r\n"
            config = config_home / "nana" / "config.toml"
            escaped_dir = f"{directory}/" + r"設定\u{1b}\u{7}\r\n/nana"
            escaped = f"{escaped_dir}/config.toml"
            env = os.environ | {"XDG_CONFIG_HOME": str(config_home)}
            for option, expected in (
                ("--init-config", f"Created {escaped}\nCreated {escaped_dir}/AGENTS.md\n"),
                ("--init-config", f"Kept {escaped}\nKept {escaped_dir}/AGENTS.md\n"),
                ("--check-config", f"Configuration: {escaped}\nSource: auto-discovery\nStatus: valid\n"),
            ):
                with self.subTest(option=option):
                    result = subprocess.run(
                        [str(ROOT / "target/debug/nana"), option],
                        cwd=ROOT,
                        env=env,
                        capture_output=True,
                        check=False,
                        timeout=5,
                    )

                    self.assertEqual(result.returncode, 0)
                    self.assertEqual(result.stdout, expected.encode())
                    self.assertEqual(result.stderr, b"")
                    self.assertTrue(config.is_file())

    def test_config_errors_escape_control_characters_in_path_and_setting(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-config-cli-") as directory:
            config = Path(directory) / "設定\x1b\x07\r\n.toml"
            config.write_text(
                '[theme]\nui = "日本語\\u001b\\u0007\\r\\n"\n', encoding="utf-8"
            )
            escaped = f"{directory}/" + r"設定\u{1b}\u{7}\r\n.toml"
            expected = f"{escaped}: invalid UI theme name '" + r"日本語\u{1b}\u{7}\r\n"
            for command in ([], ["--check-config"]):
                with self.subTest(command=command):
                    result = subprocess.run(
                        [str(ROOT / "target/debug/nana"), "--config", str(config), *command],
                        cwd=ROOT,
                        capture_output=True,
                        check=False,
                        timeout=5,
                    )

                    self.assertEqual(result.returncode, 2)
                    self.assertEqual(result.stdout, b"")
                    self.assertEqual(result.stderr, f"nana: {expected}'\n".encode())

    def test_explicit_config_errors_before_terminal_start_and_help_skips_config(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-config-cli-") as directory:
            config = Path(directory) / "config.toml"
            missing = subprocess.run(
                [str(ROOT / "target/debug/nana"), "--config", str(config)],
                cwd=ROOT,
                capture_output=True,
                check=False,
            )
            self.assertEqual(missing.returncode, 2)
            self.assertEqual(missing.stdout, b"")
            self.assertIn(str(config).encode(), missing.stderr)

            config.write_text(
                '[keybindings.editor]\nsave = ["ctrl+not-a-key"]\n', encoding="utf-8"
            )
            invalid = subprocess.run(
                [str(ROOT / "target/debug/nana"), "--config", str(config)],
                cwd=ROOT,
                capture_output=True,
                check=False,
            )
            self.assertEqual(invalid.returncode, 2)
            self.assertEqual(invalid.stdout, b"")
            self.assertIn(str(config).encode(), invalid.stderr)
            self.assertIn(b"invalid key", invalid.stderr)

            config.write_text(
                "[settings.rust]\nsearch-mode = 'regex'\n", encoding="utf-8"
            )
            invalid_settings = subprocess.run(
                [str(ROOT / "target/debug/nana"), "--config", str(config), "--check-config"],
                cwd=ROOT,
                capture_output=True,
                check=False,
            )
            self.assertEqual(invalid_settings.returncode, 2)
            self.assertEqual(invalid_settings.stdout, b"")
            self.assertIn(str(config).encode(), invalid_settings.stderr)
            self.assertIn(b"only supported in [settings.common]", invalid_settings.stderr)

            help_result = subprocess.run(
                [str(ROOT / "target/debug/nana"), "--config", str(config), "--help"],
                cwd=ROOT,
                capture_output=True,
                check=False,
            )
            self.assertEqual(help_result.returncode, 0)
            self.assertIn(b"Usage: nana", help_result.stdout)
            self.assertEqual(help_result.stderr, b"")

    def test_version_options_print_to_stdout_and_exit_successfully(self) -> None:
        with (ROOT / "Cargo.toml").open("rb") as manifest:
            version = tomllib.load(manifest)["package"]["version"]
        for option in ("--version", "-V"):
            with self.subTest(option=option):
                result = subprocess.run(
                    [str(ROOT / "target/debug/nana"), option],
                    cwd=ROOT,
                    capture_output=True,
                    check=False,
                )

                self.assertEqual(result.returncode, 0)
                self.assertEqual(result.stdout.decode(), f"nana {version}\n")
                self.assertEqual(result.stderr, b"")

    def test_help_options_print_usage_to_stdout_and_exit_successfully(self) -> None:
        for option in ("--help", "-h"):
            with self.subTest(option=option):
                result = subprocess.run(
                    [str(ROOT / "target/debug/nana"), option],
                    cwd=ROOT,
                    capture_output=True,
                    check=False,
                )

                output = result.stdout.decode()
                self.assertEqual(result.returncode, 0)
                self.assertIn("\n\nUsage: nana [OPTIONS] [FILE]\n\n", output)
                self.assertIn("import up to 64 MiB", output)
                self.assertIn("-h, --help", output)
                self.assertIn("-V, --version", output)
                self.assertIn("--license", output)
                self.assertIn("--config PATH", output)
                self.assertIn("--config-reference", output)
                self.assertIn("--third-party-notices", output)
                self.assertIn("--read-only", output)
                self.assertIn("--language-mode NAME", output)
                self.assertEqual(result.stderr, b"")

    def test_language_mode_option_requires_one_supported_name(self) -> None:
        executable = str(ROOT / "target/debug/nana")
        for args, expected in (
            (("--language-mode",), b"--language-mode requires a language mode name"),
            (("--language-mode", "unknown"), b"unknown language mode 'unknown'"),
            (("--language-mode", "rust", "--language-mode", "python"), b"may only be specified once"),
        ):
            with self.subTest(args=args):
                result = subprocess.run(
                    [executable, *args], cwd=ROOT, capture_output=True, check=False
                )
                self.assertEqual(result.returncode, 2)
                self.assertEqual(result.stdout, b"")
                self.assertIn(expected, result.stderr)

    def test_license_option_prints_mit_license_and_exits_successfully(self) -> None:
        result = subprocess.run(
            [str(ROOT / "target/debug/nana"), "--license"],
            cwd=ROOT,
            capture_output=True,
            check=False,
        )

        self.assertEqual(result.returncode, 0)
        self.assertIn(b"MIT License", result.stdout)
        self.assertIn(b"Permission is hereby granted", result.stdout)
        self.assertEqual(result.stderr, b"")

    def test_third_party_notices_option_prints_notices_and_exits_successfully(self) -> None:
        result = subprocess.run(
            [str(ROOT / "target/debug/nana"), "--third-party-notices"],
            cwd=ROOT,
            capture_output=True,
            check=False,
        )

        self.assertEqual(result.returncode, 0)
        self.assertIn(b"Third-party notices for Nana", result.stdout)
        self.assertIn(b"Bundled syntax definitions", result.stdout)
        self.assertIn(b"tmichel/sublime-terraform", result.stdout)
        self.assertIn(b"assets/syntaxes/HCL-LICENSE.txt", result.stdout)
        self.assertEqual(result.stderr, b"")

    def test_unknown_options_report_to_stderr_and_exit_unsuccessfully(self) -> None:
        for arguments in (("--unknown",), ("sample.txt", "--unknown")):
            with self.subTest(arguments=arguments):
                result = subprocess.run(
                    [str(ROOT / "target/debug/nana"), *arguments],
                    cwd=ROOT,
                    capture_output=True,
                    check=False,
                    timeout=5,
                )

                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(result.stdout, b"")
                self.assertIn(b"nana: unknown option: --unknown", result.stderr)
                self.assertIn(b"nana --help", result.stderr)

    def test_read_only_option_is_accepted_before_and_after_file(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nana-read-only-cli-") as directory:
            path = Path(directory) / "source.txt"
            path.write_text("original", encoding="utf-8")
            for arguments in (("--read-only", str(path)), (str(path), "--read-only")):
                with self.subTest(arguments=arguments):
                    master, slave = pty.openpty()
                    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
                    try:
                        proc = subprocess.Popen(
                            [str(ROOT / "target/debug/nana"), *arguments],
                            cwd=ROOT,
                            stdin=slave,
                            stdout=slave,
                            stderr=slave,
                            start_new_session=True,
                        )
                        os.close(slave)
                        deadline = time.monotonic() + 5
                        output = bytearray()
                        while time.monotonic() < deadline and proc.poll() is None:
                            ready, _, _ = select.select([master], [], [], 0.1)
                            if ready:
                                output.extend(os.read(master, 4096))
                                if b"[RO]" in output:
                                    break
                        self.assertIn(b"[RO]", output)
                        os.write(master, b"!\x13")
                        deadline = time.monotonic() + 5
                        while time.monotonic() < deadline and proc.poll() is None:
                            ready, _, _ = select.select([master], [], [], 0.1)
                            if ready:
                                output.extend(os.read(master, 4096))
                                if b"read-only mode" in output:
                                    break
                        self.assertIn(b"read-only mode", output)
                        os.write(master, b"\x11n")
                        proc.wait(timeout=5)
                        self.assertEqual(proc.returncode, 0)
                        self.assertEqual(path.read_text(encoding="utf-8"), "original")
                    finally:
                        if proc.poll() is None:
                            proc.kill()
                            proc.wait()
                        os.close(master)


if __name__ == "__main__":
    unittest.main()
