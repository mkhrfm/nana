"""Package a release build runnable on the packaging host."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def output(*command):
    return subprocess.check_output(command, encoding="utf-8").strip()


def copy_notices(package, destination):
    source = Path(package["manifest_path"]).parent
    names = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT", "AUTHORS")
    files = [p for p in source.iterdir() if p.name.upper().startswith(names)]
    if package["license_file"]:
        files.append(source / package["license_file"])
    if not files:
        raise ValueError(f"Missing license for {package['id']}")
    folder = destination / f"{package['name']}-{package['version']}"
    folder.mkdir()
    shutil.copyfile(source / "Cargo.toml", folder / "Cargo.toml")
    for path in set(files):
        if path.is_dir():
            shutil.copytree(path, folder / path.name)
        else:
            shutil.copyfile(path, folder / path.name)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--target", help="same target as cargo build --target")
    args = parser.parse_args()
    host = args.target or next(
        line.split()[1] for line in output("rustc", "-vV").splitlines()
        if line.startswith("host:")
    )
    metadata = json.loads(output("cargo", "metadata", "--locked", "--format-version",
                                 "1", "--filter-platform", host))
    root = metadata["resolve"]["root"]
    packages = {p["id"]: p for p in metadata["packages"]}
    version = packages[root]["version"]
    target = Path(metadata["target_directory"])
    windows = sys.platform == "win32"
    build = target / args.target if args.target else target
    binary = build / "release" / ("nana.exe" if windows else "nana")
    name = f"nana-v{version}-{host}"
    with tempfile.TemporaryDirectory() as temp:
        folder = Path(temp) / name
        licenses = folder / "licenses"
        licenses.mkdir(parents=True)
        executable = shutil.copy2(binary, folder)
        if output(str(executable), "--version") != f"nana {version}":
            raise ValueError("Unexpected binary version")
        for path in ("LICENSE", "THIRD-PARTY-NOTICES", "Cargo.lock", "README.md"):
            shutil.copy2(path, folder)
        syntax = folder / "assets" / "syntaxes"
        syntax.mkdir(parents=True)
        for path in Path("assets/syntaxes").glob("*.txt"):
            shutil.copy2(path, syntax)
        for node in metadata["resolve"]["nodes"]:
            if node["id"] != root:
                copy_notices(packages[node["id"]], licenses)
        print(shutil.make_archive(str(target / "dist" / name),
                                  "zip" if windows else "gztar", temp, name))


if __name__ == "__main__":
    main()
