use super::{
    Build, Receipt, github,
    paths::{Paths, normalize, validate},
    templates::TemplateStatus,
    verifier,
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha512};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tokio::{io::AsyncWriteExt, sync::mpsc::Sender, task::spawn_blocking};

#[derive(Clone, Debug)]
pub enum Progress {
    Releases,
    Stage(&'static str),
    Bytes(u64, Option<u64>),
    Extract(u64, u64),
    Hash(String, u64, u64),
}
pub fn hash_progress(tx: &Sender<Progress>) -> impl FnMut(&Path, u64, u64) + '_ {
    move |path, n, total| {
        if total >= 1024 * 1024 && tx.capacity() > 6 {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let _ = tx.try_send(Progress::Hash(name, n, total));
        }
    }
}
#[derive(Default, Clone)]
pub struct Cancel(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl Cancel {
    pub fn stop(&self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed)
    }
    pub fn stopped(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn check(&self) -> Result<()> {
        ensure!(!self.stopped(), "Cancelled");
        Ok(())
    }

    // Only race network futures. Blocking workers and file writes must finish
    // before we drop staging resources and release the queue slot.
    pub async fn network<T, E: Into<anyhow::Error>>(
        &self,
        request: impl Future<Output = Result<T, E>>,
    ) -> Result<T> {
        self.check()?;
        tokio::select! {
            result = request => result.map_err(Into::into),
            _ = async {
                while !self.stopped() {
                    tokio::time::sleep(std::time::Duration::from_millis(80)).await
                }
            } => anyhow::bail!("Cancelled"),
        }
    }
    fn digest(&self, path: &Path, tx: &Sender<Progress>) -> Result<String> {
        verifier::hash_checked(path, &mut hash_progress(tx), || self.check())
    }
}

fn require_space(path: &Path, bytes: Option<u64>) -> Result<()> {
    let free = super::paths::free_space(path)?;
    if let Some(needed) = bytes {
        ensure!(
            free >= needed,
            "Insufficient space at {} ({needed} bytes needed, {free} free)",
            path.display()
        );
    }
    Ok(())
}

pub async fn checksums(
    paths: &Paths,
    release: &github::Release,
    name: &str,
    cancel: &Cancel,
) -> Result<String> {
    let tag = &release.tag_name;
    let sums_path = paths.cache().join(format!("{tag}-SHA512-SUMS.txt"));
    let sums = match fs::read_to_string(&sums_path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let client = github::client()?;
            let sums_url = release.asset("SHA512-SUMS.txt")?;
            let text = cancel
                .network(async {
                    client
                        .get(sums_url)
                        .send()
                        .await?
                        .error_for_status()?
                        .text()
                        .await
                })
                .await?;
            verifier::checksum(&text, name)?;
            super::paths::save(&sums_path, &text)?;
            text
        }
        Err(e) => return Err(e.into()),
    };
    Ok(sums)
}

async fn download(
    paths: &Paths,
    id: &str,
    templates: bool,
    tx: &Sender<Progress>,
    cancel: &Cancel,
) -> Result<(PathBuf, String)> {
    let _ = tx.try_send(Progress::Stage("Fetching GitHub release"));
    let tag = id.strip_suffix("-mono").unwrap_or(id);
    let release = cancel.network(github::release(paths, tag)).await?;
    let name = github::filename(id, templates)?;
    let url = release.asset(&name)?;
    let client = github::client()?;
    let _ = tx.try_send(Progress::Stage("Reading SHA512-SUMS.txt"));
    let sums = checksums(paths, &release, &name, cancel).await?;
    let expected = verifier::checksum(&sums, &name)?;
    fs::create_dir_all(paths.downloads())?;
    let dest = paths.downloads().join(&name);
    if dest.is_file() {
        let _ = tx.try_send(Progress::Stage("Checking cache"));
        let path = dest.clone();
        let sender = tx.clone();
        let token = cancel.clone();
        if spawn_blocking(move || token.digest(&path, &sender)).await?? == expected {
            return Ok((dest, expected));
        }
    }
    require_space(&paths.downloads(), release.metadata(&name)?.size)?;
    let _ = tx.try_send(Progress::Stage("Connecting"));
    let mut resp = cancel
        .network(client.get(url).send())
        .await?
        .error_for_status()?;
    let total = resp.content_length();
    require_space(&paths.downloads(), total)?;
    let _ = tx.try_send(Progress::Bytes(0, total));
    let tmp = tempfile::NamedTempFile::new_in(paths.downloads())?;
    let mut out =
        tokio::io::BufWriter::with_capacity(256 * 1024, tokio::fs::File::from_std(tmp.reopen()?));
    let mut digest = Sha512::new();
    let mut bytes = 0;
    // Flush in-flight Tokio file writes before dropping a temporary file,
    // including on cancellation or a failed network read.
    let transfer: Result<()> = async {
        while let Some(chunk) = cancel.network(resp.chunk()).await? {
            digest.update(&chunk);
            out.write_all(&chunk).await?;
            bytes += chunk.len() as u64;
            if tx.capacity() > 6 {
                let _ = tx.try_send(Progress::Bytes(bytes, total));
            }
        }
        Ok(())
    }
    .await;
    out.flush().await?;
    transfer?;
    drop(out);
    let _ = tx.try_send(Progress::Bytes(bytes, total));
    let _ = tx.try_send(Progress::Stage("Checking archive SHA-512"));
    ensure!(
        hex::encode(digest.finalize()) == expected,
        "Archive SHA-512 mismatch"
    );
    cancel.check()?;
    tmp.persist(&dest)?;
    Ok((dest, expected))
}

