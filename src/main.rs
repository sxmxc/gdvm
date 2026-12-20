mod app;
mod core;
mod ui;

use anyhow::{Context, Result, ensure};
use clap::Parser;
use core::paths::Paths;
use std::{env, process::Command};

#[derive(Parser)]
#[command(
    version,
    about = "Open the interactive Godot version and export template manager"
)]
struct Options {
    /// Set up the godot launcher in ~/.gdvm/bin and exit
    #[arg(long)]
    setup_shim: bool,
}

fn shim(paths: Paths) -> Result<()> {
    let id = match paths.local()? {
        Some(s) => s,
        None => paths
            .global()?
            .context("No default. Open gdvm and press u on an installed build")?,
    };
    let binary = paths.load(&id)?.executable();
    ensure!(
        binary.canonicalize()? != env::current_exe()?.canonicalize()?,
        "Shim cannot launch itself"
    );
    let mut cmd = Command::new(binary);
    cmd.args(env::args_os().skip(1));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(cmd.exec().into())
    }
    #[cfg(not(unix))]
    std::process::exit(cmd.status()?.code().unwrap_or(1))
}

fn main() -> Result<()> {
    let name = env::args_os()
        .next()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if name.ends_with("godot") || name.ends_with("godot.exe") {
        return shim(Paths::new()?);
    }
    let options = Options::parse();
    let paths = Paths::new()?;
    if options.setup_shim {
        let bin = paths.setup_shim()?;
        println!("Shim ready. Put {} first on PATH.", bin.display());
        return Ok(());
    }
    app::start(paths)
}
