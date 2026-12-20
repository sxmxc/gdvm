"""Version and release commands for the gdvm justfile."""

import argparse
from pathlib import Path
import re
import subprocess
import sys
import tomllib

MANIFEST = Path("Cargo.toml")
LOCK = Path("Cargo.lock")
NUMBER = r"(?:0|[1-9][0-9]*)"
PRE = rf"(?:{NUMBER}|[0-9]*[A-Za-z-][0-9A-Za-z-]*)"
SEMVER = re.compile(
    rf"({NUMBER})\.({NUMBER})\.({NUMBER})"
    rf"(?:-{PRE}(?:\.{PRE})*)?"
    r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?"
)
PARTS = ("major", "minor", "patch")


def parse_version(value):
    match = SEMVER.fullmatch(value)
    if not match:
        raise SystemExit(f"Invalid semantic version: {value!r}")
    return [int(number) for number in match.groups()]


def bump(package, part):
    if git("status", "--porcelain", "--", MANIFEST, LOCK):
        raise SystemExit("Commit or set aside changes to Cargo.toml and Cargo.lock first.")
    old = package["version"]
    numbers = parse_version(old)
    index = PARTS.index(part)
    numbers[index] += 1
    numbers[index + 1:] = [0] * (2 - index)
    new = ".".join(map(str, numbers))

    # Limit edits to the package section and its local lockfile entry.
    # Preserve comments, line endings, dependency versions and lockfile ordering.
    updates = {}
    for path, heading in [(MANIFEST, "[package]"), (LOCK, "[[package]]")]:
        original = path.read_bytes()
        sections = re.split(r"(?m)(?=^\[)", original.decode())
        matches = []
        for i, section in enumerate(sections):
            if not section.startswith(heading):
                continue
            entry = tomllib.loads(section)["package"]
            if path == LOCK:
                entry = entry[0]
            if (entry.get("name") == package["name"] and entry.get("version") == old
                    and "source" not in entry):
                matches.append(i)
        if len(matches) != 1:
            raise SystemExit(f"Expected one local {package['name']} {old} in {path}")
        i = matches[0]
        sections[i], count = re.subn(
            rf'''(?m)^([ \t]*version[ \t]*=[ \t]*["']){re.escape(old)}(["'])''',
            rf"\g<1>{new}\g<2>", sections[i],
        )
        if count != 1:
            raise SystemExit(f"Cannot update the package version in {path}")
        updates[path] = original, "".join(sections).encode()

    try:
        for path, (_, contents) in updates.items():
            path.write_bytes(contents)
        # --only leaves unrelated staged changes in the index.
        subprocess.run(
            ["git", "commit", "--only", "-m", f"chore(release): v{new}", "--", MANIFEST, LOCK],
            check=True,
        )
    except (OSError, subprocess.CalledProcessError):
        for path, (original, contents) in updates.items():
            if path.read_bytes() == contents:
                path.write_bytes(original)
        raise
    print(f"{old} -> {new}")


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def release(current, override):
    version = override.removeprefix("v") if override else current
    parse_version(version)
    tag = f"v{version}"
    head = git("rev-parse", "--verify", "HEAD")
    if version != current:
        print(f"Warning: {tag} differs from Cargo.toml ({current}). "
              "The cargo-dist workflow requires a matching version.", file=sys.stderr)

    def ensure_clean():
        if git("status", "--porcelain"):
            raise SystemExit("Commit or set aside pending changes before releasing HEAD.")

    ensure_clean()
    if git("tag", "--list", tag):
        raise SystemExit(f"Tag {tag} already exists. No tags were changed.")
    subprocess.run(["just", "check", "test"], check=True)
    ensure_clean()
    if git("rev-parse", "HEAD") != head:
        raise SystemExit("HEAD changed during verification. Run the release again.")
    git("tag", tag, head)
    try:
        subprocess.run(["git", "push", "--no-follow-tags", "origin", f"refs/tags/{tag}"], check=True)
    except subprocess.CalledProcessError:
        raise SystemExit(f"Push failed. Kept local tag {tag} at {head}. "
                         f"Retry with git push origin refs/tags/{tag}") from None


def main():
    parser = argparse.ArgumentParser(prog="just")
    commands = parser.add_subparsers(dest="command", required=True)
    version = commands.add_parser("version")
    version.add_argument("action", nargs="?", choices=["bump"])
    version.add_argument("part", nargs="?", choices=PARTS)
    commands.add_parser("release").add_argument("tag", nargs="?")
    args = parser.parse_args()
    package = tomllib.loads(MANIFEST.read_text())["package"]
    if args.command == "release":
        release(package["version"], args.tag)
    elif not args.action:
        print(package["version"])
    elif not args.part:
        parser.error("usage: just version bump {major,minor,patch}")
    else:
        bump(package, args.part)


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(error.returncode)
    except (OSError, ValueError) as error:
        sys.exit(str(error))
