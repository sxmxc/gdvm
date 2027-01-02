"""Exercise a real GDVM terminal and an editor that outlives it on Unix."""

import json
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import termios
import time


def smoke(gdvm, home):
    project = home / "project"
    project.mkdir()
    (project / "project.godot").touch()
    (project / ".godot-version").write_text("test-editor")
    editor = home / "editor"
    editor.write_text("""#!/bin/sh
set -e
test "$1" = "--editor"
touch ready
for i in $(seq 1 200); do
    if test -f go; then
        head -c 2000000 /dev/zero >&2
        touch survived
        exit 0
    fi
    sleep 0.05
done
exit 1
""")
    editor.chmod(0o700)
    versions = home / ".gdvm/versions"
    registration = versions / "test-editor"
    registration.mkdir(parents=True)
    (registration / "manifest.json").write_text(json.dumps({
        "id": "test-editor", "binary": str(editor), "custom": True,
        "templates": str(home / "templates"), "engine": {"installed": "", "sha512": ""}
    }))
    (versions / "broken").mkdir()
    (versions / "broken/manifest.json").write_text("{")
    master, slave = pty.openpty()
    termios.tcsetwinsize(slave, (24, 100))
    env = dict(HOME=str(home), XDG_DATA_HOME=str(home / "data"),
               TERM="xterm-256color", PATH=os.defpath)
    with subprocess.Popen([gdvm], cwd=project, env=env, stdin=slave,
                          stdout=slave, stderr=slave) as tui:
        try:
            def until(check, label):
                screen = bytearray()
                deadline = time.monotonic() + 7
                while time.monotonic() < deadline:
                    if select.select([master], [], [], 0.05)[0]:
                        screen.extend(os.read(master, 65536))
                    if check(screen):
                        return
                raise AssertionError(f"{label} timed out, last output {screen[-512:]}")

            until(lambda s: b"Bad manifest" in s and b"Open project" in s, "library")
            os.write(master, b"\r")
            until(lambda _: (project / "ready").exists(), "editor")
            os.write(master, b"?")
            until(lambda s: b"Keyboard shortcuts" in s, "responsive help")
            os.write(master, b"\x1b")
            until(lambda s: b"running" in s, "startup notification")
            os.write(master, b"q")
            until(lambda _: tui.poll() is not None, "quit")
            assert tui.returncode == 0
            (project / "go").touch()
            until(lambda _: (project / "survived").exists(), "post-quit stderr")
        finally:
            if tui.poll() is None:
                tui.kill()
            os.close(slave)
            os.close(master)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        smoke(Path(sys.argv[1]).resolve(), Path(tmp).resolve())
    print("GDVM terminal and post-quit editor smoke test passed")
