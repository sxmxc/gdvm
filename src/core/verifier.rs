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
    let mut hash = Sha512::new();
    let file = fs::File::open(path).with_context(|| format!("Opening {}", path.display()))?;
    let mut reader = io::BufReader::new(file);
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            break;
        }
        hash.update(chunk);
        let len = chunk.len();
        reader.consume(len);
    }
    Ok(hex::encode(hash.finalize()))
}
pub fn tree(path: &Path) -> Result<String> {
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
            hash.update(tree(&path)?)
        } else if ty.is_file() {
            hash.update(b"f");
            hash.update(file(&path)?)
        } else {
            anyhow::bail!("Unsupported link or special file: {}", path.display())
        }
    }
    Ok(hex::encode(hash.finalize()))
}
fn check(paths: &Paths, receipt: &Receipt, path: &Path, directory: bool) -> Result<()> {
    if let Some(name) = &receipt.archive {
        super::paths::validate(name)?;
        ensure!(
            file(&paths.downloads().join(name))? == receipt.sha512,
            "Cached archive checksum mismatch: {name}"
        );
    }
    let actual = if directory { tree(path)? } else { file(path)? };
    ensure!(
        actual == receipt.installed,
        "Installed SHA-512 mismatch: {}",
        path.display()
    );
    Ok(())
}
pub fn verify(paths: &Paths, build: &Build) -> Result<()> {
    if build.custom {
        check(paths, &build.engine, &build.binary, false)?
    } else {
        ensure!(build.binary.is_file(), "Missing engine binary");
        check(
            paths,
            &build.engine,
            &paths.versions().join(&build.id).join("engine"),
            true,
        )?
    }
    if let Some(receipt) = &build.template_receipt {
        check(paths, receipt, &build.templates, true)?
    } else if build.templates.exists() {
        anyhow::bail!("No verification record for existing templates")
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
        let data: Vec<u8> = (0..=255).cycle().take(131_073).collect();
        for bytes in [&data[..0], &data[..]] {
            fs::write(&path, bytes)?;
            assert_eq!(file(&path)?, hex::encode(Sha512::digest(bytes)));
        }
        Ok(())
    }
}
