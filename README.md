# gdvm

Run `gdvm` in a terminal to manage Godot editors and export templates. All management happens in the interactive interface. The separate `godot` launcher forwards arguments and exit codes to the selected editor.

## First launch

1. Open `gdvm` in your project directory. Press **Tab** for Available Releases.
2. Press **p** to include beta, RC and dev releases. Press **m** to cycle through All, Standard, and .NET (Mono). Press **/** to search by version, then **Enter** to apply. **Esc** clears the search and edition filters.
3. Select a build with **↑/↓** and press **i** to install it. When installation finishes, press **t** for its export templates and **v** to verify the files.
4. Press **g** to set the global default or **l** to write `.godot-version` in the directory shown at the top of the screen.
5. After setting up the shim, run `godot --version` from your project to check which editor it uses.

## Controls

| Keys | Action |
| --- | --- |
| Tab, Shift+Tab or ←/→ | Cycle through Installed, Available Releases, and Settings |
| p | Toggle pre-releases in Available Releases |
| ↑/↓ or click | Select a build and inspect its paths and verification status |
| m, /, Esc | Cycle edition, search by version, clear filters |
| f | Reload the release list or retry a failed request |
| Enter or i, t, v | Install the selected engine, install its templates, verify SHA-512 |
| g, l | Set global default or local project pin |
| r | Register a local executable with an ID and optional template directory |
| d | Review and confirm removal |
| a | Open recent activity and errors. Use ↑/↓ to browse and Esc to return |
| c | Confirm removal of downloaded archives |
| q | Quit when idle |

Use Tab to move between dialog fields and buttons, Enter to submit or activate the focused button, and Esc to cancel. Custom builds with IDs ending in `-mono` appear in the .NET filter. The activity panel shows download, checksum and extraction progress and retains the latest 60 entries for the session.

## Settings

Use ↑/↓ or click a field to edit. Enter or Esc leaves the field so shortcuts work again. Press **p** to change the default release channel, **s** to save, or **h** to repair the shim. The Settings tab shows whether the launcher is on PATH. Repair creates the launcher but leaves your PATH unchanged.

Settings live in `~/.gdvm/config.toml`. Enter absolute directory paths, use `~/`, or clear a field to restore its default. The defaults are `~/.gdvm/versions`, `~/.gdvm/cache`, and the platform's Godot export template directory. Changing the versions directory switches the manager and shim to that library. No files move. Previously installed templates retain their recorded paths. Configure Godot separately if it needs to find a custom directory.

The GitHub token field is masked on screen and stored as plain text in the configuration file. Set `GITHUB_TOKEN` instead to keep it out of the file. The environment variable takes priority.

## Install and set up the shim

From source, use `just install-local` with Rust and [just](https://just.systems) installed. This also runs `gdvm --setup-shim`. Alternatively, use the following installers once a [release](https://github.com/sxmxc/gdvm/releases) is published. Restart your shell after installation if needed.

### Linux and macOS

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sxmxc/gdvm/releases/latest/download/gdvm-installer.sh | sh
gdvm --setup-shim
export PATH="$HOME/.gdvm/bin:$PATH"
```

Add the export line to your shell profile. The launcher is a symlink to the installed `gdvm` binary.

### Windows PowerShell

```powershell
irm https://github.com/sxmxc/gdvm/releases/latest/download/gdvm-installer.ps1 | iex
gdvm --setup-shim
$env:Path = "$HOME\.gdvm\bin;$env:Path"
```

Put `%USERPROFILE%\.gdvm\bin` ahead of other Godot installations on your user PATH. Run `gdvm --setup-shim` again after upgrading to refresh the Windows copy.

### How Godot is selected

The launcher searches for the nearest `.godot-version` starting in the current directory and walking up through its parents. Without a pin it reads `default` in `~/.gdvm/config.toml`. A missing pinned installation produces an error. Windows prefers the console executable when available.

## Storage and verification

Downloads are hashed as they arrive. The published SHA-512 must match before extraction. Template files are hashed while decompressing. A cached archive is rechecked before reuse. Large archives can still take time, especially on slow disks.

- GitHub metadata is cached for one hour, with stale data available on request failure. Set `GITHUB_TOKEN` for authenticated API requests. The release list checks up to 100 releases per source, using `godotengine/godot` for stable builds and `godotengine/godot-builds` for previews.
- Downloads in `~/.gdvm/cache/downloads` must match the release's `SHA512-SUMS.txt` before extraction. Offline verification checks cached archives and installed files against digests in `~/.gdvm/versions/<id>/manifest.json`. Clearing the download cache removes only Godot ZIP and TPZ files in its downloads folder. Verification always checks installed files and checks archives when present. Custom builds use a baseline recorded at registration.
- Templates go under Godot's data directory in `export_templates`, for example `4.4.stable.mono`. Existing directories are protected. Custom paths are recorded for inspection and verification. Registration leaves Godot's own lookup configuration unchanged.
- Removing a managed engine clears a matching global default. Custom files, templates, downloads and project pins are preserved.

## Develop

Run `just dev` or `just run` to open the TUI from source. Use `just check` for formatting and Clippy, `just test` for tests, and `just` to see all recipes.

Use cargo-dist 0.34.0 for `just dist-plan` and `dist generate --check`. The generated workflow builds tagged releases for x86-64 Linux and Windows and Intel and Apple Silicon macOS.

## Versioning and releases

The operator recipes require Python 3.11+ and Git. Run `just version` to print the package version from `Cargo.toml`.

| Command | Example starting at 1.2.3 |
| --- | --- |
| `just version bump patch` | 1.2.4 |
| `just version bump minor` | 1.3.0 |
| `just version bump major` | 2.0.0 |

Each bump updates the package version in `Cargo.toml` and `Cargo.lock` and creates a local Conventional Commit such as `chore(release): v1.2.4`. Both files must be clean. Other staged changes stay staged. Bumping clears any pre-release suffix and build metadata.

Run `just release` from a clean working tree. It runs `just check` and `just test`, tags the verified commit with the package version prefixed by `v`, and pushes only that tag to `origin`. This triggers the GitHub release workflow. Push your branch separately if needed.

Use `just release 1.2.4` or `just release v1.2.4` to specify a tag without changing the package version. The cargo-dist workflow requires the tag version to match the committed package version. A mismatched override pushes the tag but will fail the release workflow.