// Hash as we inflate. Only normal paths inside the new stage are eligible.
fn extract(
    archive: &Path,
    stage: &Path,
    tx: &Sender<Progress>,
    cancel: &Cancel,
    mut build: Option<&mut Build>,
) -> Result<String> {
    cancel.check()?;
    let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
    let length = zip.decompressed_size().map(u64::try_from).transpose()?;
    require_space(stage, length)?;
    let total = length.unwrap_or_default();
    let mut done = 0;
    let mut hashes = HashMap::new();
    let mut sizes = std::collections::BTreeMap::new();
    let mut buffer = vec![0; 256 * 1024];
    for i in 0..zip.len() {
        cancel.check()?;
        let mut entry = zip.by_index(i)?;
        let name = entry.enclosed_name().context("Unsafe archive path")?;
        ensure!(
            !entry.is_symlink()
                && name
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_))),
            "Unsafe archive entry"
        );
        #[cfg(windows)]
        ensure!(
            !name.to_string_lossy().contains(':'),
            "Invalid Windows archive path"
        );
        if build.is_some() && !name.starts_with("templates") {
            continue;
        }
        let dest = stage.join(&name);
        if entry.is_dir() {
            fs::create_dir_all(dest)?;
            continue;
        }
        fs::create_dir_all(dest.parent().context("Missing template parent")?)?;
        let mut file = fs::File::create_new(&dest)?;
        let mut digest = Sha512::new();
        loop {
            cancel.check()?;
            let n = entry.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            file.write_all(&buffer[..n])?;
            digest.update(&buffer[..n]);
            done += n as u64;
            if tx.capacity() > 4 {
                let _ = tx.try_send(Progress::Extract(done, total));
            }
        }
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(mode & 0o777))?;
        }
        if build.is_some() {
            sizes.insert(
                dest.strip_prefix(stage.join("templates"))?
                    .to_string_lossy()
                    .into_owned(),
                entry.size(),
            );
        }
        hashes.insert(dest, hex::encode(digest.finalize()));
    }
    let root = if let Some(build) = build.take() {
        let root = stage.join("templates");
        build.template_files = Some(sizes);
        ensure!(
            matches!(
                TemplateStatus::probe(build, &root)?,
                TemplateStatus::Installed | TemplateStatus::Unmanaged
            ),
            "Incomplete or wrong-version template archive"
        );
        root
    } else {
        stage.to_owned()
    };
    verifier::tree_with(&root, &mut |path| {
        cancel.check()?;
        hashes.remove(path).context("Unexpected extracted file")
    })
}

