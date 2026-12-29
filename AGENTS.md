# Working on Nana

- Read the relevant [acceptance criteria](docs/acceptance.md), implementation, and tests before making changes.
- Preserve the original file and unsaved edits if saving fails. Follow the [storage design](docs/bounded-storage.md). Avoid extra full-document reads during cursor movement and rendering.
- Cover behavior changes with regression tests and update the relevant instructions and acceptance criteria. Nana embeds the configuration and theme references in the executable.
- Use temporary directories and mock servers for tests. Keep tests independent of personal settings and external models.
- Follow the [development guide](CONTRIBUTING.md) and run `make verify`. Report local, CI, pseudoterminal, and physical device results separately. Identify anything left unverified.
