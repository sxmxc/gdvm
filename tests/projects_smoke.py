"""Linux x86-64 tmux workflow with temporary Godot data and a loopback release."""
import argparse
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
from pathlib import Path
import shlex
import subprocess
import tempfile
import threading
import time
import tomllib
import zipfile


def put(file, text):
    file.parent.mkdir(parents=True, exist_ok=True)
    file.write_text(text)


def archive(files):
    data = io.BytesIO()
    with zipfile.ZipFile(data, 'w') as z:
        for name, body in files.items():
            z.writestr(name, body)
    return data.getvalue()


def smoke(binary, home, captures, stacked=False):
    gdvm = home / ".gdvm"
    games = home / "Games"
    browser = home / "bin/xdg-open"
    put(browser, '#!/bin/sh\necho "$1" > "$HOME/browser-url"\n')
    browser.chmod(0o700)
    editor = '#!/bin/sh\nif [ "$#" = 0 ]; then pwd > ran; exit; fi\ntest "$1" = --editor || exit 1\npwd >> launched\n'
    for build in ["4.4.1-stable", "4.5-stable", "4.5-stable-mono"]:
        directory = gdvm / "versions" / build
        exe = directory / "engine/Godot"
        put(exe, editor)
        exe.chmod(0o700)
        put(directory / "manifest.json", json.dumps({
            "id": build, "binary": str(exe), "custom": False,
            "templates": str(home / "exports" / build),
            "engine": {"installed": "", "sha512": "",
                       "archive": f"Godot_v{build}_linux.x86_64.zip"}}))
    layout = 'layout = "stacked"\n' if stacked else ''
    put(gdvm / "config.toml", layout + 'default = "4.5-stable"\n[discovery]\nroots = ["'
        + str(games) + '"]\n')
    for name, pin in [("Harbor", "4.4.1"), ("Avalon", "4.5.1"), ("Borealis", "4.5.1"),
                      ("Café Racer", "4.5-mono"), ("Cirrus", "4.5.1"), ("Delta", "4.5.1"), ("Mirage", ""), ("Tidal Gardens", "4.4.1")]:
        features = '"4.4"' if pin == "4.4.1" else '"4.5"'
        if pin.endswith("-mono"):
            features += ', "C#"'
        put(games / name / "project.godot", '[application]\nconfig/name="' + name +
            '"\nconfig/features=PackedStringArray(' + features + ', "Mobile")\n')
        if pin:
            put(games / name / ".godot-version", pin)
    requests = []
    resumed = threading.Event()
    gate = threading.Event()
    assets = {}

    class Server(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            name = self.path[1:]
            requests.append(name)
            data = assets[name]
            cut = "4.6-" in name and requests.count(name) == 1
            offset = 0
            if self.headers.get("Range") == "bytes=65536-" and self.headers.get("If-Range") == '"fixture"':
                resumed.set()
                offset = 65536
                self.send_response(206)
                self.send_header("Content-Range", f"bytes {offset}-{len(data)-1}/{len(data)}")
            else:
                self.send_response(200)
            self.send_header("ETag", '"fixture"')
            self.send_header("Content-Length", str(len(data) - offset))
            self.end_headers()
            if cut:
                self.wfile.write(data[:65536])
                return
            try:
                for offset in range(offset, len(data), 65536):
                    self.wfile.write(data[offset:offset + 65536])
                    if offset >= len(data) // 2:
                        gate.wait(15)
                    elif not gate.is_set():
                        time.sleep(.035)
            except (BrokenPipeError, ConnectionResetError):
                pass

    http = ThreadingHTTPServer(("127.0.0.1", 0), Server)
    threading.Thread(target=http.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{http.server_port}/"
    releases = []
    for tag in ["4.6-stable", "4.5.1-stable", "4.5-stable", "4.4.1-stable"]:
        row = {"tag_name": tag, "assets": [], "name": "Godot " + tag,
               "published_at": "2026-01-02T01:02:03Z",
               "body": "Fixture change log\n" + "More details\n" * 20 + "End of notes"}
        sums = ""
        for mono in ["", "mono_"]:
            prefix = f"Godot_v{tag}_{mono}"
            exe = prefix + ("linux_x86_64" if mono else "linux.x86_64")
            name = exe + ".zip"
            templates = prefix + "export_templates.tpz"
            assets[name] = archive({exe: editor, "data.pck": bytes(8 << 20)})
            assets[templates] = archive({
                "templates/version.txt": tag.replace("-", ".") + (".mono" if mono else ""),
                "templates/linux_debug.x86_64": bytes(1 << 20),
                "templates/linux_release.x86_64": bytes(1 << 20)})
            for file in [name, templates]:
                sums += hashlib.sha512(assets[file]).hexdigest() + "  " + file + "\n"
                row["assets"].append({"name": file, "size": len(assets[file]),
                                      "browser_download_url": url + file})
        put(gdvm / f"cache/{tag}-SHA512-SUMS.txt", sums)
        put(gdvm / f"cache/{tag}.json", json.dumps(row))
        releases.append(row)
    put(gdvm / "cache/releases.json", json.dumps(releases))

    def tmux(*args, check=True):
        return subprocess.run(["tmux", "-S", str(home / "socket"), "-f", "/dev/null", *args],
                              text=True, capture_output=True, check=check)

    def keys(*args):
        for key in args:
            tmux("send-keys", key)
            if key == "Escape":
                time.sleep(.15)
        time.sleep(.11 + len(args) * .045)

    def frame():
        return tmux("capture-pane", "-p").stdout

    def wait(label, check=None):
        until = time.monotonic() + 9
        while time.monotonic() < until:
            if check() if check else label in frame():
                return
            time.sleep(.05)
        raise AssertionError(label + "\n" + frame())

    def snap(name):
        if captures:
            captures.mkdir(exist_ok=True, parents=True)
            (captures / (name + ".txt")).write_text(frame())
            (captures / (name + ".ansi")).write_text(tmux("capture-pane", "-p", "-e", "-N").stdout)

    def start(cwd=None, *environment):
        tmux("new-session", "-d", "-x", "120", "-y", "28", "-c", str(cwd or games / "Harbor"),
             shlex.join(["env", "-i", f"HOME={home}", "LANG=C.UTF-8", "TERM=tmux-256color",
                         f"PATH={home}/bin:/usr/bin:/bin", *environment, str(binary)]))
        wait("Enter  Launch" if cwd else "Enter  Open Harbor")
        assert ("┃" if stacked else "Selection") in frame()
        time.sleep(.25)

    def quit():
        keys("q")
        wait("quit", lambda: tmux("has-session", check=False).returncode != 0)

    try:
        start()
        snap("installed")
        keys("C-p")
        wait("Find a command")
        keys("storage")
        wait("Storage and selective cleanup")
        snap("palette")
        keys("Enter")
        wait("Enter to review")
        snap("storage")
        keys("Escape", "*", "F", "Down", "Down", "Down", "Down", "Space")
        wait("[x] Favorite")
        snap("filters")
        keys("Enter")
        wait("Fav · Esc reset")
        keys("Escape", "*")
        keys("r")
        tmux("send-keys", "-l", "studio-nightly")
        time.sleep(.55)
        snap("register")
        keys("Escape", "d")
        wait("Tidal Gardens")
        snap("remove")
        keys("Escape", "Tab")
        wait("Godot 4.6")
        snap("available")
        keys("n")
        wait("Fixture change log")
        snap("notes")
        keys("PageDown", "PageDown")
        wait("End of notes")
        keys("b")
        wait("browser request", lambda: (home / "browser-url").exists())
        assert (home / "browser-url").read_text().strip() == "https://github.com/godotengine/godot/releases/tag/4.6-stable"
        keys("Enter")
        wait("Total download")
        keys("Tab", "Tab", "Space")
        wait("10.0 MiB")
        snap("install")
        keys("Escape", "Tab")
        wait("Missing editor")
        snap("projects")
        keys("Space")
        assert "File manager" not in frame()
        keys("Escape")
        keys("o")
        wait("Set working directory complete")
        assert "Avalon" in frame().splitlines()[0] and "(MISSING)" in frame()
        assert not (games / "Avalon/launched").exists()
        keys("H")
        wait("Restore startup directory complete")
        assert "Harbor" in frame().splitlines()[0]
        keys("Tab", "Tab", "l")
        snap("change-engine")
        keys("Escape", "r")
        keys("Enter")
        wait("Detected project")
        snap("register-project")
        keys("Escape", "Tab")
        snap("settings")
        keys("j")
        snap("discovery")
        keys("Escape", "BTab", "Enter")
        wait("Open Avalon when installation finishes")
        keys("Tab", "Tab", "Space")
        wait("10.0 MiB")
        snap("setup")
        keys("y", "Down", "Enter")
        wait("Add to queue")
        keys("y", "Down")
        wait("Downloading")
        time.sleep(1.1)
        snap("progress")
        keys("Tab")
        snap("background")
        keys("BTab")
        keys("D")
        wait("Queued")
        snap("downloads")
        keys("Escape", "q")
        wait("Continue downloading")
        snap("quit")
        keys("Escape", "Down", "Enter")
        wait("Add to queue")
        keys("y", "d")
        wait("Forget project")
        keys("y")
        wait("Project forgotten")
        keys("Enter")
        wait("Add to queue")
        assert "Delta" in frame()
        keys("y")
        put(games / "Delta/.godot-version", "4.5")
        keys("Home")
        gate.set()
        for project in ["Avalon", "Borealis"]:
            path = games / project
            wait("launch " + project, lambda: (path / "launched").exists())
            assert (path / "launched").read_text().splitlines() == [str(path)]
        keys("a")
        wait("requirement changed")
        snap("cancelled-launch")
        keys("Escape")
        for project in ["Cirrus", "Delta"]:
            assert not (games / project / "launched").exists()
        assert requests == ["Godot_v4.5.1-stable_linux.x86_64.zip",
                            "Godot_v4.5.1-stable_export_templates.tpz"], requests
        keys("BTab", "Home", "Enter")
        wait("Total download")
        keys("y")
        wait("failed")
        keys("D")
        wait("[r] Retry")
        snap("failed")
        gate.clear()
        keys("r")
        wait("Downloading")
        snap("retry")
        assert resumed.is_set()
        keys("x")
        wait("Cancelled")
        assert len(list((gdvm / "cache/downloads").iterdir())) == 2
        keys("Escape", "Escape", "Enter")
        wait("Total download")
        keys("y")
        wait("Downloading")
        keys("Down", "Enter")
        wait("Add to queue")
        keys("y", "C-c")
        wait("Continue downloading")
        keys("y")
        wait("cleanup", lambda: tmux("has-session", check=False).returncode != 0)
        assert len(list((gdvm / "cache/downloads").iterdir())) == 2
        gate.set()
        start()
        keys("Tab", "Tab")
        assert "Cirrus" not in frame()
        for w, h in [(80, 24), (100, 30), (160, 48)]:
            tmux("resize-window", "-x", str(w), "-y", str(h))
            time.sleep(.16)
            snap(f"projects-{w}")
        tmux("resize-window", "-x", "120", "-y", "40")
        time.sleep(.2)
        snap("projects-120")
        tmux("resize-window", "-x", "120", "-y", "28")
        time.sleep(.2)
        for theme in ["terminal", "nord", "light", "tokyo-night", "gruvbox", "dracula",
                      "solarized-dark", "solarized-light"]:
            if theme != "terminal":
                keys("Tab", "t", "s")
                wait("Refresh installations complete")
                keys("Escape", "BTab")
            snap(theme)
        quit()

        # Registration outside the scan roots, including a restart and a
        # temporary editor override, with GDVM in an unrelated directory.
        manual = home / "External/Amber Sky"
        put(manual / "project.godot", '[application]\nconfig/name="Amber Sky"\n')
        start(home)
        keys("Tab", "Tab", "r")
        tmux("set-buffer", str(manual / "project.godot"))
        tmux("paste-buffer", "-p")
        time.sleep(.25)
        keys("Enter")
        wait("Detected project")
        snap("manual")
        keys("Enter")
        wait("Project registered")
        keys("l", "Home", "Enter")
        wait("Write pin")
        keys("y")
        wait("saved pin", lambda: (manual / ".godot-version").exists())
        quit()
        start(home, "DISPLAY=:0")
        keys("Tab", "Tab", "Home")
        wait("Amber Sky")
        keys("Space")
        wait("File manager")
        keys("Escape")
        keys("O")
        wait("folder request", lambda: (home / "browser-url").read_text().strip() == str(manual))
        assert "Amber Sky" not in frame().splitlines()[0]
        keys("o")
        wait("Set working directory complete")
        assert "Amber Sky" in frame().splitlines()[0]
        keys("H")
        wait("Restore startup directory complete")
        keys("Tab", "Tab", "Home")
        keys("g")
        wait("game launch", lambda: (manual / "ran").exists())
        assert (manual / "ran").read_text().strip() == str(manual)
        keys("P")
        wait("UTC")
        snap("last-launch")
        keys("Escape", "w", "End", "Enter")
        wait("manual launch", lambda: (manual / "launched").exists())
        assert (manual / ".godot-version").read_text().strip() == "4.4.1-stable"
        assert (manual / "launched").read_text().strip() == str(manual)
        quit()

        # Exercise Windows interop without requiring a Windows host.
        convert = home / "bin/wslpath"
        explorer = home / "bin/explorer.exe"
        put(convert, '#!/bin/sh\ntest "$1" = -w || exit 1\necho "Z:$2"\n')
        put(explorer, '#!/bin/sh\ntest "$#" = 1 || exit 2\necho "$1" > "$HOME/explorer-path"\n')
        for program in (convert, explorer):
            program.chmod(0o700)
        start(home, f"WSL_INTEROP={home}/socket")
        keys("Tab", "Tab", "/", "Caf", "Enter")
        keys("Space")
        wait("Explorer")
        keys("Escape")
        keys("O")
        wait("Windows folder request", lambda: (home / "explorer-path").exists())
        assert (home / "explorer-path").read_text().strip() == f"Z:{games}/Café Racer"
        quit()

        start(home)
        keys("Home", "U")
        wait("Available updates")
        snap("updates")
        keys("n")
        wait("Fixture change log")
        keys("Escape", "Enter")
        wait("Keep both editors")
        wait("Amber Sky")
        snap("review-update")
        keys("y")
        wait("Make global default")
        snap("update-components")
        assert "[ ] Make global default" in frame()
        keys("Tab", "Tab", "Tab", "Space")
        wait("[x] Make global default")
        keys("y")
        wait("new default", lambda: tomllib.loads((gdvm / "config.toml").read_text())["default"] == "4.6-stable")
        assert (gdvm / "versions/4.4.1-stable/engine/Godot").exists()
        keys("S", "Home")
        wait("Editor ZIP")
        snap("storage-installed")
        keys("Escape", "Home", "Down", "Down", "Down", "d")
        wait("Also delete Templates")
        keys("t")
        wait("[x] [t]")
        snap("selective-removal")
        keys("Escape")
        assert (manual / ".godot-version").read_text().strip() == "4.4.1-stable"
        quit()
    finally:
        gate.set()
        tmux("kill-server", check=False)
        http.shutdown()
        http.server_close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("captures", type=Path, nargs="?")
    parser.add_argument("--stacked", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        smoke(args.binary.resolve(), Path(tmp), args.captures, args.stacked)
    print("Projects, game launches, downloads, release notes and side-by-side updates passed")
