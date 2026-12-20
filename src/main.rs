mod app;
mod core;
mod ui;

use anyhow::Result;
use clap::Parser;
use core::paths::Paths;

#[derive(Parser)]
#[command(
    version,
    about = "Install and launch Godot editors and manage export templates"
)]
struct Options {}

fn main() -> Result<()> {
    Options::parse();
    app::start(Paths::new()?)
}
