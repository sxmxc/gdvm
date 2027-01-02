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
        if total >= 1024 * 1024 {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let _ = tx.try_send(Progress::Hash(name, n, total));
        }
    }
}
async fn download(
    paths: &Paths,
    id: &str,
    templates: bool,
    tx: &Sender<Progress>,
) -> Result<(PathBuf, String)> {
    let _ = tx.send(Progress::Stage("Fetching GitHub release")).await;
    let tag = id.strip_suffix("-mono").unwrap_or(id);
    let release = github::release(paths, tag).await?;
    let name = github::filename(id, templates)?;
    let url = release.asset(&name)?;
    let client = github::client()?;
    let _ = tx.send(Progress::Stage("Reading SHA512-SUMS.txt")).await;
    let sums_path = paths.cache().join(format!("{tag}-SHA512-SUMS.txt"));
    let sums = match fs::read_to_string(&sums_path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let text = client
                .get(release.asset("SHA512-SUMS.txt")?)
                .send()
                .await?
                .error_for_status()?
                .text()
                .await?;
            verifier::checksum(&text, &name)?;
            super::paths::save(&sums_path, &text)?;
            text
        }
        Err(e) => return Err(e.into()),
    };
    let expected = verifier::checksum(&sums, &name)?;
    fs::create_dir_all(paths.downloads())?;
    let dest = paths.downloads().join(name);
    if dest.is_file() {
        let _ = tx.send(Progress::Stage("Checking cache")).await;
        let path = dest.clone();
        let sender = tx.clone();
        if spawn_blocking(move || verifier::hash_file(&path, &mut hash_progress(&sender))).await??
            == expected
        {
            return Ok((dest, expected));
        }
    }
    let mut resp = client.get(url).send().await?.error_for_status()?;
    let total = resp.content_length();
    let tmp = tempfile::NamedTempFile::new_in(paths.downloads())?;
    let mut out =
        tokio::io::BufWriter::with_capacity(256 * 1024, tokio::fs::File::from_std(tmp.reopen()?));
    let mut digest = Sha512::new();
    let mut bytes = 0;
    while let Some(chunk) = resp.chunk().await? {
        digest.update(&chunk);
        out.write_all(&chunk).await?;
        bytes += chunk.len() as u64;
        let _ = tx.try_send(Progress::Bytes(bytes, total));
    }
    out.flush().await?;
    drop(out);
    let _ = tx.send(Progress::Bytes(bytes, total)).await;
    let _ = tx.send(Progress::Stage("Checking archive SHA-512")).await;
    ensure!(
        hex::encode(digest.finalize()) == expected,
        "Archive SHA-512 mismatch"
    );
    tmp.persist(&dest)?;
    Ok((dest, expected))
}

