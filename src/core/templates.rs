use super::Build;
use std::{
    fs,
    io::{self, ErrorKind},
    path::Path,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TemplateStatus {
    Missing,
    Installed,
    Unmanaged,
    Incomplete,
    WrongVersion,
    Damaged,
    Unavailable,
    Custom,
}

impl TemplateStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Missing => "Missing",
            Self::Installed => "Installed",
            Self::Unmanaged => "Unmanaged",
            Self::Incomplete => "Incomplete",
            Self::WrongVersion => "Wrong version",
            Self::Damaged => "Damaged",
            Self::Unavailable => "Unavailable",
            Self::Custom => "Local",
        }
    }

    pub fn inspect(build: &Build) -> Self {
        Self::probe(build, &build.templates).unwrap_or(Self::Unavailable)
    }

    // Read small metadata only. Legacy receipts lack the archive inventory,
    // so check for a real desktop debug/release pair as a minimum.
    pub(super) fn probe(build: &Build, root: &Path) -> io::Result<Self> {
        let metadata = match root.symlink_metadata() {
            Ok(m) => m,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::Missing),
            Err(e) => return Err(e),
        };
        if !metadata.is_dir() {
            return Ok(Self::Unavailable);
        }
        let mut entries = root.read_dir()?;
        if entries.next().transpose()?.is_none() {
            return Ok(Self::Incomplete);
        }
        if build.custom {
            return Ok(if build.template_receipt.is_some() {
                Self::Custom
            } else {
                Self::Unmanaged
            });
        }
        let version = root.join("version.txt");
        match version.symlink_metadata() {
            Ok(m) if m.is_file() && (1..=256).contains(&m.len()) => (),
            Ok(_) => return Ok(Self::Incomplete),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::Incomplete),
            Err(e) => return Err(e),
        }
        if fs::read_to_string(version)?.trim() != build.id.replace('-', ".") {
            return Ok(Self::WrongVersion);
        }
        if let Some(files) = &build.template_files {
            for (name, size) in files {
                let path = Path::new(name);
                if !path
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_)))
                {
                    return Ok(Self::Unavailable);
                }
                match root.join(path).symlink_metadata() {
                    Ok(m) if !m.is_file() => return Ok(Self::Incomplete),
                    Ok(m) if m.len() != *size => return Ok(Self::Damaged),
                    Ok(_) => (),
                    Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::Incomplete),
                    Err(e) => return Err(e),
                }
            }
        }
        let mut pair = false;
        for entry in root.read_dir()? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if ["linux_", "windows_", "linux_x11_"]
                .iter()
                .any(|prefix| name.starts_with(prefix))
                && name.contains("debug")
                && entry.file_type()?.is_file()
                && entry.metadata()?.len() > 0
            {
                let release = root.join(name.replace("debug", "release"));
                if release.try_exists()?
                    && release.symlink_metadata()?.is_file()
                    && release.metadata()?.len() > 0
                {
                    pair = true;
                    break;
                }
            }
        }
        if !pair {
            return Ok(Self::Incomplete);
        }
        Ok(if build.template_receipt.is_some() {
            Self::Installed
        } else {
            Self::Unmanaged
        })
    }
}
