# Working on gdvm

Install Rust and [just](https://just.systems). From the repository root, run `just` to list the available recipes.

| Command | What it does |
| --- | --- |
| `just dev` or `just run` | Open the terminal interface from source |
| `just check` | Check formatting and run Clippy with warnings treated as errors |
| `just test` | Run the Rust tests |
| `just install-local` | Install gdvm with Cargo and run `gdvm --setup-shim` |

After a local install, follow the [PATH instructions](../README.md#install-gdvm) for your shell.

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
