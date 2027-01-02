use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use winreg::{
    RegKey,
    enums::*,
    types::{FromRegValue, ToRegValue},
};

pub fn find(dir: &Path) -> Option<PathBuf> {
    [
        "godot.exe",
        "godot.cmd",
        "godot.bat",
        "godot.com",
        "godot.ps1",
    ]
    .into_iter()
    .map(|name| dir.join(name))
    .find(|p| p.is_file())
}

pub fn executable(binary: PathBuf) -> PathBuf {
    if let Some(stem) = binary.file_stem() {
        let console = binary.with_file_name(format!("{}_console.exe", stem.to_string_lossy()));
        if console.is_file() {
            return console;
        }
    }
    binary
}

pub fn identity(source: &Path) -> Result<String> {
    crate::core::verifier::file(source)
}
pub fn matches(target: &Path, expected: &str) -> bool {
    !target.is_symlink() && identity(target).is_ok_and(|hash| hash == expected)
}
pub fn install(target: &Path, source: &Path) -> Result<()> {
    let temp = tempfile::NamedTempFile::new_in(target.parent().unwrap())?;
    fs::copy(source, temp.path())?;
    temp.persist_noclobber(target)?;
    Ok(())
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Changes {
    added: bool,
    created: bool,
}

fn update(bin: &Path, remove: Option<&Changes>) -> Result<Changes> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey("Environment")?;
    // Read the unexpanded string, preserving both %VARIABLES% and the original type.
    let raw = match key.get_raw_value("Path") {
        Ok(value) => Some(value),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let created = raw.is_none();
    let mut value = raw.unwrap_or_else(|| "".to_reg_value());
    ensure!(
        matches!(value.vtype, REG_SZ | REG_EXPAND_SZ),
        "Unexpected user PATH type"
    );
    let path = String::from_reg_value(&value)?;
    ensure!(
        !path.contains(char::REPLACEMENT_CHARACTER),
        "Invalid characters in user PATH"
    );
    let bin = bin.to_str().context("Invalid command directory")?;
    ensure!(!bin.contains(';'), "Command directory contains a semicolon");
    let mut entries = if path.is_empty() {
        vec![]
    } else {
        path.split(';').collect::<Vec<_>>()
    };
    let index = entries.iter().position(|p| p.eq_ignore_ascii_case(bin));
    match (remove, index) {
        (None, None) => entries.insert(0, bin),
        (Some(_), Some(i)) => {
            entries.remove(i);
        }
        _ => {
            return Ok(Changes {
                added: false,
                created,
            });
        }
    }
    if entries.is_empty() && remove.is_some_and(|c| c.created) {
        key.delete_value("Path")?;
    } else {
        let updated = entries.join(";");
        value.bytes = updated.to_reg_value().bytes;
        key.set_raw_value("Path", &value)?;
    }
    // SAFETY: WM_SETTINGCHANGE expects a static, null-terminated UTF-16 string.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            windows_sys::w!("Environment") as isize,
            SMTO_ABORTIFHUNG,
            1000,
            std::ptr::null_mut(),
        );
    }
    Ok(Changes {
        added: true,
        created,
    })
}

pub fn add_path(bin: &Path) -> Result<Changes> {
    update(bin, None)
}
pub fn remove_path(bin: &Path, changes: &Changes) -> Result<()> {
    if changes.added {
        update(bin, Some(changes))?;
    }
    Ok(())
}
pub fn restore_path(bin: &Path, changes: &Changes) -> Result<()> {
    if changes.added {
        add_path(bin)?;
    }
    Ok(())
}
