#!/bin/sh
set -eu

git rev-parse --show-toplevel >/dev/null
if [ "${CI:-}" = "true" ]; then
  echo "Skipping local Git hooks in CI."
  exit 0
fi
if ! command -v gitleaks >/dev/null 2>&1; then
  echo "gitleaks is required to install the pre-commit secret scan." >&2
  exit 1
fi
git config core.hooksPath .githooks
printf '%s\n' "Installed repository hooks from .githooks."
