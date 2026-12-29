import json
import os
import plistlib
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


class ThemeCli(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.base = Path(temporary.name)
        self.config = self.base / "other/config.toml"
        self.config.parent.mkdir()
        self.config.write_text("")

    def cli(self, *args, code=0):
        result = subprocess.run(
            [ROOT / "target/debug/nana", *args], cwd=self.base,
            env={**os.environ, "XDG_CONFIG_HOME": str(self.base)},
            capture_output=True, timeout=5,
        )
        self.assertEqual(result.returncode, code, (args, result.stderr))
        return result

    def test_export_check_select_and_override(self):
        self.cli("--init-config")
        instructions = (self.base / "nana/AGENTS.md").read_text()
        for flag in ("--inspect-syntax", "--list-themes", "--export-theme", "--theme-reference", "--check-theme"):
            self.assertIn(flag, instructions)
        (self.base / "nana/config.toml").write_text("[broken")
        for kind, ext in (("ui", "toml"), ("syntax", "tmTheme")):
            directory = self.config.parent / "themes" / kind
            directory.mkdir(parents=True)
            self.assertEqual(self.cli("--theme-reference", kind).stdout,
                             (ROOT / f"docs/{kind}-themes.md").read_bytes())
            for name in ("nana-dark", "nana-light"):
                path = directory / f"{name}.{ext}"
                original = self.cli("--export-theme", kind, name).stdout
                self.assertEqual(original, (ROOT / "assets/themes" / kind / path.name).read_bytes())
                path.write_bytes(original)
                check = self.cli("--check-theme", kind, path)
                self.assertIn(b"Status: valid", check.stdout)
                self.assertFalse(check.stderr)
                if name == "nana-dark":
                    path.write_bytes(original + b"\n")
                    self.assertEqual(self.cli("--export-theme", kind, name).stdout, original)
                else:
                    path.rename(directory / f"custom.{ext}")
                    (directory / f"custom.{ext}").write_bytes(original.replace(b"nana-light", b"custom"))
        self.config.write_text('[theme]\nui = "custom"\nsyntax = "nana-dark"\n')
        def snapshot():
            return {p: p.read_bytes() for p in self.base.rglob("*") if p.is_file()}
        before = snapshot()
        listing = self.cli("--list-themes", "--config", self.config).stdout.decode()
        self.assertIn(f"* custom  {self.config.parent}/themes/ui/custom.toml", listing)
        self.assertIn(f"* nana-dark  {self.config.parent}/themes/syntax/nana-dark.tmTheme (overrides bundled)", listing)
        self.assertEqual(listing.count("nana-light  bundled"), 2)
        self.cli("--check-config", "--config", self.config)
        self.cli("--check-theme", "syntax", self.config.parent / "themes/syntax/custom.tmTheme")
        self.assertEqual(snapshot(), before)

    def test_invalid_inputs_and_ignored_rules(self):
        for args in [
            ["--theme-reference"], ["--theme-reference", "other"],
            ["--check-theme", "ui"], ["--check-theme", "ui", "missing.toml"],
            ["--export-theme", "ui", "../other"], ["--list-themes", "--init-config"],
            ["--list-themes", "--list-themes"], ["--list-themes", "extra"],
        ]:
            self.assertIn(b"nana:", self.cli(*args, code=2).stderr)
        self.assertFalse((self.base / "nana").exists())
        ui = self.base / "sample.toml"
        for text in ['[completion.typo]', 'name = "other"', '[status]\nunknown = "#123456"',
                     '[common]\nforeground = "bad"', '[broken']:
            ui.write_text(text)
            self.assertIn(b"sample.toml", self.cli("--check-theme", "ui", ui, code=2).stderr)
        syntax = self.base / "sample.tmTheme"
        syntax.write_text("<plist>")
        self.cli("--check-theme", "syntax", syntax, code=2)
        original = self.cli("--export-theme", "syntax", "nana-dark").stdout
        syntax.write_bytes(original.replace(b"#1D1E1F", b"invalid", 1)
                           .replace(b"#898391", b"invalid", 1))
        result = self.cli("--check-theme", "syntax", syntax)
        self.assertIn(b"loaded with warnings", result.stdout)
        self.assertIn(b"background", result.stderr)
        self.assertIn(b"ignored 1 scope", result.stderr)

        data = plistlib.loads(original)
        data["gutterSettings"] = {"background": "bad"}
        data["settings"][0]["scope"] = "comment"
        syntax.write_bytes(plistlib.dumps(data))
        result = self.cli("--check-theme", "syntax", syntax)
        self.assertIn(b"gutterSettings.background", result.stderr)
        self.assertIn(b"ignores its scope", result.stderr)

    def test_shadowed_bundled_path_is_not_a_file(self):
        path = self.config.parent / "themes/ui/nana-light.toml"
        path.mkdir(parents=True)
        listing = self.cli("--list-themes", "--config", self.config).stdout.decode()
        self.assertIn(f"nana-light  {path} (not a regular file)", listing)

    def test_inspect_syntax_language_specific_override(self):
        def number(language):
            result = self.cli("--inspect-syntax", language, "x = 42", "--config", self.config)
            rows = [json.loads(line) for line in result.stdout.splitlines()]
            self.assertEqual("".join(row["token"] for row in rows), "x = 42")
            return next(row for row in rows if row["token"] == "42")

        rust = number("rust")
        self.assertEqual(rust["language"], "rust")
        self.assertEqual(rust["scopes"], ["source.rust", "constant.numeric.integer.decimal.rust"])
        self.assertEqual((rust["line"], rust["byte"]), (1, 4))
        self.assertEqual((rust["foreground"], rust["background"]), ("#FF9B54", "#1D1E1F"))
        python = number("python")
        path = self.config.parent / "themes/syntax/custom.tmTheme"
        path.parent.mkdir(parents=True)
        theme = plistlib.loads(self.cli("--export-theme", "syntax", "nana-dark").stdout)
        theme["settings"].append({"scope": "source.rust constant.numeric",
                                  "settings": {"foreground": "#82AAFF"}})
        path.write_bytes(plistlib.dumps(theme))
        self.config.write_text('[theme]\nsyntax = "custom"\n')
        before = (path.read_bytes(), self.config.read_bytes())
        self.assertEqual(number("rust"), dict(rust, theme="custom", foreground="#82AAFF"))
        self.assertEqual(number("python"), dict(python, theme="custom"))
        self.assertEqual((path.read_bytes(), self.config.read_bytes()), before)

    def test_inspect_quote_style_and_terminal_background(self):
        path = self.config.parent / "themes/syntax/custom.tmTheme"
        path.parent.mkdir(parents=True)
        theme = {"settings": [
            {"settings": {"foreground": "#EEEEEE"}},
            {"scope": "string", "settings": {"foreground": "#ABCDEF"}},
            {"scope": "punctuation.definition.string", "settings": {"foreground": "#123456"}},
        ]}
        path.write_bytes(plistlib.dumps(theme))
        self.config.write_text('[theme]\nsyntax = "custom"\n')
        result = self.cli("--config", self.config, "--inspect-syntax", "rust", '"hello"')
        rows = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual([r["token"] for r in rows], ['"', 'hello', '"'])
        self.assertTrue(all(r["foreground"] == "#ABCDEF" for r in rows))
        self.assertTrue(all(r["background"] is None for r in rows))

    def test_inspect_grapheme_across_scope_boundary(self):
        code = "let x = 42;\u0301 42"
        output = self.cli("--inspect-syntax", "rust", code).stdout
        rows = [json.loads(line) for line in output.splitlines()]
        self.assertIn(";\u0301", [r["token"] for r in rows])
        numbers = [(r["byte"], r["foreground"]) for r in rows if r["token"] == "42"]
        self.assertEqual(numbers, [(8, "#FF9B54"), (14, "#FF9B54")])

    def test_inspect_multiline_and_diagnostics(self):
        code = "/* あ\r\n42 */ 42 // 👋\x1b\x9b"
        result = self.cli("--inspect-syntax", "rust", code)
        self.assertNotIn(b"\x1b", result.stdout)
        self.assertNotIn("\x9b", result.stdout.decode())
        rows = [json.loads(line) for line in result.stdout.splitlines()]
        second = [row for row in rows if row["line"] == 2]
        self.assertEqual("".join(row["token"] for row in second), code.split("\n")[1])
        self.assertIn("comment.block.rust", second[0]["scopes"])
        self.assertEqual(next(r["byte"] for r in second if r["token"] == "42"), 6)
        self.assertFalse(self.cli("--inspect-syntax", "rust", "").stdout)
        for args in [[], ["rust"], ["missing", "x"], ["text", "x"],
                     ["rust", "x", "--init-config"], ["rust", "x", "extra"]]:
            self.assertIn(b"nana:", self.cli("--inspect-syntax", *args, code=2).stderr)
        self.assertFalse((self.base / "nana").exists())