fn find_binary(dir: &Path) -> Result<Option<PathBuf>> {
    let mut files = fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    files.sort_by_key(|e| e.file_name());
    for entry in files {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_binary(&path)? {
                return Ok(Some(found));
            }
            continue;
        }
        let name = entry.file_name();
        let s = name.to_string_lossy();
        let matches = if cfg!(target_os = "macos") {
            path.ends_with("Contents/MacOS/Godot")
        } else if cfg!(windows) {
            s.starts_with("Godot") && s.ends_with(".exe") && !s.ends_with("_console.exe")
        } else {
            s.starts_with("Godot_v") && s.contains("linux") && !s.ends_with(".so")
        };
        if matches {
            return Ok(Some(path));
        }
    }
    Ok(None)
}
pub async fn install(
    paths: Paths,
    id: String,
    templates: bool,
    tx: Sender<Progress>,
    cancel: Cancel,
) -> Result<()> {
    cancel.check()?;
    validate(&id)?;
    let id = normalize(&id);
    let mut existing = None;
    if templates {
        let build = paths.load(&id)?;
        build.check_binary()?;
        ensure!(
            !build.custom,
            "Register custom templates with the custom build"
        );
        ensure!(
            !build.templates.is_symlink(),
            "Cannot install into a linked template directory"
        );
        existing = Some(build);
    } else {
        if paths.versions().join(&id).try_exists()? {
            let build = paths.manifest(&id)?;
            ensure!(!build.custom, "Custom build already registered as {id}");
            return build.check_binary();
        }
    }
    let (archive, sha512) = download(&paths, &id, templates, &tx, &cancel).await?;
    let _ = tx.try_send(Progress::Stage("Extracting and hashing files"));
    spawn_blocking(move || publish(paths, id, archive, sha512, existing, &tx, &cancel)).await?
}

