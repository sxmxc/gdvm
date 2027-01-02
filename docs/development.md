# Working on gdvm

Install Rust and [just](https://just.systems). From the repository root, run `just` to list the available recipes.

| Command | What it does |
| --- | --- |
| `just dev` or `just run` | Open the terminal interface from source |
| `just check` | Check formatting and run Clippy with warnings treated as errors |
| `just test` | Run the Rust tests |
| `just install-local` | Install gdvm with Cargo |

## Validate a change

Run the following checks from the repository root.

```sh
cargo fmt --all -- --check
cargo check --all-targets
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo build --release
```

The Rust tests use temporary libraries, local archives, Ratatui's test backend and a loopback HTTP server. The catalog and pin tests require permission to bind to `127.0.0.1` and run without a GitHub account or live API. On Unix, run `python3 tests/launch_smoke.py target/release/gdvm` with Python 3.11 or later to exercise the terminal, editor startup and continued stderr output after gdvm exits. The smoke test creates its own home directory and project.

Run `just check`, `just test` and `git diff --check` as well. For a Windows GNU check, install the Rust target and MinGW-w64 C toolchain, then run `cargo check --target x86_64-pc-windows-gnu --all-targets`.

### Projects and downloads

On Linux x86-64 with Python 3.11+, tmux and loopback access, run the real terminal workflows in a temporary home.

```sh
cargo build
python3 tests/launch_smoke.py target/debug/gdvm
python3 tests/projects_smoke.py target/debug/gdvm
python3 tests/launch_smoke.py target/release/gdvm
python3 tests/projects_smoke.py target/release/gdvm target/frames
python3 tests/projects_smoke.py target/release/gdvm target/stacked-frames --stacked
```

The default run uses a configuration without a layout preference and checks that it opens in Split. Pass `--stacked` to run the same workflows in Stacked. The optional output directory receives plain and ANSI tmux captures. Use a tmux version with `capture-pane -N` to preserve backgrounds through the last column.

The fixture serves local ZIP and TPZ files, records each mock editor’s working directory and checks shared installs, pin changes, forgetting, switching and restoring the working directory, desktop folder opening, a validated range retry, cancellation and restart. It also checks direct game launches, release notes, pin review and an optional change to the global default after a side-by-side install. Keep captures isolated from personal settings. The [terminal review](screenshots/workflows.md) uses these frames.

- `src/app/downloads.rs` owns session operations and launch consumers. Wait for the installer worker to return before releasing its slot. Cancellation checks stop before the publication or rollback section. Progress messages must never block cleanup.
- `src/core/installer/transfer.rs` keeps interrupted transfers in session-owned temporary files. A strong ETag, matching range and full SHA-512 verification protect resumed downloads. The queue shares the saved `download_limit_kib` value with its active worker. Zero means unlimited.
- `src/core/projects.rs` reads a limited subset of Godot Variant text. It recognizes path sections in [Godot 4](https://github.com/godotengine/godot/blob/4.0-stable/editor/project_manager.cpp) and string values under `projects/` in [Godot 3](https://github.com/godotengine/godot/blob/3.x/editor/project_manager.cpp). Portable discovery follows [editor paths](https://github.com/godotengine/godot/blob/4.5/editor/file_system/editor_paths.cpp) for known binaries. No scripts or plugins run during discovery.
- `[discovery]` in `config.toml` stores `godot`, `remember`, `startup` and `roots`. Schema 1 of `projects.toml` records canonical paths with `manual`, `godot` and `roots` provenance plus a separate `excluded` list. The optional `last_launch` field stores a Unix timestamp in seconds. Launch history is committed when the process survives the startup window or exits successfully. Display metadata and pins are read from disk. A superseded scan cannot publish its snapshot.
- Test native Windows file locking, UNC and junction behavior and macOS app bundles separately. Cross-compilation checks types and conditional compilation only.

### Reliability checks

- Installed and Available Releases share the comparator in `src/core/version.rs`. Tag syntax determines ordering. A matching platform and edition asset establishes download availability.
- The library scan keeps invalid registrations separate from usable builds. Refresh jobs inspect metadata in the background. Keep filesystem scans and integrity checks out of drawing and selection handlers.
- Release catalogs follow GitHub's next-page links. Only complete results replace the cache. Legacy arrays with 100 entries trigger a refresh and remain available offline with an incomplete warning. RC, Beta and DEV share the same source cache. The optional `name`, `published_at`, `body` and `html_url` fields are shared between editions. Update candidates use the installed editor’s channel independently of the current Available Releases view.
- Newly installed or adopted templates record optional relative file sizes alongside the existing receipt. Older manifests still load. Refresh checks version metadata and desktop template structure. Explicit verification checks hashes and archive comparison can establish a new receipt.
- TUI launches use a separate process group on Unix and keep a bounded stderr tail. When gdvm quits with an editor running, a background reader drains stderr until the pipe closes. The optional `godot` command bypasses this monitoring.

## Prepare a release

The version and release recipes require Git and Python 3.11 or later. Use cargo-dist 0.34.0 for `just dist-plan` and `dist generate --check`.

Run `just version` to see the package version. Choose the bump that matches the changes since the last release.

| Command | Result from 1.2.3 |
| --- | --- |
| `just version bump patch` | 1.2.4 |
| `just version bump minor` | 1.3.0 |
| `just version bump major` | 2.0.0 |

Each bump updates `Cargo.toml` and `Cargo.lock` and creates a local commit such as `chore(release): v1.2.4`. Both files must be clean. Other staged changes stay staged. A bump clears any pre-release suffix and build metadata.

## Publish

Run `just release` from a clean working tree. It runs `just check` and `just test`, tags the verified commit with the package version prefixed by `v`, and pushes only that tag to `origin`. Push the branch separately.

The [Release workflow](../.github/workflows/release.yml) uses cargo-dist to build the binaries and publish the [GitHub release](https://github.com/sxmxc/gdvm/releases) with install commands, downloads and checksums.

If you supply an explicit version, such as `just release 1.2.4` or `just release v1.2.4`, check that it matches the committed package version. The recipe can push a mismatched tag, but cargo-dist will reject it.