fn extract(archive: &Path, dir: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        ensure!(
            entry.enclosed_name().is_some() && !entry.is_symlink(),
            "Unsafe archive entry"
        );
    }
    zip.extract(dir)?;
    Ok(())
}
// Hash each template while inflating it. Do not read the entire extracted tree again.
fn extract_templates(
    archive: &Path,
    stage: &Path,
    tx: &Sender<Progress>,
    build: &mut Build,
) -> Result<String> {
    let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
    let total = zip.decompressed_size().unwrap_or_default() as u64;
    let mut done = 0;
    let mut hashes = HashMap::new();
    let mut sizes = std::collections::BTreeMap::new();
    let mut buffer = vec![0; 256 * 1024];
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.enclosed_name().context("Unsafe template path")?;
        ensure!(
            !entry.is_symlink()
                && name
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_))),
            "Unsafe template entry"
        );
        if !name.starts_with("templates") {
            continue;
        }
        let dest = stage.join(name);
        if entry.is_dir() {
            fs::create_dir_all(dest)?;
            continue;
        }
        fs::create_dir_all(dest.parent().context("Missing template parent")?)?;
        let mut file = fs::File::create_new(&dest)?;
        let mut digest = Sha512::new();
        loop {
            let n = entry.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            file.write_all(&buffer[..n])?;
            digest.update(&buffer[..n]);
            done += n as u64;
            let _ = tx.try_send(Progress::Extract(done, total));
        }
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(mode & 0o777))?;
        }
        sizes.insert(
            dest.strip_prefix(stage.join("templates"))?
                .to_string_lossy()
                .into_owned(),
            entry.size(),
        );
        hashes.insert(dest, hex::encode(digest.finalize()));
    }
    let root = stage.join("templates");
    build.template_files = Some(sizes);
    ensure!(
        matches!(
            TemplateStatus::probe(build, &root)?,
            TemplateStatus::Installed | TemplateStatus::Unmanaged
        ),
        "Incomplete or wrong-version template archive"
    );
    verifier::tree_with(&root, &mut |path| {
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
) -> Result<()> {
    validate(&id)?;
    let id = normalize(&id);
    let mut existing = None;
    if templates {
        let build = paths.load(&id)?;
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
        ensure!(
            !paths.versions().join(&id).try_exists()?,
            "Already installed: {id}"
        )
    }
    let (archive, sha512) = download(&paths, &id, templates, &tx).await?;
    let _ = tx
        .send(Progress::Stage("Extracting and hashing files"))
        .await;
    spawn_blocking(move || {
        let parent = if let Some(build) = &existing {
            build
                .templates
                .parent()
                .context("Missing template parent")?
                .to_owned()
        } else {
            paths.versions()
        };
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
            let expected = receipt(extract_templates(&archive, stage.path(), &tx, &mut build)?);
            ensure!(!build.templates.is_symlink(), "Linked template directory left unchanged");
            if build.templates.try_exists()? {
                let _ = tx.blocking_send(Progress::Stage("Comparing existing templates"));
                let actual = verifier::tree(&build.templates).with_context(|| {
                    format!("Cannot compare {}. Check permissions", build.templates.display())
                })?;
                if actual != expected.installed {
                    return Err(anyhow::anyhow!(
                        "Templates differ from the official archive. Directory left unchanged. Move {} aside and press t to reinstall",
                        build.templates.display()
                    )).context(verifier::TemplateFailure);
                }
                build.template_receipt = Some(expected);
                return build.write(&dir);
            }
            build.template_receipt = Some(expected);
            fs::rename(&source, &build.templates)?;
            if let Err(e) = build.write(&dir) {
                fs::rename(&build.templates, source)?;
                return Err(e);
            }
            Ok(())
        } else {
            let engine = stage.path().join("engine");
            extract(&archive, &engine)?;
            let binary = find_binary(&engine)?.context("No Godot executable found")?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&binary, fs::Permissions::from_mode(0o755))?;
            }
            let build = Build {
                binary: dir.join(binary.strip_prefix(stage.path())?),
                templates: paths.folder(&id),
                id: id.clone(),
                custom: false,
                engine: receipt(verifier::tree(&engine)?),
                template_files: None,
                template_receipt: None,
            };
            build.write(stage.path())?;
            paths.publish(stage.path(), &id)
        }
    })
    .await?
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
        assert!(extract(&file, &dir.path().join("extract")).is_err());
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
            tag_name: id.into(),
            assets: assets.into(),
        };
        super::super::paths::save(
            &paths.root.join("cache/4.4-stable.json"),
            serde_json::to_vec(&release)?,
        )?;
        fs::create_dir_all(paths.downloads())?;
        fs::write(paths.root.join("cache/4.4-stable-SHA512-SUMS.txt"), sums)?;
        fs::write(paths.downloads().join(&filename), engine)?;
        fs::write(paths.downloads().join(&template), tpl)?;
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        for templates in [false, true] {
            install(paths.clone(), "4.4".into(), templates, tx.clone()).await?;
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
        let err = install(paths.clone(), id.into(), true, tx.clone())
            .await
            .unwrap_err();
        assert!(format!("{err:#}").contains("aside"));
        assert_eq!(fs::read_to_string(&mac)?, "modified");
        assert!(paths.load(id)?.template_receipt.is_none());
        fs::write(&mac, "4.4.stable")?;
        install(paths.clone(), id.into(), true, tx.clone()).await?;
        let adopted = paths.load(id)?;
        assert!(adopted.template_receipt.is_some());
        verifier::verify(&paths, &adopted, |_, _, _| {})?;
        fs::write(&mac, "modified")?;
        assert!(
            install(paths.clone(), id.into(), true, tx.clone())
                .await
                .is_err()
        );
        assert_eq!(fs::read_to_string(&mac)?, "modified");
        let backup = paths.templates.join("backup");
        fs::rename(&build.templates, &backup)?;
        install(paths.clone(), id.into(), true, tx).await?;
        assert_eq!(fs::read_to_string(backup.join("macos.zip"))?, "modified");
        verifier::verify(&paths, &paths.load(id)?, |_, _, _| {})?;
        fs::write(paths.downloads().join(filename), "corrupted")?;
        assert!(verifier::verify(&paths, &build, |_, _, _| {}).is_err());
        let keep = paths.downloads().join("unrelated.zip");
        fs::write(&keep, "keep")?;
        paths.clear_downloads()?;
        assert!(keep.is_file() && paths.archives()?.is_empty());
        verifier::verify(&paths, &build, |_, _, _| {})?;
        fs::write(build.templates.join("version.txt"), "tampered")?;
        assert!(verifier::verify(&paths, &build, |_, _, _| {}).is_err());
        Ok(())
    }
}
