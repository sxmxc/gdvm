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
    if std::env::args_os().next().is_some_and(|name| {
        std::path::Path::new(&name).file_name().is_some_and(|file| {
            file.eq_ignore_ascii_case(core::command::NAME) || file.eq_ignore_ascii_case("godot")
        })
    }) {
        return core::command::run(Paths::new()?);
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--gdvm-drain-stderr")
    {
        std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink())?;
        return Ok(());
    }
    Options::parse();
    app::start(Paths::new()?)
}
