# gdvm

[![Release workflow](https://github.com/sxmxc/gdvm/actions/workflows/release.yml/badge.svg)](https://github.com/sxmxc/gdvm/actions/workflows/release.yml)
[![Latest release](https://img.shields.io/github/v/release/sxmxc/gdvm?label=latest)](https://github.com/sxmxc/gdvm/releases/latest)

**gdvm** is a terminal app for managing Godot editors and export templates. Install several versions side by side, pick a default, and pin projects that need a different version.

Run `gdvm` to manage your installations. Run `godot` to launch the editor for the directory you're in.

![Installed tab showing Godot 4.4.1 active for the Harbor project and 4.5 set as the global default](docs/screenshots/installed.png)

## Install gdvm

The commands below install the [latest release](https://github.com/sxmxc/gdvm/releases/latest). For a specific version, see [all releases](https://github.com/sxmxc/gdvm/releases). Each release includes its own install commands, binaries, and checksums.

### Linux and macOS

Prebuilt binaries are available for x86-64 Linux and for Intel and Apple Silicon Macs.

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sxmxc/gdvm/releases/latest/download/gdvm-installer.sh | sh
```

Set up the `godot` launcher and put it ahead of any other Godot installation on your `PATH`.

```sh
gdvm --setup-shim
export PATH="$HOME/.gdvm/bin:$PATH"
```

Add the `export` line to your shell startup file, such as `~/.zshrc` or `~/.bashrc`, so new terminals use the launcher too.

### Windows

Run the installer in PowerShell on x86-64 Windows.

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/sxmxc/gdvm/releases/latest/download/gdvm-installer.ps1 | iex"
```

Set up the launcher for the current session.

```powershell
gdvm --setup-shim
$env:Path = "$HOME\.gdvm\bin;$env:Path"
```

For future sessions, put `%USERPROFILE%\.gdvm\bin` ahead of other Godot installations in your user `Path`. Run `gdvm --setup-shim` again after upgrading gdvm to refresh the Windows launcher.

If your shell can't find `gdvm` immediately after installation, open a new terminal and retry the setup commands.

## Install an editor

1. Run `gdvm` and press **Tab** to open **Available Releases**.
2. Press **m** to cycle through all builds, Standard, and .NET/Mono. For a C# project, choose .NET/Mono.
3. Press **/**, type a version such as `4.5`, and press **Enter** to search. Select a build with **↑** or **↓** and press **i** to install it.
4. Once the installation finishes, press **g** to make that editor your default. If you plan to export a game, press **t** to install the matching export templates.

![Available Releases filtered to .NET/Mono, with 4.5.1 ready to install and 4.5 missing its export templates](docs/screenshots/available.png)

The **Build inspector** shows the full build ID and where its files go. In this example, the `-mono` suffix distinguishes the .NET build from the Standard build of the same release.

Press **Esc** to clear the search and edition filters. Press **p** to include beta, release candidate, and development builds. If a request fails, **a** opens the activity log and **f** retries the release list after you close the log with **Esc**.

## Pin a project to a Godot version

Suppose you use Godot 4.5 for new games, but your Harbor project still needs 4.4.1. Leave 4.5 as your global default and open gdvm from Harbor's root directory.

```sh
cd ~/games/harbor
gdvm
```

On **Installed**, select `4.4.1-stable` and press **l** (lowercase L). gdvm writes the build ID to `.godot-version` in the directory shown at the top of the screen. Press **q** to quit, then check the version and open the project.

```sh
godot --version
godot --path . --editor
```

The launcher looks for `.godot-version` in the current directory, then in each parent directory. The nearest file wins. If there's no pin, the launcher uses your global default. It passes arguments and exit codes through to Godot.

Commit `.godot-version` to share the pin with your team. Each developer needs to install that build locally. If the pinned build is missing, the launcher stops with an error. Remove the file when the project can use the parent directory's pin or your global default again.

## Manage installed builds

| On the Installed tab | What happens |
| --- | --- |
| **r** · Register | Give a local build an ID, enter the path to its executable, and optionally supply a template directory. Use an ID ending in `-mono` for .NET builds. |
| **v** · Verify | Check installed files and any remaining download archives against the SHA-512 hashes recorded at installation or registration. This works offline. |
| **c** · Clear cache | Review and confirm deletion of downloaded Godot ZIP and TPZ archives. Installed editors and templates stay in place. |
| **d** · Remove | Confirm removal of a managed editor or unregister a custom build. Custom files, templates, downloads, and project pins stay in place. Removing the default also clears the global selection. |

Before extracting an official download, gdvm checks it against the release's `SHA512-SUMS.txt`. It checks cached archives again before reuse. For custom builds, verification tells you whether the files have changed since registration.

## Settings

Press **Tab** until you reach **Settings**. Click a field or use **↑** and **↓** to edit it. Press **Enter** or **Esc** to leave the field, then **s** to save to `~/.gdvm/config.toml`.

![Settings on Linux showing the editor, cache, and template directories and confirming the Godot launcher is on PATH](docs/screenshots/settings.png)

- **Directories.** Enter an absolute path or a path starting with `~/`. Clear a field to restore its default. Changing the versions directory switches both gdvm and the launcher to that library. Existing files stay where they are.
- **Export templates.** gdvm uses Godot's platform-specific `export_templates` directory by default. If you choose another location, configure Godot separately. Previously installed templates keep their recorded paths.
- **GitHub access.** gdvm caches release lists for an hour and can use older data if a request fails. If you hit API rate limits, set `GITHUB_TOKEN` in your environment. It takes precedence over the masked token field, which saves the token in plain text.
- **Launcher.** If `godot --version` reports an unexpected build, check the **Godot shim** status and the project pin. Press **h** to recreate the launcher. Repair leaves your `PATH` unchanged.

## Development

See the [development and release guide](docs/development.md) for building from source, running tests, and publishing a release.

## Powered by

[![Rust](https://img.shields.io/badge/Rust-24292f?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Ratatui](https://img.shields.io/badge/Ratatui-262626?logo=ratatui&logoColor=white)](https://ratatui.rs/)
[![Crossterm](https://img.shields.io/badge/Crossterm-30556b)](https://crates.io/crates/crossterm)
[![Tokio](https://img.shields.io/badge/Tokio-463b70)](https://tokio.rs/)
[![cargo-dist](https://img.shields.io/badge/cargo--dist-365849)](https://opensource.axo.dev/cargo-dist/)
