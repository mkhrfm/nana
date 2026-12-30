"""Exercise the piped installer offline with simulated release assets."""

import hashlib
import io
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import unittest


SCRIPT = (Path(__file__).resolve().parents[2] / "install.sh").read_bytes()
VERSION = "2026.1230.1"


class Installer(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.home = Path(temp.name).resolve()
        self.dest = self.home / ".local/bin/nana"
        self.env = dict(os.environ, HOME=str(self.home), PATH=temp.name + ":/usr/bin:/bin",
                        OS="Linux", CPU="x86_64", LIBC="gnu")
        self.stub("uname", 'case "$1" in -s) echo "$OS";; -m) echo "$CPU";; esac')
        self.stub("getconf", '[ "$LIBC" = gnu ]')
        self.stub("ldd", 'echo "$LIBC" >&2; exit 1')
        self.stub("curl", """
while [ "$1" != -o ]; do shift; done
echo "$3" >> "$HOME/urls"
cp "$HOME/${3##*/}" "$2"
""")
        self.sums = self.home / "SHA256SUMS"
        self.sums.touch()
        self.archive = self.asset("x86_64-unknown-linux-gnu")

    def stub(self, name, body):
        path = self.home / name
        path.write_text("#!/bin/sh\n" + body + "\n")
        path.chmod(0o755)

    def asset(self, target, version=VERSION, corrupt=False):
        name = f"nana-v{VERSION}-{target}"
        path = self.home / (name + ".tar.gz")
        body = f"#!/bin/sh\n# {target}\necho nana {version}\n".encode()
        with tarfile.open(path, "w:gz") as tar:
            member = tarfile.TarInfo(name + "/nana")
            member.size = len(body)
            tar.addfile(member, io.BytesIO(body))
        if corrupt:
            path.write_bytes(b"not a tarball")
        with self.sums.open("a") as sums:
            sums.write(f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}\n")
        return path

    def install(self, *args, success=True, script=SCRIPT):
        result = subprocess.run(["sh", "-s", "--", *args], env=self.env,
                                input=script, capture_output=True, timeout=10)
        self.assertEqual(result.returncode == 0, success, result.stderr)
        self.assertFalse(list(self.home.rglob(".nana.*")))

    def test_targets_and_updates(self):
        config = self.home / ".config/nana/config.toml"
        config.parent.mkdir(parents=True)
        config.write_text("keep")
        for system, cpu, libc, target in [
            ("Linux", "x86_64", "gnu", "x86_64-unknown-linux-gnu"),
            ("Linux", "aarch64", "gnu", "aarch64-unknown-linux-gnu"),
            ("Linux", "x86_64", "musl", "x86_64-unknown-linux-musl"),
            ("Linux", "aarch64", "musl", "aarch64-unknown-linux-musl"),
            ("Darwin", "arm64", "", "aarch64-apple-darwin"),
        ]:
            if target != "x86_64-unknown-linux-gnu":
                self.asset(target)
            self.env.update(OS=system, CPU=cpu, LIBC=libc)
            self.install()
            self.assertIn(target, self.dest.read_text())
            self.assertTrue(os.access(self.dest, os.X_OK))
        self.assertEqual(config.read_text(), "keep")
        self.assertIn("/latest/download/SHA256SUMS", (self.home / "urls").read_text())

    def test_pinned_prefix(self):
        prefix = self.home / "custom path"
        self.install("--prefix", str(prefix), "--version", VERSION)
        self.assertTrue((prefix / "bin/nana").is_file())
        urls = (self.home / "urls").read_text().splitlines()
        base = f"https://github.com/mkhrfm/nana/releases/download/v{VERSION}/"
        self.assertEqual(urls, [base + "SHA256SUMS", base + self.archive.name])

    def test_uninstall_offline(self):
        self.install("--uninstall")
        self.assertFalse(self.dest.parent.exists())
        self.install()
        custom = self.home / "other prefix"
        self.install("--prefix", str(custom))
        settings = self.home / ".config/nana/config.toml"
        settings.parent.mkdir(parents=True)
        settings.write_text("keep")
        other = self.dest.parent / "nana.save"
        other.write_text("keep")
        urls = self.home / "urls"
        urls.unlink()
        self.install("--uninstall", "--prefix", str(custom))
        self.assertEqual(list((custom / "bin").iterdir()), [])
        self.assertTrue(self.dest.exists())
        self.install("--uninstall")
        self.install("--uninstall")
        self.assertEqual(list(self.dest.parent.iterdir()), [other])
        self.assertEqual(settings.read_text(), "keep")
        self.assertFalse(urls.exists())

    def test_uninstall_refuses_unmanaged_or_modified_file(self):
        self.install()
        self.install("--version", VERSION, "--uninstall", success=False)
        self.install("--uninstall", "--version", VERSION, success=False)
        self.dest.write_text("#!/bin/sh\ntouch \"$HOME/executed\"\n")
        self.install("--uninstall", success=False)
        receipt = self.dest.parent / ".nana-install.sha256"
        receipt.unlink()
        self.install("--uninstall", success=False)
        self.assertTrue(self.dest.exists())
        self.assertFalse((self.home / "executed").exists())

    def test_uninstall_refuses_links(self):
        self.install()
        alias = self.home / "linked"
        alias.symlink_to(self.dest.parent.parent)
        self.install("--prefix", str(alias), "--uninstall", success=False)
        for path in (self.dest, self.dest.parent / ".nana-install.sha256"):
            original = path.with_suffix(".original")
            path.rename(original)
            path.symlink_to(original)
            self.install("--uninstall", success=False)
            self.assertTrue(path.is_symlink())
            path.unlink()
            original.rename(path)
        self.assertTrue(self.dest.is_file())

    def test_failed_update(self):
        self.dest.parent.mkdir(parents=True)
        self.dest.write_text("keep")
        self.archive.write_bytes(b"tampered")
        self.install(success=False)
        self.archive.unlink()
        self.install(success=False)
        for kwargs in [dict(corrupt=True), dict(version="0.0.1")]:
            self.sums.write_text("")
            self.asset("x86_64-unknown-linux-gnu", **kwargs)
            self.install(success=False)
        self.assertEqual(self.dest.read_text(), "keep")

    def test_invalid_inputs(self):
        self.install(script=SCRIPT.rsplit(b'main "$@"', 1)[0])
        self.install("--version", "../bad", success=False)
        self.env["LIBC"] = "unknown"
        self.install(success=False)
        self.env["CPU"] = "i686"
        self.install(success=False)
        self.assertFalse((self.home / "urls").exists())
        self.assertFalse(self.dest.exists())

    def test_symlink(self):
        self.dest.parent.mkdir(parents=True)
        self.dest.symlink_to(self.home / "brew")
        self.install(success=False)
        self.assertTrue(self.dest.is_symlink())
