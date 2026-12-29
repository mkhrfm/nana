# Terminal key diagnostics

Set `NANA_KEY_LOG` to a file path before starting Nana to record the terminal
identity and every key and mouse event decoded by Crossterm, including ordinary
text input. Each run truncates the log. Key entries include the key code,
modifiers, event kind, and state. Mouse entries include the event kind, terminal
column and row, and modifiers.

For example:

```sh
NANA_KEY_LOG=/tmp/nana-key-events.log cargo run --locked -- /tmp/key-probe.rs
```

Press the keys being investigated, quit Nana, then inspect
`/tmp/nana-key-events.log`. Compare logs from each terminal. These are events
after Crossterm has decoded terminal input; the log does not contain original
input bytes.

When Nana runs inside tmux, make sure tmux forwards Alt+left-click to the
application. Add this binding to `~/.tmux.conf` and reload the configuration:

```tmux
bind -T root M-MouseDown1Pane send-keys -M
```

Then confirm that the mouse log records `modifiers=KeyModifiers(ALT)` for the
click. If it does, but no additional cursor appears, the issue is in Nana's
mouse-position handling rather than terminal modifier delivery.

To check whether the application output stream contains a BEL byte, capture the
PTY session separately with the system `script` command, then count BEL bytes in
its transcript:

```sh
script -q /tmp/nana-session.typescript env NANA_KEY_LOG=/tmp/nana-key-events.log cargo run --locked -- /tmp/key-probe.rs
python3 -c 'from pathlib import Path; print(Path("/tmp/nana-session.typescript").read_bytes().count(b"\x07"))'
```

The transcript includes terminal control output and may include input depending
on the `script` implementation. A BEL byte in it shows that BEL was written to
the PTY; no BEL byte alongside an audible sound points to terminal-side key
handling. The transcript should be treated as diagnostic data and removed after
use.
