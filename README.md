# gdvm

[![Release workflow](https://github.com/sxmxc/gdvm/actions/workflows/release.yml/badge.svg)](https://github.com/sxmxc/gdvm/actions/workflows/release.yml)
[![Latest release](https://img.shields.io/github/v/release/sxmxc/gdvm?label=latest)](https://github.com/sxmxc/gdvm/releases/latest)

**gdvm** is a terminal app for managing Godot editors and export templates. Install several versions side by side, pick a default, and pin projects that need a different version. Open **Projects** to launch a registered project from anywhere.

Run `gdvm`, select an installed editor with **↑** or **↓**, and press **Enter** to launch it. The selection shows which project will open. Press **P** for full paths and verification details.

![Installed tab showing Godot 4.4.1 active for the Harbor project and 4.5 set as the global default](docs/screenshots/installed.png)

The **▸** pointer and highlighted row mark your selection. **cwd** identifies the working directory. **Global** shows the default editor. In the example above, Harbor uses Godot 4.4.1 while the global default is 4.5.

## Install gdvm

The [latest release](https://github.com/sxmxc/gdvm/releases/latest) includes installers, binaries, and checksums. See [all releases](https://github.com/sxmxc/gdvm/releases) for older versions.

> Direct launching and the optional `godot` command in Settings require v0.3.0 or later. If you have v0.2.0, upgrade or [build from source](docs/development.md).

### Windows

Download the x64 Windows ZIP from the [latest release](https://github.com/sxmxc/gdvm/releases/latest), extract it, and open `gdvm.exe`. To work on a specific project, select it in **Projects** and press **o**.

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
3. Press **/**, type a version such as `4.5`, and press **Enter** to search. Press **Enter** on an available build to review its downloads and free space.
4. The editor is selected initially. Use **Tab** and **Space** or click to add export templates. Press **y** to install or add to the queue.
5. Once the editor is installed, press **Enter** to launch it. Use **t** to get or compare templates later.

If the current folder or one of its parents contains `project.godot`, gdvm opens the nearest project in the editor. Otherwise, Godot opens its Project Manager. You can quit gdvm with **q** and keep working in Godot. You can also launch another editor while the first starts. If an editor exits with an error, press **a** to see the executable path, exit status and any captured stderr. A running notification means the process was still running after three seconds. It does not guarantee the editor window opened.

![Available Releases with Standard and .NET editors](docs/screenshots/available.png)

### Check for Godot updates

1. On **Installed**, select a working official build and press **U** (Shift+u). The updates dialog lists candidates from the local catalog when available. Press **f** in the updates dialog to refresh it. A stale or incomplete catalog can miss releases.
2. Choose a build for the same platform, edition and channel. Stable builds show separate patch, minor and major choices. RC, Beta and DEV builds stay in their respective channels. Each choice shows the newest matching build you haven’t installed. Check compatibility before switching a project to a new series.
3. Press **n** to read release notes and **Esc** to return. Press **Enter** to review known pinned projects and projects that follow the global default.
4. Press **y** to review components and disk space. Export templates and **Make global default after install** are optional. Press **y** again to queue the installation.

The original editor and all pins stay in place. To move a specific project, use **l** on **Projects** after installation. If you request a new default, gdvm waits for all selected components to succeed. Cancellation or failure drops that request. A later default selection takes precedence. After a retry, use **g** on **Installed** to set the default manually.

### Manage downloads

The total excludes verified cache hits and shared queue items. Allow additional space for extraction. gdvm checks the cache, editor and template destinations separately and checks space again during installation.

Keep browsing, launch an installed editor or add more versions. To add templates to a queued editor, select its row in Available Releases and press **i**. A progress row appears above the footer while work is pending. Press **D** (Shift+d) or click the row to open **Downloads**. Use the arrows or mouse to select an item, **x** to cancel, **r** to retry a failure, **c** to clear installed and cancelled rows, and **Esc** to return. Press **a** outside the dialog for Activity.

![Downloads with an active editor and queued templates](docs/screenshots/downloads.png)

gdvm installs one component at a time. A failed editor blocks its templates until you retry the editor. Other builds continue. If only templates fail, the editor remains usable. Cancellation keeps verified archives and waits for safe cleanup. You can confirm cancellation of unfinished work with **q** or **Ctrl+C**, or keep downloading. The queue lasts for this session. Launched editors keep running.

**Retry an interrupted download.** Press **D**, select the failed item and press **r**. During the same session, gdvm can reuse downloaded bytes if the server confirms the same file with a strong ETag and returns the exact remaining byte range. Otherwise gdvm restarts from the beginning. It checks the full archive against the release’s SHA-512 checksum before adding it to the cache. Use **x** to discard a retained partial download. Quitting also removes partial files.

**Limit bandwidth.** In **Settings → Downloads**, enter a whole number in **Download limit (KiB/s)** and press **s**. For example, `2048` limits archive downloads to 2 MiB/s. Saving changes the active transfer and later downloads. Clear the field or enter `0` to restore unlimited speed, the default. Cache checks and extraction run at full speed.

### Manage projects

Press **Tab** twice from Installed. Use **/** to search names or paths, **Esc** to reset, and **f** to refresh discovery, pins and editor health.

![Projects with a missing editor and several ready projects](docs/screenshots/projects.png)

| On Projects | Action |
| --- | --- |
| **r** | Enter a directory or a `project.godot` path. Check the detected project and confirm registration. |
| **Enter** | Open with the resolved editor, review a missing editor installation, choose an editor if none is configured, or locate a missing project (**L** also locates it). |
| **g** | Run the game directly in its own folder using the resolved engine. Use **Enter** to set up a missing editor. |
| **w** | Open once with a different installed editor. Pins and the global default stay unchanged. |
| **l** / **u** | Choose and confirm a pin at the project root, or remove just that root’s pin. |
| **t** | Install or compare export templates for the resolved official editor. |
| **o** | Set gdvm’s working directory to this project and switch to Installed. |
| **Shift+O** | Open the folder in Explorer, Finder or the Linux file manager. This action moved from **o** in v0.9.0. |
| **H** | Restore the directory where gdvm started. Also works on Installed and Available Releases. |
| **P** | Inspect full paths. |
| **R** | Register a missing custom editor, including one with an official-looking ID. |
| **d** | Forget and exclude this path from discovery. Register again with **r** to restore it. Files and Godot’s list stay unchanged. |

The header shows gdvm’s active directory. After **o** or **H**, gdvm reads the nearest `.godot-version` again and selects the matching installed editor when available. Projects without a pin use the global default. On Installed, **l** writes a pin in the active directory and **u** removes only that directory’s pin. Switching directories leaves pins, your shell, running scans, queued downloads and pending launches unchanged. It never starts an editor.

**o** also works in a headless terminal. **Shift+O** leaves the active directory unchanged and appears when gdvm detects a desktop opener. WSL can use Explorer with Windows interop and `wslpath`.

Press **P** for full paths and launch history. **Last launch through GDVM** shows the most recent successful editor or game start for that registered project, in UTC. It stays **Unknown** until gdvm sees a clean exit or the process passes its three-second startup check. Quitting gdvm before either event leaves the time unchanged. Discovery, cancelled setup and failed starts leave history unchanged. History is local to the canonical project path in `~/.gdvm/projects.toml`. Forgetting a project removes its history.

Resolution starts at the selected project’s root, follows the nearest parent pin, then uses the global default if there is no pin. Removing a root pin can reveal a parent pin. Compatibility hints can trigger a warning about a major/minor difference or a .NET requirement. They never choose an exact version or write a pin.

For a missing official editor, **Enter** checks the exact build and edition. Review the components and automatic launch checkbox before confirming. Press **P** to inspect destinations and available disk space. Projects can share the same download. Each requested launch waits for its selected components. A failure, cancellation or changed requirement cancels that launch. Use **Enter** again after recovery. Missing templates alone never prevent editing.

![Project setup with export templates and automatic launch selected](docs/screenshots/setup.png)

[Browse the terminal walkthrough](docs/screenshots/workflows.md) for registration, retry and compact layouts.

### Choose discovery sources

In **Settings**, press **j**. Use **Tab** and **Space** for discovery preferences. Press **a** to add a directory, **d** to remove the selected root, or **f** to rescan saved roots. Return with **Esc**, then **s** to save or **d** to discard. Scans stop at project boundaries and skip generated directories, symbolic links and Windows junctions. Register nested demos explicitly.

- gdvm reads [Godot 4 project lists](https://github.com/godotengine/godot/blob/4.5/editor/project_manager/project_list.cpp) in `projects.cfg` and [Godot 3 project entries](https://github.com/godotengine/godot/blob/3.x/editor/project_manager.cpp) in `editor_settings*.tres`. It never writes to either.
- gdvm checks [Godot’s data and settings directories](https://docs.godotengine.org/en/stable/tutorials/io/data_paths.html#editor-data-paths), including Linux XDG overrides, standard Flatpak locations and discoverable `editor_data` beside known editors. Use **r** for other portable installations, custom paths or unsupported registry formats. Opening folders requires a desktop file manager.
- Starting inside a project or subfolder makes the nearest project available for the session. By default, launching or pinning it remembers it. Disable this in Project discovery if you prefer manual registration.
- Preferences live in `~/.gdvm/config.toml`. Registrations, discovery sources and exclusions live in `~/.gdvm/projects.toml`. Removing a scan root drops entries known only through it. Disconnected projects remain listed. If the registry is malformed, repair it and restart before saving registrations.

### Navigate projects and builds

Press **Space** on a project or build to see actions for that row. Use **Ctrl+P** to search across the current view, including global commands. The selected item’s commands appear first. Use **↑** and **↓** to choose, **Enter** or a click to run, and **Esc** to return to the same row. Forget, delete, unregister and default changes still require confirmation.

![Command search with Café Racer selected](docs/screenshots/palette.png)

| Keys | Action |
| --- | --- |
| **Tab** / **Shift+Tab** | Switch views. **←** and **→** work too. |
| **↑** / **↓** | Select a row and update the inspector. You can also click a row or use the mouse wheel. |
| **PgUp** / **PgDn** | Move one page at a time. |
| **Home** / **End** | Jump to the first or last matching build. |
| **n** | Read cached release notes on Available Releases. Scroll with **↑** / **↓** or **PgUp** / **PgDn**. Press **b** to open the GitHub release page in a browser. Older caches may lack notes until you refresh with **f**. |
| **p** | Switch between Stable, RC (release candidate), Beta and DEV (development builds). The table count reflects the visible builds. |
| **P** (Shift+p) | Show full editor, template, and pin paths. Scroll with **↑** and **↓**. |
| **Ctrl+P** | Search commands for the current tab. Select with **↑** / **↓**, run with **Enter**, or return with **Esc**. The palette shows the shortcut and explains unavailable actions. Confirmation prompts still apply. |
| **F** | Combine status filters and choose a sort order. |
| **`*`** | Toggle a favorite. A heart marks favorites in both lists. |
| **S** | Review storage and remove individual components. |
| **Esc** | Dismiss a notification or reset the current tab’s search, edition, filters and sort order. |
| **?** | Show keyboard shortcuts. Press **Esc** to return. |
| **a** | Open recent activity and errors. Scroll with **↑** and **↓**, then press **Esc** to return. |

Installed and Available Releases keep separate searches, filters and sorting for the session. By default, Installed lists official versions oldest first, followed by custom IDs in alphabetical order. Available Releases shows the newest versions first. Standard comes before .NET for the same version.

Press **F**, move with **↑** / **↓**, and press **Space** to toggle a filter or select a sort order. Press **Enter** to apply, **r** to reset the choices in the dialog or **Esc** to cancel. Filters combine with **/** search and **m** edition. The selection follows the build ID while it still matches.

- Filter by installed, missing templates, available updates, custom, favorite or no known project references. Updates use cached catalogs. Use **U**, then **f**, to refresh a channel.
- **No known project references** checks the current pin, known projects’ pins and projects following the global default. Incomplete scans and unreadable projects leave usage unknown and exclude those builds. Unregistered projects elsewhere can still depend on an editor.
- Sort by newest version, latest installation or registration, last successful gdvm launch, or largest disk usage. Unknown values sort last. Older registrations may lack installation dates. Favorites and successful editor and game launches are recorded by build ID in `~/.gdvm/builds.json`. Build history starts with v0.8.0.

gdvm fetches the release history in the background when you browse a channel. Searches include older pages. If a refresh fails, gdvm shows cached results when available. An **Incomplete catalog** warning means some pages may be missing. Press **f** in **Available Releases** to retry and **a** for details.

## Pin a project to a Godot version

Select an installed editor and press **g** to compare the current and proposed global defaults. Press **y** to confirm or **Esc** to cancel. On **Projects**, **g** runs the selected game. For example, you might use Godot 4.5 for most projects but need 4.4.1 for Harbor.

1. In **Projects**, select Harbor and press **o**.
2. On **Installed**, select `4.4.1-stable` and press **l** (**Pin here**, lowercase L). Check the exact `.godot-version` destination and press **y** to write the pin.
3. Press **Enter** to open Harbor. The next time you run gdvm from this folder or a subfolder, it highlights 4.4.1.

The nearest `.godot-version` takes precedence over your global default. You can still launch another editor without changing the pin. Press **u** and confirm to remove this folder's pin and use the parent folder's pin or the global default again. For an inherited pin, open gdvm in the source directory shown under **P** to remove it.

If the header marks a project pin **MISSING**, launching the labeled fallback leaves the pin and global default unchanged.

- Press **k** to check the exact pinned release on GitHub, regardless of the selected channel. When a matching editor is available for your platform and edition, **k** opens its download confirmation. Review the destination and press **y** to install.
- If the check fails or the release lacks a matching download, press **k** to retry. Press **a** for error details.
- For a custom build, press **r** to register the local executable with the pinned ID filled in. This also works for custom IDs that look like official versions.

Commit `.godot-version` to share the pin with your team. Each developer needs to install that build locally.

## Manage installed builds

| On the Installed tab | What happens |
| --- | --- |
| **U** · Updates | Review matching releases, read notes and install a new editor side by side. |
| **j** · Pinned projects | Inspect known local and inherited pins and jump to a project. A **+** indicates partial results. Default-only users are excluded. |
| **f** · Refresh | Rescan the library after restoring a manifest, editor or template directory. |
| **t** · Export templates | Review a download to install missing templates or compare existing files with an official archive. |
| **r** · Register custom | Add an editor you already have on disk. |
| **v** · Verify | Check installed files and any remaining download archives against the SHA-512 hashes recorded at installation or registration. This works offline. |
| **c** · Clear cache | Review and confirm deletion of downloaded Godot ZIP and TPZ archives. Installed editors and templates stay in place. |
| **d** · Remove | Confirm removal of a managed editor or unregister a custom build. Custom files and pins stay in place. Templates and downloads stay unless you select them. Review affected projects before confirming. Removing the default also clears the global selection. |

Before extracting an official download, gdvm checks it against the release's `SHA512-SUMS.txt`. It checks cached archives again before reuse. For custom builds, verification tells you whether the files have changed since registration.

### Review storage and clean up files

On Installed or Available Releases, press **S**. Select an editor, template directory, ZIP or TPZ to see its size and the total for that version. Press **Enter** to review the full path, estimated savings and known projects. Use **↑** / **↓** to scroll. Press **y** to confirm or **Esc** to cancel. After cleanup, Activity shows the file bytes removed. Filesystem compression and shared blocks can affect the change in free space.

- When removing an editor with **d**, press **t** to include templates, **z** for the editor ZIP or **p** for the template TPZ. Each available option starts unchecked.
- An orphan has no corresponding editor in this library. gdvm retains template receipts when you remove an editor. Older leftover directories without receipts are protected. Shared and unmanaged files stay in place. Cleanup checks the selected files again before deleting them.
- To delete each verified archive after a successful installation, turn on **Delete archive after install** with **x** in Settings and press **s**. This is off by default. Reinstalling without a cached archive requires a new download.

### Investigate an unavailable editor

Select a row marked **Bad manifest**, **Missing editor** or **Unavailable**. Press **P** for the path and error. Restore the original manifest or executable, check permissions, then press **f** in Installed. Other editors remain usable. gdvm blocks launching or selecting an unusable editor as a default or pin. Removal requires a readable, matching registration or evidence of a managed installation.

### Check or recover export templates

Selection details show template status for installed editors in both views. **Installed** means the directory passed lightweight checks. Use **v** for a full SHA-512 check. **Unmanaged** means gdvm has no verification record for existing files.

Press **t** on an official editor and review the confirmation. gdvm installs templates if the destination is missing. If the directory exists, gdvm compares its contents with the verified official archive and records a match without replacing your files. If files differ, use **P** to check the location, move the directory aside yourself, then press **f** and **t** in Installed to reinstall. Keep your backup until you have checked the result. Custom builds keep their local template paths and verification baselines.

### Register a custom build

Press **r** on **Installed**. Give the build a unique ID, enter the path to its executable, and optionally supply an export template directory. Use an ID ending in `-mono` for a .NET build.

![Register custom build with the studio-nightly version ID](docs/screenshots/register.png)

In a dialog, **Tab** and **Shift+Tab** move between fields and buttons. **←** and **→** move the caret in text fields and switch focus on buttons. Press **Enter** to submit a field or activate the focused button. **Esc** cancels. Confirmation dialogs start on **Cancel**. Press **y** to confirm or **n** to cancel.

## Settings

Open **Settings** with **Tab**. Click a category or use **1** Appearance, **2** Projects, **3** Directories, **4** Downloads, **5** GitHub or **6** Integration. While editing text, press **Enter** or **Esc** before using shortcuts.

### Appearance

Use **↑** and **↓** to move between Layout and Theme. Click a selector or press **Enter** or **Space** to open it. Select with the arrows and **Enter**, or click an option. The sample table changes immediately. Switch tabs to try the draft on your own projects.

- **Split** keeps a bordered table beside the selection. At 80 columns the source moves into the inspector.
- **Stacked** uses the full width for rows and puts a short selection summary underneath.

| Split · Nord | Stacked · Nord |
| --- | --- |
| [![Split projects](docs/screenshots/split.png)](docs/screenshots/split.png) | [![Stacked projects](docs/screenshots/stacked.png)](docs/screenshots/stacked.png) |
| [![Split preview](docs/screenshots/settings.png)](docs/screenshots/settings.png) | [![Stacked preview](docs/screenshots/stacked-settings.png)](docs/screenshots/stacked-settings.png) |

Layout and theme are independent. **s** saves all categories to `~/.gdvm/config.toml`. **d** discards the draft and restores the saved appearance. New installations use `layout = "split"` and `theme = "terminal"`. Existing files without `layout` use Split and keep the saved theme. Selecting Stacked saves `layout = "stacked"`. Resizing keeps the selected layout.

### Downloads

In **Settings → Downloads**, press **p** to choose the channel gdvm opens on startup. The default is **Stable**. Choose **DEV** to try development builds. Only releases with a matching editor for your platform and edition appear. Some development builds have no matching export templates. The install dialog marks those templates unavailable and you can still install the editor.

### Themes

In **Settings**, press **t** to preview each theme and **s** to save your choice. **Terminal** is the default and uses your terminal’s own colors. **Nord** has rounded corners. All other themes use square corners.

Select a preview to see it at full size.

| Terminal | Nord |
| --- | --- |
| [![Projects in the Terminal theme](docs/screenshots/themes/terminal.png)](docs/screenshots/themes/terminal.png) | [![Projects in the Nord theme](docs/screenshots/themes/nord.png)](docs/screenshots/themes/nord.png) |

| Light | Tokyo Night |
| --- | --- |
| [![Projects in the Light theme](docs/screenshots/themes/light.png)](docs/screenshots/themes/light.png) | [![Projects in the Tokyo Night theme](docs/screenshots/themes/tokyo-night.png)](docs/screenshots/themes/tokyo-night.png) |

| Gruvbox | Dracula |
| --- | --- |
| [![Projects in the Gruvbox theme](docs/screenshots/themes/gruvbox.png)](docs/screenshots/themes/gruvbox.png) | [![Projects in the Dracula theme](docs/screenshots/themes/dracula.png)](docs/screenshots/themes/dracula.png) |

| Solarized Dark | Solarized Light |
| --- | --- |
| [![Projects in the Solarized Dark theme](docs/screenshots/themes/solarized-dark.png)](docs/screenshots/themes/solarized-dark.png) | [![Projects in the Solarized Light theme](docs/screenshots/themes/solarized-light.png)](docs/screenshots/themes/solarized-light.png) |

### Run Godot from a terminal

If you use Godot in scripts or from another editor, turn on **Enable godot shim command** in **Settings**. It's off by default. You can always launch an editor directly from gdvm.

1. On **Installed**, select your preferred editor and press **g**, then confirm the global default with **y**.
2. In **Settings → Integration**, press **g** to toggle **Enable godot shim command**, then **s** to save. If another `godot` command is on your PATH, gdvm asks before continuing.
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
