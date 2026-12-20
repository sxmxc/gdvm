default:
    just --list

# Open the interactive manager
run:
    cargo run

dev: run

check:
    cargo fmt --check && cargo clippy --all-targets -- -D warnings

test:
    cargo test

# Install gdvm and create the godot shim
install-local:
    cargo install --path .
    gdvm --setup-shim

dist-plan:
    dist plan

# Print the package version or bump and commit major, minor, or patch
[positional-arguments]
version *args:
    @python3 scripts/release.py version "$@"

# Run checks and tests, then tag HEAD and push the release tag to origin
[positional-arguments]
release version="":
    @python3 scripts/release.py release "$@"

alias relase := release
