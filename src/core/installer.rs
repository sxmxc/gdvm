use super::{
    Build, Receipt, github,
    paths::{Paths, normalize, validate},
    verifier,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tokio::{io::AsyncWriteExt, sync::mpsc::Sender, task::spawn_blocking};

#[derive(Clone, Debug)]
pub enum Progress {
    Stage(&'static str),
    Bytes(u64, Option<u64>),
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
    let sums_path = paths
        .root
        .join("cache")
        .join(format!("{tag}-SHA512-SUMS.txt"));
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
        if spawn_blocking(move || verifier::file(&path)).await?? == expected {
            return Ok((dest, expected));
        }
    }
    let mut resp = client.get(url).send().await?.error_for_status()?;
    let total = resp.content_length();
    let tmp = tempfile::NamedTempFile::new_in(paths.downloads())?;
    let mut out = tokio::fs::File::from_std(tmp.reopen()?);
    let mut bytes = 0;
    while let Some(chunk) = resp.chunk().await? {
        out.write_all(&chunk).await?;
        bytes += chunk.len() as u64;
        let _ = tx.try_send(Progress::Bytes(bytes, total));
    }
    out.flush().await?;
    drop(out);
    let _ = tx.send(Progress::Bytes(bytes, total)).await;
    let _ = tx.send(Progress::Stage("Checking archive SHA-512")).await;
    let path = tmp.path().to_owned();
    ensure!(
        spawn_blocking(move || verifier::file(&path)).await?? == expected,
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
        let parent = if templates {
            paths.templates.clone()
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
            extract(&archive, stage.path())?;
            let source = stage.path().join("templates");
            ensure!(
                source.join("version.txt").is_file(),
                "Invalid template archive"
            );
            let expected = receipt(verifier::tree(&source)?);
            if build.templates.try_exists()? {
                ensure!(
                    !build.templates.is_symlink()
                        && verifier::tree(&build.templates)? == expected.installed,
                    "Existing templates differ from the official archive. Directory left unchanged"
                );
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
        let tpl = archive("templates/version.txt");
        let digest = |b: &[u8]| hex::encode(Sha512::digest(b));
        let sums = format!(
            "{}  {filename}\n{} *{template}\n",
            digest(&engine),
            digest(&tpl)
        )
        .into_bytes();
        let assets = [&filename[..], &template[..], "SHA512-SUMS.txt"].map(|name| github::Asset {
            name: name.into(),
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
        assert!(build.executable().is_file());
        assert!(paths.templates.join("4.4.stable/version.txt").is_file());
        verifier::verify(&paths, &build)?;
        fs::write(paths.downloads().join(filename), "corrupted")?;
        assert!(verifier::verify(&paths, &build).is_err());
        Ok(())
    }
}
