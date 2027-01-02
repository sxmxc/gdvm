use super::{Build, Receipt, paths::Paths};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha512};
use std::{
    fs,
    io::{self, BufRead},
    path::Path,
};

pub fn checksum(sums: &str, name: &str) -> Result<String> {
    for line in sums.lines() {
        let mut fields = line.split_whitespace();
        if let (Some(hash), Some(filename)) = (fields.next(), fields.next())
            && filename.trim_start_matches('*') == name
            && hash.len() == 128
            && hex::decode(hash).is_ok()
        {
            return Ok(hash.to_ascii_lowercase());
        }
    }
    anyhow::bail!("Missing or invalid SHA-512 for {name}")
}
pub fn file(path: &Path) -> Result<String> {
    hash_file(path, &mut |_, _, _| {})
}

pub fn hash_file(path: &Path, progress: &mut impl FnMut(&Path, u64, u64)) -> Result<String> {
    hash_checked(path, progress, || Ok(()))
}

pub fn hash_checked(
    path: &Path,
    progress: &mut impl FnMut(&Path, u64, u64),
    check: impl Fn() -> Result<()>,
) -> Result<String> {
    let mut hash = Sha512::new();
    let file = fs::File::open(path).with_context(|| format!("Opening {}", path.display()))?;
    let total = file.metadata()?.len();
    let mut done = 0;
    let mut reader = io::BufReader::with_capacity(256 * 1024, file);
    loop {
        check()?;
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            break;
        }
        hash.update(chunk);
        let len = chunk.len();
        reader.consume(len);
        done += len as u64;
        progress(path, done, total);
    }
    Ok(hex::encode(hash.finalize()))
}
pub fn tree(path: &Path) -> Result<String> {
    tree_with(path, &mut |file_path| file(file_path))
}

// Use the same sorted directory digest for new extractions and later verification.
pub fn tree_with(path: &Path, digest: &mut impl FnMut(&Path) -> Result<String>) -> Result<String> {
    let mut entries = fs::read_dir(path)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name());
    let mut hash = Sha512::new();
    for entry in entries {
        let ty = entry.file_type()?;
        let path = entry.path();
        let name = entry.file_name();
        hash.update(name.as_encoded_bytes());
        hash.update([0]);
        if ty.is_dir() {
            hash.update(b"d");
            hash.update(tree_with(&path, digest)?)
        } else if ty.is_file() {
            hash.update(b"f");
            hash.update(digest(&path)?)
        } else {
            anyhow::bail!("Unsupported link or special file: {}", path.display())
        }
    }
    Ok(hex::encode(hash.finalize()))
}
fn check_archive(
    paths: &Paths,
    receipt: &Receipt,
    digest: &mut impl FnMut(&Path) -> Result<String>,
) -> Result<()> {
    if let Some(name) = &receipt.archive {
        super::paths::validate(name)?;
        let archive = paths.downloads().join(name);
        if archive.try_exists()? {
            ensure!(
                digest(&archive)? == receipt.sha512,
                "Cached archive checksum mismatch: {name}"
            );
        }
    }
    Ok(())
}
fn check(
    receipt: &Receipt,
    path: &Path,
    directory: bool,
    digest: &mut impl FnMut(&Path) -> Result<String>,
) -> Result<()> {
    let actual = if directory {
        tree_with(path, digest)?
    } else {
        digest(path)?
    };
    ensure!(
        actual == receipt.installed,
        "Installed SHA-512 mismatch: {}",
        path.display()
    );
    Ok(())
}
#[derive(Debug)]
pub struct TemplateFailure;
impl std::fmt::Display for TemplateFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Template verification failed")
    }
}

pub fn verify(
    paths: &Paths,
    build: &Build,
    mut progress: impl FnMut(&Path, u64, u64),
) -> Result<()> {
    let mut digest = |path: &Path| hash_file(path, &mut progress);
    check_archive(paths, &build.engine, &mut digest)?;
    if build.custom {
        check(&build.engine, &build.binary, false, &mut digest)?
    } else {
        ensure!(build.binary.is_file(), "Missing engine binary");
        check(
            &build.engine,
            &paths.versions().join(&build.id).join("engine"),
            true,
            &mut digest,
        )?
    }
    if let Some(receipt) = &build.template_receipt {
        check_archive(paths, receipt, &mut digest)?;
        check(receipt, &build.templates, true, &mut digest).context(TemplateFailure)?;
        if !build.custom {
            let status = super::templates::TemplateStatus::inspect(build);
            ensure!(
                status == super::templates::TemplateStatus::Installed,
                "Templates: {}. Press t to compare with the archive",
                status.label()
            );
        }
    } else if build.templates.try_exists()? {
        anyhow::bail!(
            "No verification record for existing templates. {}",
            if build.custom {
                "Register a local baseline"
            } else {
                "Press t to compare with the official archive"
            }
        )
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_hash_matches_one_shot_digest_across_buffers() -> Result<()> {
        let dir = tempfile::tempdir_in("target")?;
        let path = dir.path().join("archive");
        let data: Vec<u8> = (0..=255).cycle().take(524_289).collect();
        for bytes in [&data[..0], &data[..]] {
            fs::write(&path, bytes)?;
            assert_eq!(file(&path)?, hex::encode(Sha512::digest(bytes)));
        }
        Ok(())
    }
}
