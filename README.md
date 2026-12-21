# gdvm

[![Release workflow](https://github.com/sxmxc/gdvm/actions/workflows/release.yml/badge.svg)](https://github.com/sxmxc/gdvm/actions/workflows/release.yml)
[![Latest release](https://img.shields.io/github/v/release/sxmxc/gdvm?label=latest)](https://github.com/sxmxc/gdvm/releases/latest)

**gdvm** is a terminal app for managing Godot editors and export templates. Install several versions side by side, pick a default, and pin projects that need a different version.

Run `gdvm`, select an installed editor with **↑** or **↓**, and press **Enter** to launch it. The **Build inspector** shows the selected editor, its file locations, and the actions you can take.

![Installed tab showing Godot 4.4.1 active for the Harbor project and 4.5 set as the global default](docs/screenshots/installed.png)

The arrow **▶** marks your selection. The star **★** marks the project pin. In the example above, Harbor uses Godot 4.4.1 while the global default is 4.5.

## Install gdvm

The [latest release](https://github.com/sxmxc/gdvm/releases/latest) includes installers, binaries, and checksums. See [all releases](https://github.com/sxmxc/gdvm/releases) for older versions.

> Direct launching and the optional `godot` command in Settings require v0.3.0 or later. If you have v0.2.0, upgrade or [build from source](docs/development.md).

### Windows

Download the x64 Windows ZIP from the [latest release](https://github.com/sxmxc/gdvm/releases/latest), extract it, and open `gdvm.exe`. To work on a specific project, open a terminal in the project folder and run `gdvm.exe` using its full path.

### Linux and macOS

On x86-64 Linux and Intel or Apple Silicon Macs, run the following in your terminal.

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sxmxc/gdvm/releases/latest/download/gdvm-installer.sh | sh
```

Open a new terminal and run `gdvm`.

From a local checkout with a built binary, run `./target/release/gdvm` or `./target/debug/gdvm` directly.

### Update gdvm

If you used the shell or PowerShell installer, close gdvm and run `gdvm-update` in a terminal. The [cargo-dist updater](https://axodotdev.github.io/cargo-dist/book/reference/config.html#install-updater) checks for a newer gdvm release and installs it. Your Godot editors and project pins stay in place.

If you downloaded the Windows ZIP, extract the [latest Windows release](https://github.com/sxmxc/gdvm/releases/latest) and replace `gdvm.exe`. Open gdvm after upgrading to refresh the optional `godot` command.

## Install and launch an editor

1. Run `gdvm` and press **Tab** to open **Available Releases**.
2. Press **m** to cycle through all builds, Standard, and .NET/Mono. For a C# project, choose .NET/Mono.
3. Press **/**, type a version such as `4.5`, and press **Enter** to search. Press **Enter** on an available build to review the archive size and free space, then **y** to install it.
4. Once the installation finishes, press **Enter** again or click **Launch**. Press **t** to review the matching export template download and **y** to confirm.

If the current folder or one of its parents contains `project.godot`, gdvm opens the nearest project in the editor. Otherwise, Godot opens its Project Manager. You can quit gdvm with **q** and keep working in Godot.

![Available Releases filtered to .NET/Mono, with 4.5.1 ready to install and 4.5 missing its export templates](docs/screenshots/available.png)

Here the selected build is `4.5.1-stable-mono`. The `-mono` suffix identifies the .NET edition. The inspector shows whether export templates are installed or missing.

### Navigate the release table

| Keys | Action |
| --- | --- |
| **Tab** / **Shift+Tab** | Switch views. **←** and **→** work too. |
| **↑** / **↓** | Select a row and update the inspector. You can also click a row or use the mouse wheel. |
| **PgUp** / **PgDn** | Move one page at a time. |
| **Home** / **End** | Jump to the first or last matching build. |
| **p** | Switch between Stable, RC (release candidate), and Beta. The tab count covers both editions of the selected channel. |
| **P** (Shift+p) | Show full editor, template, and pin paths. Scroll with **↑** and **↓**. |
| **Esc** | Dismiss a notification or clear the search and edition filters. |
| **?** | Show keyboard shortcuts. Press **Esc** to return. |
| **a** | Open recent activity and errors. Scroll with **↑** and **↓**, then press **Esc** to return. |

Installed and Available Releases keep separate searches and edition filters. If the release list fails to load, press **f** in **Available Releases** to try again.

## Pin a project to a Godot version

Select an installed editor and press **g** (**Default**) to make it the default selection. For example, you might use Godot 4.5 for most projects but need 4.4.1 for Harbor.

1. Open gdvm from Harbor's project folder.
2. On **Installed**, select `4.4.1-stable` and press **l** (**Pin here**, lowercase L). Check the exact `.godot-version` destination and press **y** to write the pin.
3. Press **Enter** to open Harbor. The next time you run gdvm from this folder or a subfolder, it highlights 4.4.1.

The nearest `.godot-version` takes precedence over your global default. You can still launch another editor without changing the pin. Press **u** and confirm to remove this folder's pin and use the parent folder's pin or the global default again. For an inherited pin, open gdvm in the source directory shown in the header to remove it.

If the header marks a project pin **MISSING**, launching the labeled fallback leaves the pin unchanged. For a missing custom build, **r** opens registration with its ID filled in.

Commit `.godot-version` to share the pin with your team. Each developer needs to install that build locally.

## Manage installed builds

| On the Installed tab | What happens |
| --- | --- |
| **r** · Register custom | Add an editor you already have on disk. |
| **v** · Verify | Check installed files and any remaining download archives against the SHA-512 hashes recorded at installation or registration. This works offline. |
| **c** · Clear cache | Review and confirm deletion of downloaded Godot ZIP and TPZ archives. Installed editors and templates stay in place. |
| **d** · Remove | Confirm removal of a managed editor or unregister a custom build. Custom files, templates, downloads, and project pins stay in place. Removing the default also clears the global selection. |

Before extracting an official download, gdvm checks it against the release's `SHA512-SUMS.txt`. It checks cached archives again before reuse. For custom builds, verification tells you whether the files have changed since registration.

### Register a custom build

Press **r** on **Installed**. Give the build a unique ID, enter the path to its executable, and optionally supply an export template directory. Use an ID ending in `-mono` for a .NET build.

![Register custom build with the nightly executable entered and the Register button focused](docs/screenshots/register.png)

In a dialog, **Tab** and **Shift+Tab** move between fields and buttons. **←** and **→** move the caret in text fields and switch focus on buttons. Press **Enter** to submit a field or activate the focused button. **Esc** cancels. Confirmation dialogs start on **Cancel**. Press **y** to confirm or **n** to cancel.

## Settings

Open **Settings** with **Tab**. Press **p** to choose the channel gdvm opens on startup. The default is **Stable**.

Click a field or use **↑** and **↓** to edit it. Press **Enter** or **Esc** to leave the field. Drafts survive view changes. Press **s** to save all changes to `~/.gdvm/config.toml` or **d** to discard them.

![Settings with Enable godot command turned off and the default Linux directories](docs/screenshots/settings.png)

### Themes

In **Settings**, press **t** to preview each theme and **s** to save your choice. **Terminal** is the default and uses your terminal’s own colors. **Nord** has rounded corners. All other themes use square corners.

Select a preview to see it at full size.

| Terminal | Nord |
| --- | --- |
| [![Installed editors in the Terminal theme](docs/screenshots/themes/terminal.png)](docs/screenshots/themes/terminal.png) | [![Installed editors in the Nord theme](docs/screenshots/themes/nord.png)](docs/screenshots/themes/nord.png) |

| Light | Tokyo Night |
| --- | --- |
| [![Installed editors in the Light theme](docs/screenshots/themes/light.png)](docs/screenshots/themes/light.png) | [![Installed editors in the Tokyo Night theme](docs/screenshots/themes/tokyo-night.png)](docs/screenshots/themes/tokyo-night.png) |

| Gruvbox | Dracula |
| --- | --- |
| [![Installed editors in the Gruvbox theme](docs/screenshots/themes/gruvbox.png)](docs/screenshots/themes/gruvbox.png) | [![Installed editors in the Dracula theme](docs/screenshots/themes/dracula.png)](docs/screenshots/themes/dracula.png) |

| Solarized Dark | Solarized Light |
| --- | --- |
| [![Installed editors in the Solarized Dark theme](docs/screenshots/themes/solarized-dark.png)](docs/screenshots/themes/solarized-dark.png) | [![Installed editors in the Solarized Light theme](docs/screenshots/themes/solarized-light.png)](docs/screenshots/themes/solarized-light.png) |

### Run Godot from a terminal

If you use Godot in scripts or from another editor, turn on **Enable godot shim command** in **Settings**. It's off by default. You can always launch an editor directly from gdvm.

1. On **Installed**, select your preferred editor and press **g** to set a global default.
2. In **Settings**, press **g** to toggle **Enable godot shim command**, then **s** to save. If another `godot` command is on your PATH, gdvm asks before continuing.
3. Open a new terminal in your project folder and run `godot --version`. To open the project, run `godot --editor`.

The command uses the nearest `.godot-version` or, if there's no pin, your global default. A missing pinned build produces an error. Arguments and exit codes pass through to Godot.

gdvm puts the command in `.gdvm/bin` under your home directory. It updates your user PATH on Windows or your shell startup files on Linux and macOS. To undo this, clear the checkbox and save. gdvm removes its own command and PATH changes. Reopen your terminal for the change to take effect.

### Directories and GitHub access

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
