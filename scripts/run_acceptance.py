#!/usr/bin/env python3
"""Run acceptance tests through Python's standard unittest runner."""

from __future__ import annotations

import argparse
import sys
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
TEST_ROOT = ROOT / "tests" / "acceptance"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--files", nargs="*", help="run these test files only")
    args = parser.parse_args()

    loader = unittest.TestLoader()
    if args.files:
        suite = unittest.TestSuite()
        for item in args.files:
            path = Path(item)
            if not path.is_absolute():
                path = ROOT / path
            if not path.is_file() or path.parent != TEST_ROOT:
                parser.error(f"not an acceptance test file: {item}")
            suite.addTests(loader.discover(str(TEST_ROOT), pattern=path.name, top_level_dir=str(ROOT)))
    else:
        suite = loader.discover(str(TEST_ROOT), pattern="test_*.py", top_level_dir=str(ROOT))

    count = suite.countTestCases()
    if count == 0:
        print("No acceptance tests have been added yet.")
        return 0

    result = unittest.TextTestRunner(verbosity=2).run(suite)
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    sys.exit(main())
