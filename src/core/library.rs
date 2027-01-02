use super::{
    Build,
    paths::{Paths, validate},
    templates::TemplateStatus,
    version,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::ErrorKind,
    path::{Component, Path},
};

pub struct Problem {
    pub label: &'static str,
    pub detail: String,
}

pub struct Entry {
    pub id: String,
    // Keep a valid registration even if its executable has disappeared.
    pub build: Option<Build>,
    pub problem: Option<Problem>,
    pub templates: TemplateStatus,
}

impl Entry {
    pub fn read(paths: &Paths, id: String) -> Self {
        match paths.manifest(&id) {
            Ok(build) => {
                let problem = build.check_binary().err().map(|err| Problem {
                    label: if err
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|e| e.kind() == ErrorKind::NotFound)
                    {
                        "Missing editor"
                    } else {
                        "Unavailable"
                    },
                    detail: format!("{} · {err:#}", build.binary.display()),
                });
                let templates = TemplateStatus::inspect(&build);
                Self {
                    id,
                    build: Some(build),
                    problem,
                    templates,
                }
            }
            Err(err) => Self {
                problem: Some(Problem {
                    label: if err.is::<std::io::Error>() {
                        "Unavailable"
                    } else {
                        "Bad manifest"
                    },
                    detail: format!(
                        "{} · {err:#}",
                        paths.versions().join(&id).join("manifest.json").display()
                    ),
                }),
                id,
                build: None,
                templates: TemplateStatus::Unavailable,
            },
        }
    }
}

impl Build {
    pub(super) fn check_binary(&self) -> Result<()> {
        let meta = self
            .binary
            .metadata()
            .context("Cannot access editor executable")?;
        ensure!(
            meta.is_file(),
            "Expected an editor executable, found a directory or special file"
        );
        #[cfg(unix)]
        {
            rustix::fs::access(&self.binary, rustix::fs::Access::EXEC_OK)
                .context("Editor lacks execute permission")?;
        }
        ensure!(
            self.binary.canonicalize()? != std::env::current_exe()?.canonicalize()?,
            "Cannot launch gdvm as an editor"
        );
        Ok(())
    }
}

impl Paths {
    // Only pin/default resolution may expand shorthand. A directory scan and
    // destructive operations must always refer to the exact directory name.
    pub fn load(&self, id: &str) -> Result<Build> {
        validate(id)?;
        self.manifest(&self.resolve_id(id))
            .with_context(|| format!("Cannot load installation for {id}"))
    }

    pub(super) fn manifest(&self, id: &str) -> Result<Build> {
        validate(id)?;
        let dir = self.versions().join(id);
        let file = dir.join("manifest.json");
        ensure!(
            dir.symlink_metadata()?.is_dir(),
            "Invalid or linked installation directory"
        );
        ensure!(
            file.symlink_metadata()?.is_file(),
            "Invalid or linked manifest"
        );
        let mut build: Build =
            serde_json::from_slice(&fs::read(&file)?).context("Invalid manifest")?;
        ensure!(build.id == id, "Manifest ID mismatch");
        ensure!(build.binary.is_absolute(), "Invalid executable path");
        if !build.custom {
            let engine = dir.join("engine");
            let relative = build
                .binary
                .strip_prefix(&engine)
                .context("Editor outside managed engine directory")?;
            ensure!(
                relative.file_name().is_some()
                    && relative
                        .components()
                        .all(|c| matches!(c, Component::Normal(_))),
                "Invalid managed executable path"
            );
            check_links(&engine, relative)?;
            if build.template_receipt.is_none() {
                build.templates = self.folder(id);
                build.template_files = None;
            } else {
                ensure!(
                    build.templates.file_name() == self.folder(id).file_name(),
                    "Invalid managed template path"
                );
            }
        }
        ensure!(build.templates.is_absolute(), "Invalid template path");
        Ok(build)
    }

    pub fn list(&self) -> Result<Vec<Entry>> {
        let root = self.versions();
        let entries = match fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound && !root.is_symlink() => return Ok(vec![]),
            Err(e) => return Err(e).with_context(|| format!("Cannot read {}", root.display())),
        };
        let mut builds = vec![];
        for entry in entries {
            let entry = entry.with_context(|| format!("Cannot enumerate {}", root.display()))?;
            let id = entry.file_name().to_string_lossy().into_owned();
            if id.starts_with('.') {
                continue;
            }
            let marker = entry.path().join("manifest.json");
            if matches!(marker.symlink_metadata(), Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory))
            {
                continue;
            }
            builds.push(Entry::read(self, id));
        }
        sort_entries(&mut builds);
        Ok(builds)
    }
}

pub fn sort_entries(builds: &mut [Entry]) {
    builds.sort_by(|a, b| {
        let custom = |entry: &Entry| entry.build.as_ref().is_some_and(|b| b.custom);
        match (custom(a), custom(b)) {
            (true, true) => a.id.cmp(&b.id),
            (false, false) => version::compare(&a.id, &b.id, false),
            (a, b) => a.cmp(&b),
        }
    });
}

fn check_links(engine: &Path, relative: &Path) -> Result<()> {
    let binary = engine.join(relative);
    for path in binary
        .ancestors()
        .take_while(|path| path.starts_with(engine))
    {
        match path.symlink_metadata() {
            Ok(m) => ensure!(!m.is_symlink(), "Linked managed path: {}", path.display()),
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
