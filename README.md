# gdvm

Run `gdvm` in a terminal to manage Godot editors and export templates. All management happens in the interactive interface. The separate `godot` launcher forwards arguments and exit codes to the selected editor.

## First launch

1. Open `gdvm` in your project directory. Press **Tab** for Available Releases.
2. Press **m** to cycle through All, Standard, and .NET (Mono). Press **/** to search by version, then **Enter** to apply. **Esc** clears both filters.
3. Select a build with **↑/↓** and press **i** to install it. When installation finishes, press **t** for its export templates and **v** to verify the files.
4. Press **u** to set the global default or **l** to write `.godot-version` in the directory shown at the top of the screen.
5. After setting up the shim, run `godot --version` from your project to check which editor it uses.

## Controls

| Keys | Action |
| --- | --- |
| Tab or ←/→ | Switch between Installed and Available Releases |
| ↑/↓ or click | Select a build and inspect its paths and verification status |
| m, /, Esc | Cycle edition, search by version, clear filters |
| f | Reload the release list or retry a failed request |
| i, t, v | Install the selected engine, install its templates, verify SHA-512 |
| u, l | Set global default or local project pin |
| r | Register a local executable with an ID and optional template directory |
| d | Review and confirm removal |
| a | Open recent activity and errors. Use ↑/↓ to browse and Esc to return |
| q | Quit when idle |

Use Tab to move between dialog fields and buttons, Enter to submit or activate the focused button, and Esc to cancel. Custom builds with IDs ending in `-mono` appear in the .NET filter. The activity panel shows download progress and retains the latest 60 entries for the session.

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

- GitHub metadata is cached for one hour, with stale data available on request failure. Set `GITHUB_TOKEN` for authenticated API requests. The release list shows matching platform assets from the latest 100 releases.
- Downloads in `~/.gdvm/cache/downloads` must match the release's `SHA512-SUMS.txt` before extraction. Offline verification checks cached archives and installed files against digests in `~/.gdvm/versions/<id>/manifest.json`. Keep the archives for verification. Custom builds use a baseline recorded at registration.
- Templates go under Godot's data directory in `export_templates`, for example `4.4.stable.mono`. Existing directories are protected. Custom paths are recorded for inspection and verification. Registration leaves Godot's own lookup configuration unchanged.
- Removing a managed engine clears a matching global default. Custom files, templates, downloads and project pins are preserved.

## Develop

Run `just dev` or `just run` to open the TUI from source. Use `just check` for formatting and Clippy, `just test` for tests, and `just` to see all recipes.

Use cargo-dist 0.34.0 for `just dist-plan` and `dist generate --check`. The generated workflow builds tagged releases for x86-64 Linux and Windows and Intel and Apple Silicon macOS.