fn publish(
    paths: Paths,
    id: String,
    archive: PathBuf,
    sha512: String,
    existing: Option<Build>,
    tx: &Sender<Progress>,
    cancel: &Cancel,
) -> Result<()> {
    let parent = if let Some(build) = &existing {
        build
            .templates
            .parent()
            .context("Missing template parent")?
            .to_owned()
    } else {
        paths.versions()
    };
    cancel.check()?;
    fs::create_dir_all(&parent)?;
    let stage = tempfile::tempdir_in(&parent)?;
    let receipt = |installed| Receipt {
        archive: Some(archive.file_name().unwrap().to_string_lossy().into_owned()),
        sha512,
        installed,
    };
    let dir = paths.versions().join(&id);
    if let Some(mut build) = existing {
        let source = stage.path().join("templates");
        let expected = receipt(extract(
            &archive,
            stage.path(),
            tx,
            cancel,
            Some(&mut build),
        )?);
        let actual_build = paths.manifest(&id)?;
        ensure!(
            !actual_build.custom
                && actual_build.binary == build.binary
                && actual_build.templates == build.templates
                && actual_build.engine.installed == build.engine.installed,
            "Editor changed during installation"
        );
        actual_build.check_binary()?;
        ensure!(
            !build.templates.is_symlink(),
            "Linked template directory left unchanged"
        );
        if build.templates.try_exists()? {
            let _ = tx.try_send(Progress::Stage("Comparing existing templates"));
            let actual = verifier::tree_with(&build.templates, &mut |p| cancel.digest(p, tx))
                .with_context(|| {
                    format!(
                        "Cannot compare {}. Check permissions",
                        build.templates.display()
                    )
                })?;
            if actual != expected.installed {
                return Err(anyhow::anyhow!(
                        "Templates differ from the official archive. Directory left unchanged. Move {} aside and press t to reinstall",
                        build.templates.display()
                    )).context(verifier::TemplateFailure);
            }
            cancel.check()?;
            build.template_receipt = Some(expected);
            return build.write(&dir);
        }
        build.template_receipt = Some(expected);
        cancel.check()?;
        let _ = tx.try_send(Progress::Stage("Installing"));
        fs::rename(&source, &build.templates)?;
        if let Err(e) = build.write(&dir) {
            fs::rename(&build.templates, source)?;
            return Err(e);
        }
        Ok(())
    } else {
        let engine = stage.path().join("engine");
        fs::create_dir(&engine)?;
        let digest = extract(&archive, &engine, tx, cancel, None)?;
        let binary = find_binary(&engine)?.context("No Godot executable found")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&binary, fs::Permissions::from_mode(0o755))?;
        }
        let build = Build {
            installed_at: Some(time::OffsetDateTime::now_utc().unix_timestamp()),
            binary: dir.join(binary.strip_prefix(stage.path())?),
            templates: paths.folder(&id),
            id: id.clone(),
            custom: false,
            engine: receipt(digest),
            template_files: None,
            template_receipt: None,
        };
        cancel.check()?;
        let _ = tx.try_send(Progress::Stage("Installing"));
        build.write(stage.path())?;
        paths.publish(stage.path(), &id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn archive(name: &str) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(b"4.4.stable").unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn reject_escape() {
        let dir = tempfile::tempdir_in("target").unwrap();
        let file = dir.path().join("unsafe.zip");
        fs::write(&file, archive("../outside")).unwrap();
        assert!(
            extract(
                &file,
                dir.path(),
                &tokio::sync::mpsc::channel(1).0,
                &Cancel::default(),
                None
            )
            .is_err()
        );
        assert!(!dir.path().join("outside").exists());
    }

    #[tokio::test]
    async fn engine_and_template_round_trip() -> Result<()> {
        use sha2::{Digest, Sha512};

        let dir = tempfile::tempdir_in("target")?;
        let paths = Paths {
            settings: Default::default(),
            root: dir.path().join("gdvm"),
            templates: dir.path().join("tpl"),
            cwd: dir.path().to_owned(),
        };
        let id = "4.4-stable";
        let filename = github::filename(id, false)?;
        let template = github::filename(id, true)?;
        let engine = archive(if cfg!(target_os = "macos") {
            "Godot.app/Contents/MacOS/Godot"
        } else {
            filename.strip_suffix(".zip").unwrap()
        });
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for file in [
            "version.txt",
            "linux_debug.x86_64",
            "linux_release.x86_64",
            "macos.zip",
        ] {
            zip.start_file(format!("templates/{file}"), SimpleFileOptions::default())?;
            zip.write_all(b"4.4.stable")?;
        }
        let tpl = zip.finish()?.into_inner();
        let digest = |b: &[u8]| hex::encode(Sha512::digest(b));
        let sums = format!(
            "{}  {filename}\n{} *{template}\n",
            digest(&engine),
            digest(&tpl)
        )
        .into_bytes();
        let assets = [&filename[..], &template[..], "SHA512-SUMS.txt"].map(|name| github::Asset {
            name: name.into(),
            size: None,
            browser_download_url: format!("https://example.invalid/{name}"),
        });
        let release = github::Release {
            notes: Default::default(),
            tag_name: id.into(),
            assets: assets.into(),
        };
        super::super::paths::save(
            &paths.root.join("cache/4.4-stable.json"),
            serde_json::to_vec(&release)?,
        )?;
        fs::create_dir_all(paths.downloads())?;
        fs::write(paths.root.join("cache/4.4-stable-SHA512-SUMS.txt"), sums)?;
        fs::write(paths.downloads().join(&filename), &engine)?;
        fs::write(paths.downloads().join(&template), tpl)?;
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        for templates in [false, true] {
            install(
                paths.clone(),
                "4.4".into(),
                templates,
                tx.clone(),
                Cancel::default(),
            )
            .await?;
        }

        drop(tx);
        let mut progress = false;
        while let Some(p) = rx.recv().await {
            progress |= matches!(p, Progress::Stage("Checking cache"))
        }
        assert!(progress);
        let build = paths.load(id)?;
        assert!(build.binary.is_file());
        assert!(paths.templates.join("4.4.stable/version.txt").is_file());
        verifier::verify(&paths, &build, |_, _, _| {})?;
        assert_eq!(TemplateStatus::inspect(&build), TemplateStatus::Installed);
        let mac = build.templates.join("macos.zip");
        fs::remove_file(&mac)?;
        assert_eq!(TemplateStatus::inspect(&build), TemplateStatus::Incomplete);
        fs::write(&mac, "modified")?;
        assert_eq!(TemplateStatus::inspect(&build), TemplateStatus::Damaged);
        let mut unmanaged = build.clone();
        unmanaged.template_files = None;
        unmanaged.template_receipt = None;
        unmanaged.write(&paths.versions().join(id))?;
        assert_eq!(
            TemplateStatus::inspect(&unmanaged),
            TemplateStatus::Unmanaged
        );
        let (tx, _rx) = tokio::sync::mpsc::channel(128);
        let err = install(
            paths.clone(),
            id.into(),
            true,
            tx.clone(),
            Cancel::default(),
        )
        .await
        .unwrap_err();
        assert!(format!("{err:#}").contains("aside"));
        assert_eq!(fs::read_to_string(&mac)?, "modified");
        assert!(paths.load(id)?.template_receipt.is_none());
        fs::write(&mac, "4.4.stable")?;
        install(
            paths.clone(),
            id.into(),
            true,
            tx.clone(),
            Cancel::default(),
        )
        .await?;
        let adopted = paths.load(id)?;
        assert!(adopted.template_receipt.is_some());
        verifier::verify(&paths, &adopted, |_, _, _| {})?;
        fs::write(&mac, "modified")?;
        assert!(
            install(
                paths.clone(),
                id.into(),
                true,
                tx.clone(),
                Cancel::default()
            )
            .await
            .is_err()
        );
        assert_eq!(fs::read_to_string(&mac)?, "modified");
        let backup = paths.templates.join("backup");
        fs::rename(&build.templates, &backup)?;
        install(paths.clone(), id.into(), true, tx, Cancel::default()).await?;
        assert_eq!(fs::read_to_string(backup.join("macos.zip"))?, "modified");
        verifier::verify(&paths, &paths.load(id)?, |_, _, _| {})?;
        fs::write(paths.downloads().join(&filename), "corrupted")?;
        assert!(verifier::verify(&paths, &build, |_, _, _| {}).is_err());
        let keep = paths.downloads().join("unrelated.zip");
        fs::write(&keep, "keep")?;
        use crate::core::storage::{self, Inventory};
        let archives = Inventory::scan(&paths)?.archives();
        assert!(storage::cleanup(&paths, &archives).is_err());
        assert_eq!(paths.archives()?.len(), 2);
        fs::write(paths.downloads().join(&filename), engine)?;
        storage::cleanup(&paths, &Inventory::scan(&paths)?.archives())?;
        assert!(keep.is_file() && paths.archives()?.is_empty());
        verifier::verify(&paths, &build, |_, _, _| {})?;
        fs::write(build.templates.join("version.txt"), "tampered")?;
        assert!(verifier::verify(&paths, &build, |_, _, _| {}).is_err());
        Ok(())
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn interrupt_cache_check_and_extraction_then_reuse_verified_archive() -> Result<()> {
        use zip::{ZipWriter, write::SimpleFileOptions};
        let temp = tempfile::tempdir_in("target")?;
        let home = temp.path().canonicalize()?;
        let paths = Paths {
            root: home.join(".gdvm"),
            cwd: home.clone(),
            templates: home.join("templates"),
            settings: Default::default(),
        };
        let id = "4.5-stable";
        let name = github::filename(id, false)?;
        fs::create_dir_all(paths.downloads())?;
        let file = paths.downloads().join(&name);
        let mut zip = ZipWriter::new(fs::File::create(&file)?);
        let exe = if cfg!(target_os = "macos") {
            "Godot.app/Contents/MacOS/Godot"
        } else {
            name.trim_end_matches(".zip")
        };
        zip.start_file(
            exe,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )?;
        zip.write_all(&vec![1; 16 << 20])?;
        zip.finish()?;
        let sum = verifier::file(&file)?;
        fs::write(
            paths.cache().join(format!("{id}-SHA512-SUMS.txt")),
            format!("{sum}  {name}"),
        )?;
        fs::write(paths.cache().join(format!("{id}.json")),serde_json::json!({"tag_name":id,"assets":[{"name":name,"browser_download_url":"http://127.0.0.1/unused"}]}).to_string())?;
        for hash in [true, false] {
            let token = Cancel::default();
            let (tx, mut rx) = mpsc::channel(32);
            let task = tokio::spawn(install(paths.clone(), id.into(), false, tx, token.clone()));
            while let Some(p) = rx.recv().await {
                if matches!(
                    (hash, p),
                    (true, Progress::Hash(..)) | (false, Progress::Extract(..))
                ) {
                    token.stop();
                    break;
                }
            }
            assert!(task.await?.unwrap_err().to_string().contains("Cancelled"));
            assert_eq!(verifier::file(&file)?, sum);
            assert!(paths.list()?.is_empty());
            if paths.versions().exists() {
                assert!(paths.versions().read_dir()?.next().is_none())
            }
        }
        let (tx, rx) = mpsc::channel(1);
        drop(rx);
        install(
            paths.clone(),
            id.into(),
            false,
            tx.clone(),
            Cancel::default(),
        )
        .await?;
        install(paths.clone(), id.into(), false, tx, Cancel::default()).await?;
        assert_eq!(paths.list()?.len(), 1);
        assert!(paths.load(id)?.binary.exists());
        Ok(())
    }

    #[test]
    fn front_of_queue_space_is_checked_again() -> Result<()> {
        let dir = tempfile::tempdir_in("target")?;
        require_space(dir.path(), Some(1))?;
        require_space(dir.path(), None)?;
        assert!(require_space(&dir.path().join("pending"), Some(u64::MAX)).is_err());
        Ok(())
    }
}
