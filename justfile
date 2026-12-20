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
