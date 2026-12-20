# gdvm

[![Release workflow](https://github.com/sxmxc/gdvm/actions/workflows/release.yml/badge.svg)](https://github.com/sxmxc/gdvm/actions/workflows/release.yml)
[![Latest release](https://img.shields.io/github/v/release/sxmxc/gdvm?label=latest)](https://github.com/sxmxc/gdvm/releases/latest)

**gdvm** is a terminal app for managing Godot editors and export templates. Install several versions side by side, pick a default, and pin projects that need a different version.

Run `gdvm`, select an installed editor, and press **Enter** to launch it.

![Installed tab showing Godot 4.4.1 active for the Harbor project and 4.5 set as the global default](docs/screenshots/installed.png)

## Install gdvm

The [latest release](https://github.com/sxmxc/gdvm/releases/latest) includes installers, binaries, and checksums. See [all releases](https://github.com/sxmxc/gdvm/releases) for older versions.

> Launching editors directly from gdvm requires v0.3.0 or later. If you have v0.2.0, upgrade or [build from source](docs/development.md).

### Windows

Download the x64 Windows ZIP from the [latest release](https://github.com/sxmxc/gdvm/releases/latest), extract it, and open `gdvm.exe`. To work on a specific project, open a terminal in the project folder and run `gdvm.exe` using its full path.

### Linux and macOS

On x86-64 Linux and Intel or Apple Silicon Macs, run the following in your terminal.

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sxmxc/gdvm/releases/latest/download/gdvm-installer.sh | sh
```

Open a new terminal and run `gdvm`.

## Install and launch an editor

1. Run `gdvm` and press **Tab** to open **Available Releases**.
2. Press **m** to cycle through all builds, Standard, and .NET/Mono. For a C# project, choose .NET/Mono.
3. Press **/**, type a version such as `4.5`, and press **Enter** to search. Select a build with **↑** or **↓** and press **i** to install it.
4. Once the installation finishes, press **Enter** or click **Launch editor**. Press **t** if you also need the matching export templates.

If the current folder or one of its parents contains `project.godot`, gdvm opens the nearest project in the editor. Otherwise, Godot opens its Project Manager. You can quit gdvm with **q** and keep working in Godot.

![Available Releases filtered to .NET/Mono, with 4.5.1 ready to install and 4.5 missing its export templates](docs/screenshots/available.png)

The **Build inspector** shows the full build ID and where its files go. In this example, the `-mono` suffix distinguishes the .NET build from the Standard build of the same release.

Press **Esc** to clear the search and edition filters. Press **p** to include beta, release candidate, and development builds. If a request fails, **a** opens the activity log and **f** retries the release list after you close the log with **Esc**.

## Pin a project to a Godot version

Press **g** on an installed editor to make it the default selection. For example, you might use Godot 4.5 for most projects but need 4.4.1 for Harbor.

1. Open gdvm from Harbor's project folder.
2. On **Installed**, select `4.4.1-stable` and press **l** (lowercase L). gdvm writes the build ID to `.godot-version` in the folder shown at the top of the screen.
3. Press **Enter** to open Harbor. The next time you run gdvm from this folder or a subfolder, it highlights 4.4.1.

The nearest `.godot-version` takes precedence over your global default. You can still launch another editor without changing the pin. Remove the file to use the parent folder's pin or the global default again.

Commit `.godot-version` to share the pin with your team. Each developer needs to install that build locally.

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

![Settings on Linux showing the editor, cache, and export template directories](docs/screenshots/settings.png)

- **Directories.** Enter an absolute path or a path starting with `~/`. Clear a field to restore its default. Changing the versions directory switches gdvm to that library. Existing files stay where they are.
- **Export templates.** gdvm uses Godot's platform-specific `export_templates` directory by default. If you choose another location, configure Godot separately. Previously installed templates keep their recorded paths.
- **GitHub access.** gdvm caches release lists for an hour and can use older data if a request fails. If you hit API rate limits, set `GITHUB_TOKEN` in your environment. It takes precedence over the masked token field, which saves the token in plain text.

## Development

See the [development and release guide](docs/development.md) for building from source, running tests, and publishing a release.

## Powered by

[![Rust](https://img.shields.io/badge/Rust-24292f?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Ratatui](https://img.shields.io/badge/Ratatui-262626?logo=ratatui&logoColor=white)](https://ratatui.rs/)
[![Crossterm](https://img.shields.io/badge/Crossterm-30556b)](https://crates.io/crates/crossterm)
[![Tokio](https://img.shields.io/badge/Tokio-463b70)](https://tokio.rs/)
[![cargo-dist](https://img.shields.io/badge/cargo--dist-365849)](https://opensource.axo.dev/cargo-dist/)
